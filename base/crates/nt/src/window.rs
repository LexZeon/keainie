// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口（ADR 0230）：窗口表、窗口句柄、默认的非客户区。
//!
//! 句柄：文档「Interprocess Communication Between 32-bit and 64-bit Applications」说 64 位系统上的窗口句柄只有低 32 位有意义，
//! 所以句柄都在 32 位以内。低 16 位是窗口表里的第几格（从 0x20 起、每格隔 2），避开文档里有特殊意思的小数
//! （HWND_BOTTOM 1、HWND_BROADCAST 0xFFFF 这些）；高 16 位是这一格用到第几次了，同一格再用时句柄不一样，
//! 旧句柄不会碰到新窗口。
//!
//! 非客户区：文档「WM_NCCALCSIZE」说默认的处理把窗口矩形换成客户区；边框多宽、标题栏多高照文档「GetSystemMetrics」：
//! 能拖大小的窗口（WS_THICKFRAME）四边是 SM_CXFRAME、SM_CYFRAME，有标题栏不能拖的是 SM_CXDLGFRAME、SM_CYDLGFRAME（SM_CXFIXEDFRAME），
//! 只有细边框的是 SM_CXBORDER、SM_CYBORDER；有标题栏（WS_CAPTION）的上边再加 SM_CYCAPTION，工具窗口加 SM_CYSMCAPTION；
//! WS_EX_CLIENTEDGE 四边再加 SM_CXEDGE、SM_CYEDGE。真 Windows 2022、2025 上 WS_OVERLAPPEDWINDOW 的 320×240 客户区是 304×201
//! （ADR 0230 引的 `Window/after_create`），和这样算的一样。菜单栏、滚动条还没算。
//!
//! 前台窗口、活动窗口、键盘焦点在 [`crate::attach`]。

use crate::desk::{Card, Desk};
use crate::metrics::{metric_for_dpi, new_program, system_metric, Rect, Screen};
use crate::region::Region;
use crate::shape::extent;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

mod edges;
mod paint_order;
mod zorder;
pub use edges::hit_edges;
pub use zorder::{shift, Move, Order, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST};

/// 一条线程上最多同时开着几个用户态回调。微软没写进文档，真 Windows 2025 的 64 位、32 位都是 31（`Nesting/*`，
/// tools/nt-answers/nesting.c）：系统发的窗口消息、钩子、枚举显示器记在同一本账上；程序自己 SendMessage、DispatchMessage
/// 直接调窗口过程，不算、也没有顶；DefWindowProc 收到 WM_WINDOWPOSCHANGED 发的 WM_SIZE、WM_MOVE 也不算（`Nesting/size`、`moved`）。到顶以后那条消息不再送到窗口过程，当它答了 0；事情照做，调用照样答成功，错误码不动
pub const CALLBACKS_MOST: u32 = 31;

pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
/// 文档「Window Styles」：竖的、横的滚动条
pub const WS_VSCROLL: u32 = 0x0020_0000;
pub const WS_HSCROLL: u32 = 0x0010_0000;
pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_BORDER: u32 = 0x0080_0000;
pub const WS_DLGFRAME: u32 = 0x0040_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
/// 文档「Window Styles」：标题栏上有窗口菜单（关闭按钮）；最小化、最大化按钮要和它一起才有
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_EX_MDICHILD: u32 = 0x40;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
pub const WS_DISABLED: u32 = 0x0800_0000;
/// 文档「Extended Window Styles」：下面的兄弟先画
pub const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
/// 文档「Extended Window Styles」：点它也不激活，系统也不拿它当下一个活动窗口
pub const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
/// 文档「Window Class Styles」：客户区的高、宽变了整个重画
pub const CS_VREDRAW: u32 = 0x0001;
pub const CS_HREDRAW: u32 = 0x0002;
/// 文档「Window Class Styles」：类里每扇窗口各有一个私有 DC。
pub const CS_OWNDC: u32 = 0x0020;
/// 文档「Window Styles」：画父窗口时不画到子窗口上
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub const WS_MINIMIZE: u32 = 0x2000_0000;
pub const WS_MAXIMIZE: u32 = 0x0100_0000;
pub const WS_EX_WINDOWEDGE: u32 = 0x0000_0100;

/// 建窗口时位置、大小给的 `CW_USEDEFAULT`（文档「CreateWindowExW」）
pub const USE_DEFAULT: i32 = i32::MIN;
/// 系统挑的位置一格比一格往右下错多远（`Window/default_overlapped_step`，两台真 Windows 都是 26）
pub const CASCADE_STEP: i32 = 26;
/// 一共几格，再往后回到第 1 格：两台真 Windows 上最远看到第 6 格（156），再往后回到 26；什么时候回去没问清（ADR 0307）
pub const CASCADE_SLOTS: i32 = 6;

/// 位置、大小（x、y、宽、高）里的 `CW_USEDEFAULT` 换成真 Windows 挑的（ADR 0307，`Window/default_*`，两台各两遍）：
/// - 弹出窗口、子窗口：x 给了就 x、y 都是 0，宽给了就宽、高都是 0（文档：只对重叠窗口有效）；
/// - 重叠窗口：x 给了就放在第 `slot` 格（离工作区左上角 `slot` 个 26），不管 y；宽给了就是工作区宽的 3/4、高的 3/4 少 21，不管高；
///   x 自己给了、宽给 `CW_USEDEFAULT` 的，右下角是第 `slot` 格加上那个大小、左上角照给的。高给 `CW_USEDEFAULT`、宽没给的照原样
///   （之后按最小拖动大小收，真 Windows 答 39）。
///
/// 答的第二样是这一格用掉没有（x 是 `CW_USEDEFAULT` 的重叠窗口才用掉，下一个往后挪一格）
pub fn default_place(
    style: u32,
    (x, y, cx, cy): (i32, i32, i32, i32),
    work: crate::metrics::Rect,
    slot: i32,
) -> ((i32, i32, i32, i32), bool) {
    // 16 位时候的 CW_USEDEFAULT 也认（farpos.c 的 make_*_x4、make_*_s4）
    let old = |v: i32| if v == 0x8000 { USE_DEFAULT } else { v };
    let (x, cx) = (old(x), old(cx));
    if style & (WS_POPUP | WS_CHILD) != 0 {
        let (x, y) = if x == USE_DEFAULT { (0, 0) } else { (x, y) };
        let (cx, cy) = if cx == USE_DEFAULT { (0, 0) } else { (cx, cy) };
        return ((x, y, cx, cy), false);
    }
    let corner = (work.left + CASCADE_STEP * slot, work.top + CASCADE_STEP * slot);
    let size = (work.width() * 3 / 4, work.height() * 3 / 4 - 21);
    let used = x == USE_DEFAULT;
    let (x, y) = if used { corner } else { (x, y) };
    let (cx, cy) = match cx {
        USE_DEFAULT if used => size,
        USE_DEFAULT => ((corner.0 + size.0).saturating_sub(x), (corner.1 + size.1).saturating_sub(y)),
        _ => (cx, cy),
    };
    ((x, y, cx, cy), used)
}

/// 建窗口时给了 WS_VISIBLE 的，建好以后照哪条 ShowWindow 命令显示（文档「CreateWindowExW」：重叠窗口的 x 给 `CW_USEDEFAULT`，
/// y 就是显示方式）。真 Windows 2022、2025 和 32 位的 twenty/defshow.c：只看 y 的低 16 位，大于 10 的都不显示，
/// y 也没给的照 SW_SHOW。WinUI 3 的窗口靠 y 给 0 先藏着，等程序叫 Activate 才亮、才收激活
pub fn show_at_creation(style: u32, x: i32, y: i32) -> u32 {
    let default = |v: i32| v == USE_DEFAULT || v == 0x8000;
    if style & (WS_POPUP | WS_CHILD) != 0 || !default(x) || default(y) {
        return SW_SHOW;
    }
    match y as u32 & 0xffff {
        way @ 0..=SW_SHOWDEFAULT => way,
        _ => SW_HIDE,
    }
}

/// 建窗口时窗口记下的样式、扩展样式（ADR 0280，真 Windows 2022、2025 的 `Window/long_style`、`full_popup`，
/// tools/nt-answers/chromium/deskparent.c 的 style_*）：
/// - 不是子窗口的加 WS_CLIPSIBLINGS（重叠窗口 04CF0000，弹出窗口 84000000，子窗口 40000000 照给的；WS_CHILD、WS_POPUP 都给的
///   算弹出窗口，C4000000）；
/// - WS_CHILD、WS_POPUP 都没给的是重叠窗口（文档「Window Styles」：WS_OVERLAPPED 就是 0，有标题栏和边框），加 WS_CAPTION，
///   总有 WS_EX_WINDOWEDGE（带着 WS_EX_STATICEDGE 的也有，考题 edit/edges.c 的 make_0_*）；
/// - 别的扩展样式见 [`edged`]。
pub fn created_styles(style: u32, ex_style: u32) -> (u32, u32) {
    match style & (WS_CHILD | WS_POPUP) {
        WS_CHILD => (style, edged(style, ex_style)),
        0 => (style | WS_CLIPSIBLINGS | WS_CAPTION, ex_style | WS_EX_WINDOWEDGE),
        _ => (style | WS_CLIPSIBLINGS, edged(style, ex_style)),
    }
}

/// WS_EX_WINDOWEDGE 不听程序的，照样式定（真 Windows 的考题 edit/edges.c，建窗口的 180 种、SetWindowLong 换样式的 792 种一种不差）：
/// WS_EX_DLGMODALFRAME 的有；带对话框边框、能拖大小的边框（WS_DLGFRAME、WS_THICKFRAME）的，没有 WS_EX_STATICEDGE 才有；别的没有。
/// CREATESTRUCT 里的扩展样式也这样，但只看程序给的样式：样式给 0 的，CREATESTRUCT 里是 0，窗口上是 100（deskparent.c 的
/// style_0）。换了样式、扩展样式以后窗口存的也重新定，两条消息（WM_STYLECHANGING、WM_STYLECHANGED）里说的还是程序给的
pub fn edged(style: u32, ex_style: u32) -> u32 {
    let raised = ex_style & WS_EX_DLGMODALFRAME != 0
        || (ex_style & WS_EX_STATICEDGE == 0 && style & (WS_DLGFRAME | WS_THICKFRAME) != 0);
    ex_style & !WS_EX_WINDOWEDGE | if raised { WS_EX_WINDOWEDGE } else { 0 }
}

/// SetWindowLong 改样式、扩展样式时真的存下的（ADR 0280）：`current` 是现在的，`new` 是窗口过程在 WM_STYLECHANGING 里认可的。
/// 父窗口是桌面的（`top`，消息窗口不算）WS_CLIPSIBLINGS 去不掉，WM_STYLECHANGED 里说的也带着（deskparent.c 的 restyle_*）；
/// 置顶只能用 SetWindowPos 改（文档「Extended Window Styles」的 WS_EX_TOPMOST），有没有底图建的时候就定了
/// （barewin.cpp 的 later），扩展样式里这两位照旧
pub fn stored_style(ex: bool, top: bool, current: u32, new: u32) -> u32 {
    const BORN: u32 = WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP;
    match (ex, top) {
        (true, _) => new & !BORN | current & BORN,
        (false, true) => new | WS_CLIPSIBLINGS,
        (false, false) => new,
    }
}

/// 置顶（文档「Extended Window Styles」）：顶层窗口里置顶的一层总在不置顶的上面，SetWindowPos 的 HWND_TOPMOST、HWND_NOTOPMOST 改它（ADR 0280）
pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
pub const WS_EX_LAYERED: u32 = 0x0008_0000;
pub const WS_EX_DLGMODALFRAME: u32 = 0x0000_0001;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub const WS_EX_CONTEXTHELP: u32 = 0x400;
pub const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
pub const WS_EX_STATICEDGE: u32 = 0x0002_0000;
/// 文档「Extended Window Styles」：可见时一定在任务栏上有按钮
pub const WS_EX_APPWINDOW: u32 = 0x0004_0000;
pub const WS_EX_NOREDIRECTIONBITMAP: u32 = 0x0020_0000;
/// 这样建出来的窗口有没有自己的底图（文档「Extended Window Styles」的 WS_EX_NOREDIRECTIONBITMAP）：没有的，GDI 画的哪里也不去，
/// 只看得见合成、交换链的内容。子窗口平常画在顶层窗口那张上，这一位不起作用，建的时候又带 WS_EX_LAYERED 的才算
/// （tools/nt-answers/twenty/barewin.cpp 的 child、popup、later）
pub fn bare(child: bool, ex_style: u32) -> bool {
    ex_style & WS_EX_NOREDIRECTIONBITMAP != 0 && (!child || ex_style & WS_EX_LAYERED != 0)
}

/// 从右往左排的（文档「Extended Window Styles」「Window Layout and Mirroring」）
pub const WS_EX_LAYOUTRTL: u32 = 0x0040_0000;

/// 建窗口时依次发的消息（文档「Window Messages」「WM_GETMINMAXINFO」「WM_NCCREATE」「WM_NCCALCSIZE」「WM_CREATE」）
pub const WM_CREATE: u32 = 0x0001;
pub const WM_GETMINMAXINFO: u32 = 0x0024;
pub const WM_NCCREATE: u32 = 0x0081;
pub const WM_NCCALCSIZE: u32 = 0x0083;

/// 显示、激活、画的时候发的消息（文档「Window Messages」「Keyboard Input Notifications」「Painting and Drawing Messages」
/// 「Input Method Manager Messages」里各条消息的页面）
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_MOVE: u32 = 0x0003;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_SETFOCUS: u32 = 0x0007;
pub const WM_KILLFOCUS: u32 = 0x0008;
pub const WM_PAINT: u32 = 0x000F;
/// 文档「WM_SETTEXT」「WM_GETTEXT」「WM_GETTEXTLENGTH」
pub const WM_SETTEXT: u32 = 0x000C;
pub const WM_GETTEXT: u32 = 0x000D;
pub const WM_GETTEXTLENGTH: u32 = 0x000E;
pub const WM_ERASEBKGND: u32 = 0x0014;
/// 别的线程挪了、显示了这个窗口，边框和背景由窗口自己的线程画（文档「WM_SYNCPAINT」）
pub const WM_SYNCPAINT: u32 = 0x0088;
pub const WM_SHOWWINDOW: u32 = 0x0018;
/// 文档「WM_CHILDACTIVATE」：SetWindowPos 摆子窗口、没带 SWP_NOACTIVATE 时发给它
pub const WM_CHILDACTIVATE: u32 = 0x0022;
pub const WM_ACTIVATEAPP: u32 = 0x001C;
pub const WM_WINDOWPOSCHANGING: u32 = 0x0046;
pub const WM_WINDOWPOSCHANGED: u32 = 0x0047;
pub const WM_GETICON: u32 = 0x007F;
pub const WM_NCDESTROY: u32 = 0x0082;
pub const WM_NCPAINT: u32 = 0x0085;
pub const WM_NCACTIVATE: u32 = 0x0086;
pub const WM_SYSCOMMAND: u32 = 0x0112;
/// 文档「WM_SYSCOMMAND」：关窗口
pub const SC_CLOSE: u32 = 0xF060;
/// 文档「WM_SYSCOMMAND」：点菜单栏、按 Alt 进菜单
pub const SC_MOUSEMENU: u32 = 0xF090;
pub const SC_KEYMENU: u32 = 0xF100;
pub const WM_IME_SETCONTEXT: u32 = 0x0281;
pub const WM_IME_NOTIFY: u32 = 0x0282;

/// WM_ACTIVATE 的 wParam 低 16 位（文档「WM_ACTIVATE」）
pub const WA_INACTIVE: u32 = 0;
pub const WA_ACTIVE: u32 = 1;
/// 点鼠标激活的（文档「WM_ACTIVATE」；真 Windows 的 `Window/activate_default`，ADR 0276）
pub const WA_CLICKACTIVE: u32 = 2;
/// 文档「WM_NCHITTEST」「WM_SETCURSOR」「WM_MOUSEACTIVATE」
pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_MOUSEACTIVATE: u32 = 0x0021;
pub const WM_NCHITTEST: u32 = 0x0084;
/// 命中测试的答案：不在窗口上、在客户区
pub const HTNOWHERE: i64 = 0;
pub const HTCLIENT: i64 = 1;
/// WM_MOUSEACTIVATE 的答案（文档「WM_MOUSEACTIVATE」）
pub const MA_ACTIVATE: i64 = 1;
pub const MA_ACTIVATEANDEAT: i64 = 2;
pub const MA_NOACTIVATE: i64 = 3;
pub const MA_NOACTIVATEANDEAT: i64 = 4;
/// WM_SIZE 的 wParam（文档「WM_SIZE」）
pub const SIZE_RESTORED: u64 = 0;

/// ShowWindow 的命令（文档「ShowWindow」）
pub const SW_HIDE: u32 = 0;
pub const SW_SHOWNORMAL: u32 = 1;
pub const SW_SHOWNOACTIVATE: u32 = 4;
pub const SW_SHOW: u32 = 5;
pub const SW_SHOWNA: u32 = 8;
pub const SW_SHOWDEFAULT: u32 = 10;

/// SetWindowPos 的标志（文档「SetWindowPos」「WINDOWPOS」）
pub const SWP_NOSIZE: u32 = 0x0001;
pub const SWP_NOMOVE: u32 = 0x0002;
pub const SWP_NOZORDER: u32 = 0x0004;
pub const SWP_NOREDRAW: u32 = 0x0008;
pub const SWP_NOACTIVATE: u32 = 0x0010;
pub const SWP_FRAMECHANGED: u32 = 0x0020;
pub const SWP_SHOWWINDOW: u32 = 0x0040;
pub const SWP_HIDEWINDOW: u32 = 0x0080;
/// 客户区的画面不搬
pub const SWP_NOCOPYBITS: u32 = 0x0100;
pub const SWP_NOOWNERZORDER: u32 = 0x0200;
pub const SWP_NOSENDCHANGING: u32 = 0x0400;
/// 不产生 WM_SYNCPAINT（文档「SetWindowPos」）
pub const SWP_DEFERERASE: u32 = 0x2000;
/// 窗口在别的线程上的不等它摆完（文档「SetWindowPos」）
pub const SWP_ASYNCWINDOWPOS: u32 = 0x4000;
/// SetWindowPos 收的标志。文档「SetWindowPos」列的，再加第 16、17 位（没有写，真 Windows 2025 的 `Window/out_bits` 照收）；
/// 别的答 FALSE、错误码 1004（`WINDOWPOS` 里的 SWP_NOCLIENTSIZE、SWP_STATECHANGED 这些也是）
pub const SWP_ACCEPTED: u32 = 0x3_67FF;
/// DeferWindowPos 另外不收的：SWP_NOSENDCHANGING、SWP_DEFERERASE、SWP_ASYNCWINDOWPOS、第 17 位，错误码 87（`Window/out_bits`）
pub const SWP_NOT_DEFERRED: u32 = 0x2_6400;
/// 「WINDOWPOS」里列着、SetWindowPos 不收的：客户区大小没变、位置没变，状态变了
pub const SWP_NOCLIENTSIZE: u32 = 0x0800;
pub const SWP_NOCLIENTMOVE: u32 = 0x1000;
pub const SWP_STATECHANGED: u32 = 0x8000;
/// 放到最上面（文档「SetWindowPos」的 hWndInsertAfter）
pub const HWND_TOP: u32 = 0;

/// RedrawWindow 的标志（文档「RedrawWindow」）
pub const RDW_INVALIDATE: u32 = 0x0001;
pub const RDW_ERASE: u32 = 0x0004;
pub const RDW_VALIDATE: u32 = 0x0008;
pub const RDW_UPDATENOW: u32 = 0x0100;
pub const RDW_ERASENOW: u32 = 0x0200;
pub const RDW_FRAME: u32 = 0x0400;

/// 文档「WINDOWPOS」：窗口、放在谁后面、x、y、宽、高、标志（x64 上 40 字节，最后 4 个字节是对齐空出来的）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowPos {
    pub hwnd: u64,
    pub after: u64,
    pub x: i32,
    pub y: i32,
    pub cx: i32,
    pub cy: i32,
    pub flags: u32,
}

pub const WINDOW_POS_SIZE: usize = 40;

/// 程序说窗口摆哪、多大，真 Windows 只认 16 位：位置收进 [-32768, 32767]，宽高收进 [0, 65535]（farpos.c 的 make_*、move_*）。
/// 窗口过程在 WM_WINDOWPOSCHANGING 里改的、SetWindowPlacement 给的不收（同一题的 edit_*、place_*）
pub fn reachable((x, y): (i32, i32)) -> (i32, i32) {
    let near = |v: i32| v.clamp(i16::MIN.into(), i16::MAX.into());
    (near(x), near(y))
}

/// 同 [`reachable`]，宽高
pub fn holdable((cx, cy): (i32, i32)) -> (i32, i32) {
    (cx.clamp(0, u16::MAX.into()), cy.clamp(0, u16::MAX.into()))
}

impl WindowPos {
    /// 程序给 SetWindowPos 这几个的：说了不挪、不改大小的那两样照原样留着（minpos.c 的消息里看得到原数）
    pub fn asked(self) -> WindowPos {
        let (x, y) = if self.flags & SWP_NOMOVE != 0 { (self.x, self.y) } else { reachable((self.x, self.y)) };
        let (cx, cy) = if self.flags & SWP_NOSIZE != 0 { (self.cx, self.cy) } else { holdable((self.cx, self.cy)) };
        WindowPos { x, y, cx, cy, ..self }
    }
}

/// DefWindowProc 替窗口记着的几样
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// WM_SETICON 给的大、小图标
    pub icon_big: u64,
    pub icon_small: u64,
    /// WM_GETICON 的 ICON_SMALL2 后备。窗口自己持有，从不当成程序设的小图标交回。
    pub icon_copy: u64,
    /// WM_SETHOTKEY 给的
    pub hotkey: u32,
    /// 焦点框、加速键下划线藏没藏（WM_QUERYUISTATE 答的）
    pub ui_state: u16,
    /// 是主人最小化时跟着藏起来的（WM_SHOWWINDOW 的 SW_PARENTCLOSING）
    pub hidden_with_owner: bool,
    /// 标题栏画成活动的（WM_NCACTIVATE 说的）
    pub caption_active: bool,
    /// ncclip 的 Clip/bare_* 和 Keep/kid_caption_3：上次 WM_NCCALCSIZE 明确留下整窗客户区时的样式。
    /// 只换样式、还没重算的，不能把旧客户区当成程序给新边框的答复。
    pub full_client_style: u32,
    /// 底座画的标题栏按钮（文档「Parts and States」）：命中号、是否按下。0 是都不亮。
    pub caption_button: (u8, bool),
}

impl WindowPos {
    /// 微软「SetWindowPos」、Window/layout_defer_no_move：SWP_NOMOVE 忽略两轴。
    /// 子窗相对父客户区，换到屏幕坐标越过 LONG 的范围就不可能等于表里的位置。
    /// 这里只判相等，不把绕回或截断后的坐标当成实际落点。
    pub fn same_position(&self, window: Rect, origin: (i32, i32)) -> bool {
        self.flags & SWP_NOMOVE != 0
            || (origin.0.checked_add(self.x) == Some(window.left) && origin.1.checked_add(self.y) == Some(window.top))
    }

    /// 别的线程的窗口带 SWP_NOSENDCHANGING 摆，本来就是这样的，不等那条线程、马上答成了（真 Windows 2025 的 `Window/out_nosend_*`；
    /// 不带的照样等，它要发 WM_WINDOWPOSCHANGING）。`w` 是它现在的样子，`origin` 是父窗口客户区的左上角。算「一样」的：不动 Z 序，或者
    /// 本来不置顶的取消置顶；没带 SWP_FRAMECHANGED；位置、大小、看不看得见都不变；子窗口还要带 SWP_NOACTIVATE（要发 WM_CHILDACTIVATE）
    pub fn already(&self, w: &Window, origin: (i32, i32)) -> bool {
        let has = |flag: u32| self.flags & flag != 0;
        let visible = w.style & WS_VISIBLE != 0;
        let child = w.style & WS_CHILD != 0;
        let plain = !child && w.ex_style & WS_EX_TOPMOST == 0 && self.after as u32 == HWND_NOTOPMOST;
        has(SWP_NOSENDCHANGING)
            && !has(SWP_FRAMECHANGED)
            && (has(SWP_NOZORDER) || plain)
            && self.same_position(w.window, origin)
            && (has(SWP_NOSIZE) || (self.cx, self.cy) == (w.window.width(), w.window.height()))
            && (!has(SWP_SHOWWINDOW) || visible)
            && (!has(SWP_HIDEWINDOW) || !visible)
            && (!child || has(SWP_NOACTIVATE))
    }

    pub fn to_bytes(&self) -> [u8; WINDOW_POS_SIZE] {
        let mut b = [0u8; WINDOW_POS_SIZE];
        b[0..8].copy_from_slice(&self.hwnd.to_le_bytes());
        b[8..16].copy_from_slice(&self.after.to_le_bytes());
        for (i, v) in [self.x, self.y, self.cx, self.cy].into_iter().enumerate() {
            b[16 + i * 4..20 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        b[32..36].copy_from_slice(&self.flags.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Option<WindowPos> {
        let b: &[u8; WINDOW_POS_SIZE] = b.get(..WINDOW_POS_SIZE)?.try_into().ok()?;
        let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        Some(WindowPos {
            hwnd: u64::from_le_bytes(b[0..8].try_into().unwrap()),
            after: u64::from_le_bytes(b[8..16].try_into().unwrap()),
            x: word(16) as i32,
            y: word(20) as i32,
            cx: word(24) as i32,
            cy: word(28) as i32,
            flags: word(32),
        })
    }
}

/// 文档「CREATESTRUCTW」（64 位 80 字节）：0 lpCreateParams、8 hInstance、0x10 hMenu、0x18 hwndParent、0x20 cy、0x24 cx、
/// 0x28 y、0x2c x、0x30 style、0x38 lpszName、0x40 lpszClass、0x48 dwExStyle
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreateStruct {
    pub params: u64,
    pub instance: u64,
    pub menu: u64,
    pub parent: u64,
    pub cy: i32,
    pub cx: i32,
    pub y: i32,
    pub x: i32,
    pub style: u32,
    pub name: u64,
    pub class: u64,
    pub ex_style: u32,
}

pub const CREATE_STRUCT_SIZE: usize = 80;

impl CreateStruct {
    pub fn to_bytes(&self) -> [u8; CREATE_STRUCT_SIZE] {
        let mut b = [0; CREATE_STRUCT_SIZE];
        for (at, v) in [
            (0, self.params),
            (8, self.instance),
            (0x10, self.menu),
            (0x18, self.parent),
            (0x38, self.name),
            (0x40, self.class),
        ] {
            b[at..at + 8].copy_from_slice(&v.to_le_bytes());
        }
        for (at, v) in [(0x20, self.cy), (0x24, self.cx), (0x28, self.y), (0x2c, self.x)] {
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        b[0x30..0x34].copy_from_slice(&self.style.to_le_bytes());
        b[0x48..0x4c].copy_from_slice(&self.ex_style.to_le_bytes());
        b
    }

    /// 不够 80 字节答 None
    pub fn from_bytes(b: &[u8]) -> Option<CreateStruct> {
        let b = b.get(..CREATE_STRUCT_SIZE)?;
        let long = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        Some(CreateStruct {
            params: long(0),
            instance: long(8),
            menu: long(0x10),
            parent: long(0x18),
            cy: word(0x20) as i32,
            cx: word(0x24) as i32,
            y: word(0x28) as i32,
            x: word(0x2c) as i32,
            style: word(0x30),
            name: long(0x38),
            class: long(0x40),
            ex_style: word(0x48),
        })
    }
}

/// 宽高照 MINMAXINFO（10 个数，[`crate::zoom::min_max_info`]）里最小、最大能拖到多大夹住，不小于 0
pub fn within(info: &[i32; 10], cx: i32, cy: i32) -> (i32, i32) {
    (cx.min(info[8]).max(info[6]).max(0), cy.min(info[9]).max(info[7]).max(0))
}

/// 刚显示时 WM_WINDOWPOSCHANGED 的标志里真 Windows 多给的一位、刚隐藏时多给的一位（文档没写；
/// 真 Windows 2022、2025 的 `Window/show_detail` 10001843、`destroy_detail` 20001897、`hide_flags`）
pub const SWP_SHOWN_EXTRA: u32 = 0x1000_0000;
pub const SWP_HIDDEN_EXTRA: u32 = 0x2000_0000;

/// 刚显示（`shown`）、刚隐藏（`hidden`）的窗口在 WM_WINDOWPOSCHANGED 的标志里多给哪一位（ADR 0275）。
/// 照真 Windows 2022、2025 的 `Window/hide_flags` 五种窗口（普通的、没主人的弹出窗口、有主人的、工具窗口、有主人但 WS_EX_APPWINDOW 的）：
/// 显示的那位工具窗口（WS_EX_TOOLWINDOW，没有 WS_EX_APPWINDOW）不给，别的都给；隐藏的那位工具窗口、有主人的（都没有 WS_EX_APPWINDOW）不给
pub fn show_hide_extra(shown: bool, hidden: bool, owner: u32, ex_style: u32) -> u32 {
    let app = ex_style & WS_EX_APPWINDOW != 0;
    let tool = ex_style & WS_EX_TOOLWINDOW != 0 && !app;
    let owned = owner != 0 && !app;
    if shown && !tool {
        SWP_SHOWN_EXTRA
    } else if hidden && !tool && !owned {
        SWP_HIDDEN_EXTRA
    } else {
        0
    }
}

/// 窗口表最多几格：低 16 位从 0x20 起、隔 2，到 0xFFFE 为止
const MOST: usize = (0x1_0000 - 0x20) / 2;
/// 画的时候往上看几层父窗口（[`Windows::covering`]，防转圈）
const DEEPEST: usize = 64;

/// 一个窗口。矩形都是屏幕坐标
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Window {
    /// 文档「GetWindowDpiAwarenessContext」，创建时的感知。
    pub dpi_context: u32,
    /// HiDpi/4_view0～6_view0：没有单独切过的跟随进程第一次声明。
    pub follows_process: bool,
    /// 文档「DPI_HOSTING_BEHAVIOR」：记建父窗口时的选择。
    pub mixed_host: bool,
    /// ADR 0331：包括更新区、形状和画面，一个点是否画两个像素。
    pub retina: bool,
    /// 「COMPOSITIONFORM」：组合文字在本窗口客户区里的位置，挪窗口时跟着客户区走。
    pub composition_rect: Option<Rect>,
    pub candidate_rect: Option<Rect>,
    /// ITextStoreACP::GetTextExt：布局失效时仍能退回程序显式给的 IMM 位置。
    pub tsf_rect: Option<Rect>,
    /// 微软 RegisterTouchWindow、IsTouchWindow：登记在单个窗口上。Some(0) 也收触控。
    pub touch_flags: Option<u8>,
    /// 类的原子
    pub class: u16,
    /// 现在的窗口过程、它收不收 A 版的字、刚建时的是哪个（[`crate::winproc`]）
    pub procedure: u64,
    pub takes_ansi: bool,
    pub first: crate::winproc::Procedure,
    /// 过程交进来时的地址，和它算哪一版（IsWindowUnicode 是不是答「不是」）；系统的类里两版来问都给地址的（[`crate::winproc`]）
    pub address: u64,
    pub shown_ansi: bool,
    pub both_versions: bool,
    /// 系统的滚动条，用 A 版的函数建的
    pub scroll_ansi: bool,
    /// 用 A 版的 CreateWindowEx 建的，或者是 A 版的多文档客户窗口里的子窗口
    pub made_ansi: bool,
    /// 已经发过 WM_DESTROY，还没拿掉（IsWindowInDestroy）
    pub in_destroy: bool,
    pub style: u32,
    pub ex_style: u32,
    pub window: Rect,
    pub client: Rect,
    /// 子窗口的父窗口；不是子窗口的是 0（父窗口是桌面）
    pub parent: u32,
    /// 不是子窗口时，建窗口给的父窗口当主人（文档「Window Features」的 Owned Windows）
    pub owner: u32,
    pub instance: u64,
    /// 菜单，子窗口是它的号
    pub menu: u64,
    /// 窗口菜单（文档「GetSystemMenu」）：头一回有人要才建，0 是还没建
    pub system_menu: u64,
    /// 文档「Private Display Device Contexts」：只给 CS_OWNDC，第一次领取前是 Some(0)，销毁窗口才归还。
    pub private_dc: Option<u32>,
    /// 正闪着（FlashWindowEx 叫过、还没叫停）
    pub flashing: bool,
    /// 哪条线程建的
    pub thread: u64,
    /// 在哪个桌面上（[`crate::winstation::UserObject::id`]，建它的线程的）
    pub desktop: u64,
    /// 主人（子窗口是父窗口）在另一条线程上时，两条线程的输入为它连着一回（[`crate::attach`]）：那条线程，没有的是 0
    pub joined: u64,
    /// 窗口的文字（标题），不带结尾的 0
    pub text: Vec<u16>,
    /// 还要画的地方（更新区域，客户区坐标，ADR 0277）：不是空的、窗口看得见时队列里有 WM_PAINT，UpdateWindow 当场发
    /// （文档「The WM_PAINT Message」）
    pub update: crate::paint::Update,
    /// 类的背景画刷（注册类时给的 hbrBackground：画刷句柄，或者系统颜色号加 1；0 是没有），DefWindowProc 擦背景用
    pub background: u64,
    /// 还没收到过 WM_SIZE、WM_MOVE（建窗口时不发，第一次显示时发）
    pub need_size: bool,
    /// 还在 CreateWindowEx 里头（WM_CREATE 还没答完）：EnableNonClientDpiScaling 只这时候算数
    pub being_made: bool,
    /// 程序自己放的一格（GWLP_USERDATA，ADR 0280）
    pub user_data: u64,
    /// 多出来的字节（类的 cbWndExtra，建窗口时全是 0，ADR 0280）
    pub extra: Vec<u8>,
    /// 平常（没最小化、没最大化）时的位置：最小化、最大化以前记下（顶层窗口是屏幕坐标，子窗口从父窗口客户区算），
    /// 平常的时候以 `window` 为准
    pub normal: Rect,
    /// 微软「MonitorFromWindow」看最小化前的矩形。最大化后挪过屏的，不能拿
    /// WINDOWPLACEMENT 的普通位置代替。和 normal 一样用本窗的单位。
    pub minimized_from_max: Option<Rect>,
    /// 最小化以前是最大化着的，还原时回到最大化（WPF_RESTORETOMAXIMIZED）
    pub restore_max: bool,
    /// 弹窗：主人最小化时跟着藏起来的（[`crate::zoom::SW_PARENTCLOSING`]），主人还原时再出来
    pub parked: bool,
    /// 最小化、最大化时摆在哪（WINDOWPLACEMENT 的 ptMinPosition、ptMaxPosition，SetWindowPlacement 给的；还没给过是 -1,-1）
    pub min_position: (i32, i32),
    pub max_position: (i32, i32),
    /// 消息窗口（建的时候父窗口给的是 HWND_MESSAGE，ADR 0286）：不在桌面的顶层窗口里，EnumWindows、EnumThreadWindows 不列，
    /// FindWindow 在顶层窗口后面找它们（真 Windows 的 `Window/find_top`、`enum_thread`）
    pub message: bool,
    /// 对话框的信息（借来的 user32 放的 DIALOGINFO 指针，SetDialogInfo、GetDialogInfo，ADR 0286），不是对话框的是 0
    pub dialog: u64,
    /// MDI 客户区窗口的信息（借来的 user32 放的指针，SetMDIClientInfo、GetMDIClientInfo），不是的是 0
    pub mdi_client: u64,
    /// 主人那一串最上面的窗口上：这一串里最后激活的是谁（文档「GetLastActivePopup」）；0 是还没有
    pub last_popup: u32,
    /// DefWindowProc 替它记着的（[`crate::defproc`]）
    pub kept: Kept,
    /// 第几回激活的（[`Windows::note_activated`]，[`Windows::next_active`] 要），越大越近；0 是没激活过
    pub activated: u64,
    /// 自带控件的种类，0 是还没记：借来的 user32 用 NtUserSetWindowFNID 记（补丁 0031），滚动条、MDI 客户区底座自己记。
    /// 高 8 位是哪一种（[`FNID_CLOSED`] 起的几个），低 8 位是要几个字节
    pub fnid: u16,
    /// 自带控件记自己东西的地方，记种类时照它要的大小备好（[`Window::own_bytes`]）
    pub private: Vec<u8>,
    /// 窗口的属性（SetProp、GetProp、RemoveProp，ADR 0286）：原子、值、是不是用名字加的（拿掉时要把全局原子减一次）
    pub props: Vec<(u16, u64, bool)>,
    /// SetWindowContextHelpId 记的号
    pub help_id: u32,
    /// 窗口自己的两条滚动条（横的、竖的，[`crate::scroll`]）：带滚动条样式建的、设过的才有
    pub scroll: Option<[crate::scroll::Bar; 2]>,
    /// 透明的样子（WS_EX_LAYERED）
    pub layer: crate::layered::Layer,
    /// 哪里是玻璃（DwmExtendFrameIntoClientArea、DwmEnableBlurBehindWindow）
    pub glass: crate::layered::Glass,
    /// DwmSetWindowAttribute 说的那几样
    pub frame: crate::frame::Frame,
    /// 没有自己的底图（[`bare`]）：建的时候定，以后改样式不变
    pub bare: bool,
    /// 窗口的形状（文档「SetWindowRgn」）：从窗口左上角算，不跟着窗口变大变小；没设的是 None，外面的画不到、点不到。
    /// 从右往左的窗口（WS_EX_LAYOUTRTL）也是从左上角算（[`crate::shape::mirrored`]）
    pub shape: Option<std::sync::Arc<Region>>,
    /// 上次摆的时候边框里有哪几样（[`Window::has_parts`]）
    pub parts: u32,
    /// 让不让截（SetWindowDisplayAffinity，[`affinity_ok`]）；0 是谁都能截
    pub affinity: u32,
}

/// [`Window::fnid`] 的高 8 位，前三个和补丁 0031 里的一样。列表框、静态
pub const FNID_CLOSED: u16 = 0;
/// 编辑框
pub const FNID_EDIT: u16 = 1;
/// 按钮
pub const FNID_BUTTON: u16 = 2;
/// 滚动条
pub const FNID_SCROLL_BAR: u16 = 3;
/// MDI 客户区
pub const FNID_MDI_CLIENT: u16 = 4;
/// 补丁 0526 的第 5 版组合框。私有字节仍照 FNID_CLOSED。
pub const FNID_COMBO: u16 = 5;

/// SetWindowDisplayAffinity 收哪些值（文档只写了 0、1、0x11）：真 Windows 2025 的 `Affinity/*` 收 0、1、0x10、0x11、0x80000001，
/// 不收 2；别的没问过，照低四位是 0、1 的收
pub fn affinity_ok(value: u32) -> bool {
    value & 0xf <= 1
}

impl Window {
    #[inline]
    pub fn scale(&self) -> i32 {
        1 + i32::from(self.retina)
    }

    /// 真 Windows HiDpi/4_view0～6_view0：旧窗口也认新声明。
    /// ADR 0331：保持屏幕上的点不动，重建像素时重新要整幅画面。
    pub fn declare_dpi(&mut self, context: u32, scale: i32) -> bool {
        if !self.follows_process {
            return false;
        }
        self.follows_process = false;
        self.dpi_context = context;
        self.rescale(scale)
    }

    /// 微软「WM_DPICHANGED」：新大小只是建议。先换原点和 DPI，程序采纳建议调用
    /// SetWindowPos 时才真改大小，才能照常收到 WM_SIZE，重建交换链。
    pub fn change_monitor(&mut self, scale: i32) -> bool {
        let (window, client) = (self.window, self.client);
        if !self.rescale(scale) {
            return false;
        }
        let preserve = |r: Rect, old: Rect| Rect {
            right: r.left.saturating_add(old.width()),
            bottom: r.top.saturating_add(old.height()),
            ..r
        };
        self.window = preserve(self.window, window);
        self.client = preserve(self.client, client);
        self.update.invalidate(Rect { right: client.width(), bottom: client.height(), ..Rect::default() }, true);
        true
    }

    /// ADR 0339：换屏时复用晚声明的画面重建，保留窗口原来的感知。
    pub fn rescale(&mut self, scale: i32) -> bool {
        let old = self.scale();
        if old == scale {
            return false;
        }
        self.retina = scale == 2;
        self.window = self.window.in_scale(old, scale);
        self.client = self.client.in_scale(old, scale);
        self.normal = self.normal.in_scale(old, scale);
        self.minimized_from_max = self.minimized_from_max.map(|r| r.in_scale(old, scale));
        self.tsf_rect = self.tsf_rect.map(|r| r.in_scale(old, scale));
        self.candidate_rect = self.candidate_rect.map(|r| r.in_scale(old, scale));
        self.composition_rect = self.composition_rect.map(|r| r.in_scale(old, scale));
        self.min_position = crate::metrics::position_in(self.min_position, old, scale);
        self.max_position = crate::metrics::position_in(self.max_position, old, scale);
        self.shape = self.shape.as_ref().map(|r| Arc::new(r.in_scale(old, scale)));
        self.update.clear();
        self.update
            .invalidate(Rect { right: self.client.width(), bottom: self.client.height(), ..Rect::default() }, true);
        self.update.owe_whole_frame();
        true
    }

    /// Window/zo_state_*：WM_WINDOWPOSCHANGING 时已经换了样式。和样式一起记，
    /// 让回调里查屏也看见最小化前的位置。初建就最小化的仍用 normal。
    pub fn change_state(&mut self, to: crate::zoom::State) {
        use crate::zoom::State;
        if to != State::Minimized {
            self.minimized_from_max = None;
        } else if State::of(self.style) != State::Minimized {
            self.minimized_from_max = (self.is_top() && self.style & WS_MAXIMIZE != 0).then_some(self.window);
        }
        self.style = to.apply(self.style);
    }

    /// 微软「MonitorFromWindow」：交集在同一单位比，最小化时不看停放点。
    pub fn monitor_rect(&self) -> Rect {
        if self.style & WS_MINIMIZE != 0 {
            self.minimized_from_max.unwrap_or(self.normal)
        } else {
            self.window
        }
    }

    /// 是顶层窗口，只收消息的不算
    pub fn is_top(&self) -> bool {
        self.parent == 0 && !self.message
    }

    /// 是看得见的顶层窗口
    pub fn seen(&self) -> bool {
        self.is_top() && self.style & WS_VISIBLE != 0
    }

    /// 真机 edit/top.c：第 5 版组合框建好时没凸边，即使还带 WS_DLGFRAME 或 WS_THICKFRAME。
    /// 在控件改完自己的样式以后、头一次算客户区以前去掉。程序之后再换样式，沿用原来的处理。
    pub fn finish_nc_create(&mut self) -> Rect {
        if self.fnid >> 8 == FNID_COMBO {
            self.ex_style &= !WS_EX_WINDOWEDGE;
        }
        self.window
    }

    /// 真机 edit/top.c：去掉凸边，浅边、对话框内线和调大小的那几圈仍在。
    pub fn default_client(&self, menu: bool, window: Rect) -> Rect {
        let flat = self.fnid >> 8 == FNID_COMBO && self.ex_style & WS_EX_WINDOWEDGE == 0;
        client_and_bars(self.style, self.ex_style, menu, window, flat).0
    }

    /// 自带控件记自己东西（字体、图标的句柄）的字节。说过要几个的（[`Window::fnid`]）另放一处，不和窗口多出来的字节合用：
    /// 类上写着的只有 8 个，64 位的 Static 要 16 个；程序照它再做一个类、多要几个字节的，自己放的不能被盖掉
    /// （真 Windows 2025 的 `StaticImage/icon`、`superclass`）。没说过的还是窗口多出来的字节
    pub fn own_bytes(&mut self) -> &mut Vec<u8> {
        if self.fnid == 0 {
            &mut self.extra
        } else {
            &mut self.private
        }
    }

    /// 程序要读写（`write`）窗口多出来的字节里从 `at` 起的 `size` 个（[`crate::long::field`] 认过、放得下的）：在哪一份里；不给的答 None，
    /// 错误码是 ERROR_INVALID_INDEX。自带控件类上写着的那几个是控件自己的，读、写都不给，不然写坏了控件下一条消息就崩
    /// （真 Windows 2025 的 `CtlBytes/*`）；编辑框读得到位置 0，按钮位置 0 的 16 位（按着没按着）能读能写。
    /// 照它再做的类多要的字节在后面，随便用
    pub fn program_bytes(&mut self, at: usize, size: usize, write: bool) -> Option<&mut Vec<u8>> {
        let kind = self.fnid >> 8;
        let own = match kind {
            FNID_SCROLL_BAR => 80,
            FNID_MDI_CLIENT => 16,
            _ => 8,
        };
        if self.fnid == 0 || at >= own {
            return Some(&mut self.extra);
        }
        match (kind, at) {
            (FNID_EDIT, 0) if !write && size >= 4 && size <= self.private.len() => Some(&mut self.private),
            (FNID_BUTTON, 0) if size == 2 && size <= self.private.len() => Some(&mut self.private),
            // 真 Windows 2025 的 ctlbytes 和 ctlbytes32（MDIClient_word、long、ptr）：
            // 位置 0 都能读，能写 WORD。LONG 只有 64 位程序能写，不能按宿主的位数判断。
            (FNID_MDI_CLIENT, 0) if !write || size == 2 || (size == 4 && !crate::wow::is_on()) => Some(&mut self.extra),
            _ => None,
        }
    }

    /// 自带控件头一回说自己是哪一种、要几个字节；说过的不改。答和记着的一不一样
    pub fn note_kind(&mut self, fnid: u16) -> bool {
        if self.fnid == 0 {
            self.fnid = fnid;
            self.private = vec![0; usize::from(fnid & 0xff)];
        }
        self.fnid == fnid
    }

    /// 上屏时看着是什么
    pub fn look(&self) -> crate::layered::Look {
        let shape = self.shape.clone().filter(|_| self.parent == 0);
        let bare = self.unpainted();
        let look = crate::layered::Look::of(self.layer, self.glass.bared(bare), self.style).shaped(shape);
        look.cloaked(self.parent == 0 && self.frame.cloaked)
    }

    /// GDI 画在它上面的哪里也看不见：没有底图，或者带 WS_EX_LAYERED 还没说过怎么透明。它和它里头的可见区域都是空的，
    /// 也不挡着谁（barewin.cpp 的 region）；合成、交换链的内容照样看得见（child、popup）
    pub fn unpainted(&self) -> bool {
        // 去掉了 WS_EX_LAYERED 的子窗口又画在顶层窗口那张上（barewin.cpp 的 later）
        let bare = self.bare && (self.parent == 0 || !self.layer.is_plain());
        !self.layer.is_updated() && (bare || !self.layer.draws())
    }

    /// 屏幕上看，窗口占着哪一块：有形状的是形状落在窗口里的那块，没有的是整个矩形
    pub fn extent(&self) -> Region {
        extent(self.window, self.shape.as_deref())
    }

    /// 屏幕上的这一点（在窗口矩形里的）在不在形状里
    fn shape_has(&self, x: i32, y: i32) -> bool {
        self.shape
            .as_ref()
            .is_none_or(|shape| shape.contains(x.saturating_sub(self.window.left), y.saturating_sub(self.window.top)))
    }

    /// 边框里有哪几样：滚动条、菜单，最小化着没有。变了的报 EVENT_OBJECT_REORDER（真 Windows 2025 的 `Events/scroll` 的 bar、
    /// `menubar` 的 set、`top_state` 的 min；最大化、去掉最大化按钮的没有）
    pub fn has_parts(&self) -> u32 {
        self.style & (WS_VSCROLL | WS_HSCROLL | WS_MINIMIZE) | u32::from(self.style & WS_CHILD == 0 && self.menu != 0)
    }

    /// 屏幕上的这一点在不在窗口里（[`Window::extent`]）
    pub fn has(&self, x: i32, y: i32) -> bool {
        let r = &self.window;
        x >= r.left && x < r.right && y >= r.top && y < r.bottom && self.shape_has(x, y)
    }

    /// 边框、标题栏是不是我们自己画：[`has_own_frame`] 那些，和有形状的——Mac 的窗口只会画整扇的边框，剪不出形状
    pub fn draws_frame(&self) -> bool {
        self.shape.is_some() || has_own_frame(self.style)
    }

    /// 客户区外面有没有我们自己画的：边框、滚动条、菜单栏。平常的顶层窗口一样也没有，收到 WM_NCPAINT 不用先算边框是哪一圈
    pub fn paints_outside(&self) -> bool {
        // 子窗口的那一格是 ID，不是菜单
        let menu = self.style & WS_CHILD == 0 && self.menu != 0;
        menu || self.style & (WS_VSCROLL | WS_HSCROLL) != 0 || self.draws_frame()
    }

    /// 顶层窗口的画面盖住哪一块（屏幕坐标，[`canvas_rect`]）。画面是程序交来的、有形状的盖住整个窗口
    pub fn canvas(&self) -> Rect {
        if self.layer.is_updated() || self.shape.is_some() {
            return holdable_canvas(self.window);
        }
        let _units = crate::metrics::layout_at(self.scale());
        holdable_canvas(canvas_rect(self.style, self.ex_style, self.window, self.client))
    }
}

struct Slot {
    /// 整个桌面里的第几格（句柄的低 16 位）
    index: usize,
    /// 这一格用到第几次了（句柄的高 16 位）
    uses: u16,
    window: Option<Window>,
    /// 顶层窗口的 Z 序：越大越在上面（ADR 0273）。新建的在最上面
    z: u64,
    /// 它的子窗口（只是下一层）在表里的第几个，次序不定：画一笔要问盖着的兄弟（[`Windows::covering`]），不用把整张表过一遍。
    /// 建、换父窗口、没了的时候跟着改（[`Windows::link`]、[`Windows::unlink`]），[`Window::parent`] 不能从别处改
    kids: Vec<u32>,
}

/// [`Windows::children_near`] 答的一个子窗口
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Near {
    pub hwnd: u32,
    pub window: Rect,
    /// [`Window::shape`]
    pub shape: Option<std::sync::Arc<Region>>,
    /// 带 WS_CLIPSIBLINGS
    pub clips: bool,
    /// 带 WS_EX_TRANSPARENT
    pub see_through: bool,
}

impl Near {
    /// 占着屏幕上哪一块（[`Window::extent`]）
    pub fn extent(&self) -> Region {
        extent(self.window, self.shape.as_deref())
    }

    /// 只留在 `area`（屏幕坐标）里的那一截，形状跟着
    fn within(self, area: &Rect) -> Near {
        let cut = crate::paint::intersect(&self.window, area);
        let shape = self.shape.map(|shape| {
            std::sync::Arc::new(shape.offset(self.window.left, self.window.top).seen_from(cut.left, cut.top))
        });
        Near { window: cut, shape, ..self }
    }
}

/// [`Windows::covering`] 答的
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Covering {
    /// 裁到每一层父窗口的客户区里以后剩下的外框
    pub left: Rect,
    /// 它自己、它每一层父窗口的形状（屏幕坐标），只能画在这些里头
    pub inside: Vec<Region>,
    /// 盖在上面的，没有形状的
    pub over: Vec<Rect>,
    /// 盖在上面的，有形状的（平时是空的：每画一笔都要问，没有形状的只抄四个数）
    pub shaped: Vec<Near>,
}

impl Slot {
    #[inline]
    fn handle(&self) -> u32 {
        u32::from(self.uses) << 16 | (0x20 + 2 * self.index) as u32
    }
    fn near_at(&self, w: &Window, scale: i32) -> Near {
        let mut n = self.near(w);
        if w.scale() != scale {
            n.window = n.window.in_scale(w.scale(), scale);
            n.shape = n.shape.map(|r| Arc::new(r.in_scale(w.scale(), scale)));
        }
        n
    }

    fn near(&self, w: &Window) -> Near {
        Near {
            hwnd: self.handle(),
            window: w.window,
            shape: w.shape.clone(),
            clips: w.style & WS_CLIPSIBLINGS != 0,
            see_through: w.ex_style & WS_EX_TRANSPARENT != 0,
        }
    }

    /// 排 Z 序用：置顶的顶层窗口一层，在不置顶的上面（ADR 0280），同一层里看 z
    fn rank(&self) -> Rank {
        (self.window.as_ref().is_some_and(|w| w.parent == 0 && w.ex_style & WS_EX_TOPMOST != 0), self.z)
    }
}

/// 子窗口的 Z 值从这里往下数（后建的更小、在下面）；顶层窗口的从 1 往上数，两种不比
const CHILD_Z: u64 = u64::MAX / 2;

/// 桌面窗口的句柄（GetDesktopWindow，ADR 0286）：不在窗口表里（表里的句柄低 16 位从 0x20 起），
/// 真 Windows 的 `Window/desktop_window`
pub const DESKTOP: u32 = 0x1_0010;
/// 外壳的窗口（文档「GetShellWindow」：Progman，铺满整个屏幕，在所有窗口下面）。和桌面窗口一样不在窗口表里，牌由宿主给（[`Others::shell`]）
pub const SHELL: u32 = 0x1_0012;
/// ADR 0325：没开任务栏时按类名找得到的隐藏窗口，和 Progman 一样由外壳持有。
pub const TRAY: u32 = 0x1_0014;

/// GetWindow 的几种关系（文档「GetWindow」）
pub const GW_HWNDFIRST: u32 = 0;
pub const GW_HWNDLAST: u32 = 1;
pub const GW_HWNDNEXT: u32 = 2;
pub const GW_HWNDPREV: u32 = 3;
pub const GW_OWNER: u32 = 4;
pub const GW_CHILD: u32 = 5;
pub const GW_ENABLEDPOPUP: u32 = 6;

/// 窗口句柄整个桌面一份（tools/nt-answers/firefox/xwin.c 的 `handle_differs`：别的进程的窗口，低 16 位也不和自己的一样），
/// 所以每个进程要多少窗口就一段一段地占：一段 [`BLOCK`] 个，谁占了哪段记在几个进程共用的表里（[`Claim`]）
pub const BLOCK: usize = 64;
/// 一共几段（末尾不满一段的 48 个不用）
pub const BLOCKS: usize = MOST / BLOCK;

/// 一个进程最多几段：再多的开不出来，剩下的留给别的进程（文档「User Objects」：每个进程一万个；真 Windows 2025 的 two/full.c
/// 开到第 9999 扇为止，错误码 1158，别的进程照样开）
const BLOCKS_EACH: usize = 10_000 / BLOCK;

/// 句柄的高 16 位从 1 数到这里再从头来：最高位留着不用，句柄当 32 位有符号数扩展时不会变成负的
const USES: u16 = 0x3fff;

/// 再占一段，答第几段；答 None 是满了
pub type Claim = Box<dyn Fn() -> Option<usize> + Send + Sync>;

/// 顶层窗口在 Z 序里的地方，越大越在上面（[`Windows::rank`]）：置顶的一层在上，同一层里看 Z 值
pub type Rank = (bool, u64);

/// 排次序用：Z 序里的地方，和是哪个窗口。两个进程同时摆，Z 值撞上了的看句柄，哪个进程排出来都一样
type Place = (Rank, std::cmp::Reverse<u32>);

/// 没了的活动窗口：下一个激活谁要看它的这几样（[`Windows::next_active`]），它可能已经不在表里了
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Left {
    pub hwnd: u32,
    pub owner: u32,
    pub desktop: u64,
    pub rank: Rank,
}

/// 没有主人、也没有上一个活动窗口可给时，下一个激活谁（[`Windows::next_active`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    /// 最近激活过的，都没激活过的给最上面的
    Recent,
    /// Z 序最上面的，激活没激活过都行
    Top,
    /// Z 序紧挨在它下面的
    Under,
}

/// 一扇看得见的顶层窗口
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub hwnd: u32,
    pub thread: u64,
    /// 是对话框（MessageBox 也是）
    pub dialog: bool,
}

/// 表里的格子，和哪些格子上有窗口：格子一段 [`BLOCK`] 个地要来，平常大半空着，从头到尾看一遍（排 Z 序、找弹窗，
/// 换一次前台要看好几遍）只看有窗口的
#[derive(Default)]
struct Slots {
    all: Vec<Slot>,
    /// 第几格上有窗口，一位一格
    live: Vec<u64>,
    /// 没有父窗口的（顶层窗口、消息窗口）在表里的第几个，次序不定；和 [`Slot::kids`] 一起改
    tops: Vec<u32>,
}

impl Slots {
    /// 第 `at` 格放进窗口了、空出来了
    fn mark(&mut self, at: usize, live: bool) {
        if self.live.len() <= at / 64 {
            self.live.resize(self.all.len().div_ceil(64), 0);
        }
        let bit = 1 << (at % 64);
        if live {
            self.live[at / 64] |= bit;
        } else {
            self.live[at / 64] &= !bit;
        }
    }

    /// 有窗口的格子，从头起
    #[inline]
    fn live(&self) -> impl Iterator<Item = (&Slot, &Window)> {
        self.live
            .iter()
            .enumerate()
            .flat_map(move |(i, &word)| {
                let mut left = word;
                std::iter::from_fn(move || {
                    let at = left.trailing_zeros() as usize;
                    left &= left.wrapping_sub(1);
                    (at < 64).then_some(i * 64 + at)
                })
            })
            .filter_map(|at| {
                let slot = self.all.get(at)?;
                Some((slot, slot.window.as_ref()?))
            })
    }

    /// `parent` 的下一层（0 是没有父窗口的），次序不定。照单子走，别的窗口开着多少都不碰：顶层窗口之间走一步，不该跟着子窗口的
    /// 多少变慢
    #[inline]
    fn level(&self, parent: u32) -> impl Iterator<Item = (&Slot, &Window)> {
        let (list, gone) = match Windows::find(self, parent.into()) {
            _ if parent == 0 => (&self.tops[..], false),
            Some(up) => (&self.all[up].kids[..], false),
            // 父窗口没了、自己还在的（正一个个销毁）
            None => (&[][..], true),
        };
        let left = gone.then(|| self.live().filter(move |(_, w)| w.parent == parent));
        let listed = list.iter().filter_map(|&at| {
            let slot = &self.all[at as usize];
            Some((slot, slot.window.as_ref()?))
        });
        listed.chain(left.into_iter().flatten())
    }

    /// 头一个空着的格子
    fn free(&self) -> Option<usize> {
        let full = self.live.iter().take_while(|&&word| word == u64::MAX).count();
        let at = full * 64 + self.live.get(full).map_or(0, |word| word.trailing_ones() as usize);
        (at < self.all.len()).then_some(at)
    }
}

impl std::ops::Deref for Slots {
    type Target = [Slot];
    fn deref(&self) -> &[Slot] {
        &self.all
    }
}

impl std::ops::DerefMut for Slots {
    fn deref_mut(&mut self) -> &mut [Slot] {
        &mut self.all
    }
}

/// 窗口表
#[derive(Default)]
pub struct Windows {
    objects: crate::gui::UserObjects,
    slots: Mutex<Slots>,
    /// 激活过几回
    activations: AtomicU64,
    /// 收起过看得见的顶层窗口的线程，各收过几回（[`Windows::on_screen`]）；最近一回是什么时候
    put_away: Mutex<(BTreeMap<u64, u64>, Option<std::time::Instant>)>,
    /// 有过顶层窗口，看得见看不见都算（[`Windows::had_any`]）
    had: AtomicBool,
    /// 开出头一个顶层窗口时叫一声，见 [`Windows::on_first`]
    first: OnceLock<Box<dyn Fn() + Send + Sync>>,
    /// 向谁要段；没有的（测试）就是整个桌面只有这一张表，一段接一段
    claim: OnceLock<Claim>,
    /// 几个进程合用的桌面（[`crate::desk`]）：Z 值从那里发，窗口的样子写在牌上给别的进程看
    desk: OnceLock<Arc<Desk>>,
    /// 别的进程占着哪些段；没有的（测试）就是没有别的进程
    others: OnceLock<Box<dyn Others>>,
    /// 上回看来的别的进程的窗口（[`Windows::abroad`]）
    abroad: Mutex<Abroad>,
    /// 段换到第几回人（加一）的时候，一扇别的进程的窗口也没有；还是这一回的就只看自己的表
    alone: AtomicU64,
}

/// 别的进程的窗口，上回看来的
#[derive(Default)]
struct Abroad {
    /// 段换到第几回人（加一）时问的，0 是没问过
    asked: u64,
    /// 别的活着的进程占着的段
    blocks: Vec<Glance>,
}

/// 上回看来的一段
struct Glance {
    block: usize,
    /// 牌写到第几回时看的（[`Desk::times`]），None 是还没看过
    times: Option<u64>,
    cards: Vec<Card>,
}

/// 别的活着的进程占着哪些段
pub trait Others: Send + Sync {
    /// 段换过几回人（占下、收回都算）：没变的，上回问的 [`Others::blocks`] 还算数，只是占着的进程可能没了
    fn changes(&self) -> u64;
    /// 它们占着哪些段
    fn blocks(&self) -> Vec<usize>;
    /// 第 `block` 段是不是它们哪一个占着
    fn hold(&self, block: usize) -> bool;
    /// [`SHELL`] 的牌；没有外壳的答 None
    fn shell(&self) -> Option<Card> {
        None
    }
    /// [`TRAY`] 占着哪
    fn taskbar(&self) -> Rect {
        Rect::default()
    }
}

/// [`Windows::with`] 给的窗口，和有没有拿去改：只看不改的不用重写牌（[`Windows::show`]）
pub struct Held<'a>(&'a mut Window, Change);

/// 拿去改了什么
#[derive(PartialEq)]
enum Change {
    Nothing,
    /// 只有程序自己放的一格
    UserData,
    Any,
}

impl std::ops::Deref for Held<'_> {
    type Target = Window;
    fn deref(&self) -> &Window {
        self.0
    }
}

impl Held<'_> {
    /// 拿去改牌上没有的（窗口多出来的字节、还有哪些要画、上回摆的样子）：改了也不用重写牌
    pub fn off_card(&mut self) -> &mut Window {
        self.0
    }

    /// 换程序自己放的一格（GWLP_USERDATA），答原来的：牌上只重写这一个字
    pub fn set_user_data(&mut self, value: u64) -> u64 {
        if self.1 == Change::Nothing {
            self.1 = Change::UserData;
        }
        std::mem::replace(&mut self.0.user_data, value)
    }
}

impl std::ops::DerefMut for Held<'_> {
    fn deref_mut(&mut self) -> &mut Window {
        self.1 = Change::Any;
        self.0
    }
}

impl Glance {
    /// 又看见第 `block` 段：上回看过它的接着用（换没换过主人，牌写到第几回都接着往下数）
    fn again(block: usize, old: &mut Vec<Glance>) -> Glance {
        match old.iter().position(|seen| seen.block == block) {
            Some(at) => old.swap_remove(at),
            None => Glance { block, times: None, cards: Vec::new() },
        }
    }

    /// 这一段现在的牌。先看写到第几回再看牌：看的时候又写了的，下一回再看一遍
    fn look(&mut self, desk: &Desk) -> &[Card] {
        let times = Some(desk.times(self.block));
        if self.times != times {
            let all = self.block * BLOCK..(self.block + 1) * BLOCK;
            self.cards.clear();
            self.cards.extend(all.filter_map(|index| desk.look(index)));
            self.times = times;
        }
        &self.cards
    }
}

impl Slot {
    /// 写给别的进程看的牌
    #[inline]
    fn card(&self) -> Card {
        let Some(w) = self.window.as_ref() else { return Card::default() };
        Card {
            hwnd: self.handle(),
            dpi_context: w.dpi_context,
            scale: w.scale(),
            thread: w.thread as u32,
            style: w.style,
            ex_style: w.ex_style,
            window: w.window,
            client: w.client,
            parent: w.parent,
            owner: w.owner,
            z: self.z,
            desktop: w.desktop,
            menu: w.menu,
            user_data: w.user_data,
            instance: w.instance,
            last_popup: w.last_popup,
            message: w.message,
            ansi: w.shown_ansi,
            mixed_host: w.mixed_host,
            cloaked: w.frame.cloaked,
            unframed: w.frame.unframed,
        }
    }
}

#[inline]
pub(crate) fn index_of(handle: u64) -> Option<usize> {
    let low = (handle & 0xffff) as usize;
    (low >= 0x20 && low.is_multiple_of(2)).then(|| (low - 0x20) / 2)
}

/// 这个句柄在第几段里（不看那里有没有窗口）
pub fn block_of(handle: u64) -> Option<usize> {
    index_of(handle).map(|index| index / BLOCK)
}

impl Windows {
    pub fn counted(objects: crate::gui::UserObjects) -> Self {
        Self { objects, ..Self::default() }
    }

    /// 和别的进程合用一块桌面。开头叫一次，还没有窗口的时候
    pub fn share(&self, desk: Arc<Desk>, others: Box<dyn Others>) {
        let _ = self.desk.set(desk);
        let _ = self.others.set(others);
    }

    fn desk(&self) -> &Desk {
        self.desk.get_or_init(Arc::default)
    }

    /// 这一格的牌照现在的样子重写。拿着窗口表的锁叫：写牌的一回只有一个
    fn show(&self, slot: &Slot) {
        let desk = self.desk();
        if desk.has_cards() {
            desk.show(slot.index, slot.card());
        }
    }

    /// 句柄 `handle` 在这个进程占着的段里（不看那里有没有窗口）
    pub fn has_block(&self, handle: u64) -> bool {
        let Some(block) = block_of(handle) else { return false };
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        slots.chunks(BLOCK).any(|range| range[0].index / BLOCK == block)
    }

    /// 别的进程的窗口 `handle` 的牌；这个进程自己的、没有的、那个进程已经没了的答 None
    pub fn card(&self, handle: u64) -> Option<Card> {
        self.raw_card(handle).map(|card| card.viewed(crate::metrics::process_scale()))
    }

    /// ADR 0331：读另一进程的画面要知道它原来的像素数。
    pub fn raw_card(&self, handle: u64) -> Option<Card> {
        if handle as u32 == TRAY {
            let shell = self.others.get()?.shell()?;
            return Some(Card {
                hwnd: TRAY,
                thread: shell.thread,
                desktop: shell.desktop,
                last_popup: TRAY,
                window: self.others.get()?.taskbar(),
                ..Card::default()
            });
        }
        if handle as u32 == SHELL {
            return self.others.get()?.shell();
        }
        self.others.get().filter(|others| block_of(handle).is_some_and(|block| others.hold(block)))?;
        self.last_seen(handle)
    }

    /// 句柄 `handle` 的牌，不管它的进程还在不在
    pub fn last_seen(&self, handle: u64) -> Option<Card> {
        self.desk().look(index_of(handle)?).filter(|card| card.hwnd == handle as u32)
    }

    /// 看窗口 `handle` 从哪张窗口表上看都一样的那几样，别的进程的也看得到（[`Card`]）；不在答 None
    #[inline]
    pub fn see<R>(&self, handle: u64, f: impl FnOnce(&Card) -> R) -> Option<R> {
        {
            let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(at) = Windows::find(&slots, handle) {
                return Some(f(&slots[at].card()));
            }
        }
        self.card(handle).map(|card| f(&card))
    }

    /// 「GetWindowRect」「GetClientRect」每次只问一个矩形。一倍时所有窗口的单位相同，
    /// 连上下文也不用查。共享牌仍要看来源的单位，别的进程可以有不同设置。
    #[inline]
    pub fn rect_at<const SINGLE: bool>(&self, handle: u64, client: bool, scale: i32) -> Option<Rect> {
        {
            let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(at) = Windows::find(&slots, handle) {
                let w = slots[at].window.as_ref()?;
                let r = if client { w.client } else { w.window };
                return Some(if SINGLE { r } else { r.in_scale(w.scale(), scale) });
            }
        }
        let card = self.raw_card(handle)?.viewed(scale);
        Some(if client { card.client } else { card.window })
    }

    /// 文档「GetWindowRect」「DPI virtualization」：以调用者的单位答整窗和客户区。
    /// 本进程直接读两个矩形，别的进程只从原牌换一次，免得中间取整损失半点。
    #[inline]
    pub fn rects_at(&self, handle: u64, scale: i32) -> Option<(Rect, Rect)> {
        {
            let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(at) = Windows::find(&slots, handle) {
                let w = slots[at].window.as_ref()?;
                let from = w.scale();
                if from == scale {
                    return Some((w.window, w.client));
                }
                return Some((w.window.in_scale(from, scale), w.client.in_scale(from, scale)));
            }
        }
        let card = self.raw_card(handle)?.viewed(scale);
        Some((card.window, card.client))
    }

    /// 同 [`Windows::see`]，整张给
    pub fn peek(&self, handle: u64) -> Option<Card> {
        self.see(handle, |card| *card)
    }

    /// 「DPI virtualization」：取原始单位，等知道使用者在哪块屏幕上再换。
    pub fn original(&self, handle: u64) -> Option<Card> {
        {
            let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(index) = Self::find(&slots, handle) {
                return Some(slots[index].card());
            }
        }
        self.raw_card(handle)
    }

    /// 往上找到顶层窗口，同 [`Windows::top_level`]，别的进程的也找得到
    pub fn root(&self, handle: u64) -> Option<u32> {
        let mut card = self.peek(handle)?;
        for _ in 0..DEEPEST {
            match card.parent {
                0 => return Some(card.hwnd),
                parent => card = self.peek(parent.into())?,
            }
        }
        None
    }

    /// 照 `keep` 挑出来的窗口在 Z 序里的地方，一个个给 `f`，别的进程的也在里面，次序不定。只要一个父窗口的子窗口的，`under` 给它
    /// （不是的给 0）：没人跨进程挂过的本地父窗口只走自己的子表（ADR 0352）。
    /// 这个进程自己的不整张抄牌，`f`、`keep` 里不要再碰窗口表
    #[inline]
    fn places(&self, under: u32, keep: impl Fn(&Card) -> bool, mut f: impl FnMut(Place)) {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(up) = Windows::find(&slots, under.into()) {
            if !self.desk().guests(under) {
                return Windows::kids(&slots, up)
                    .for_each(|(slot, _)| f((slot.rank(), std::cmp::Reverse(slot.handle()))));
            }
        }
        slots.level(under).for_each(|(slot, _)| {
            let card = slot.card();
            if keep(&card) {
                f((card.rank(), std::cmp::Reverse(card.hwnd)));
            }
        });
        drop(slots);
        self.abroad(|card| {
            if keep(card) {
                f((card.rank(), std::cmp::Reverse(card.hwnd)));
            }
        });
    }

    /// 别的进程的窗口一扇扇给 `f`，次序不定。常问（EnumWindows、GetWindow、换前台），所以不每回都看牌：段没换过人、那一段的牌
    /// 没写过的，用上回看来的；没有别的进程的，看两个数就回来。`f` 里不要再碰窗口表
    fn abroad(&self, mut f: impl FnMut(&Card)) {
        let Some(others) = self.others.get() else { return };
        // 先记换到第几回再问：问的时候又换了的，下一回再问一遍
        let changes = others.changes() + 1;
        if self.alone.load(Ordering::Relaxed) == changes {
            return;
        }
        let mut seen = self.abroad.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if seen.asked != changes {
            let mut old = std::mem::take(&mut seen.blocks);
            seen.blocks = others.blocks().into_iter().map(|block| Glance::again(block, &mut old)).collect();
            seen.asked = changes;
        }
        // 进程没了的不算：它的段再有人占，段就换了一回人，那时再问
        seen.blocks.retain(|seen| others.hold(seen.block));
        if seen.blocks.is_empty() {
            self.alone.store(changes, Ordering::Relaxed);
        }
        // 文档「WindowFromPoint」：比较命中以前，别的进程的整窗和客户区也换到这边。
        for block in &mut seen.blocks {
            for card in block.look(self.desk()) {
                f(card);
            }
        }
    }

    /// `under` 的下一层（0 是顶层窗口、消息窗口）里照 `keep` 挑出来的，别的进程的也在里面，按 Z 序从上往下，连它们在 Z 序里的地方
    fn ranked_everywhere(&self, under: u32, keep: impl Fn(&Card) -> bool) -> Vec<(Rank, u32)> {
        let mut found = Vec::new();
        self.places(under, keep, |place| found.push(place));
        found.sort_unstable_by_key(|&place| std::cmp::Reverse(place));
        found.into_iter().map(|(rank, hwnd)| (rank, hwnd.0)).collect()
    }

    /// 台子截图用。和 GetWindow 一样按同层的 Z 序排，子窗口也要，保留牌上原来的像素单位。
    /// 跨进程画一扇窗口时，画的人不一定是持有牌的人。
    pub fn stage_cards(&self, desktop: u64) -> Vec<Card> {
        let mut all: Vec<_> = {
            let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            slots.live().map(|(slot, _)| slot.card()).collect()
        };
        self.abroad(|w| all.push(*w));
        all.retain(|w| w.desktop == desktop && !w.message && w.style & WS_VISIBLE != 0);
        all.sort_unstable_by_key(|w| (w.rank(), std::cmp::Reverse(w.hwnd)));
        all
    }

    /// 顶层窗口、消息窗口里照 `keep` 挑出来的，几个进程的一起，按 Z 序从上往下
    pub fn everywhere(&self, keep: impl Fn(&Card) -> bool) -> Vec<u32> {
        self.ranked_everywhere(0, keep).into_iter().map(|(_, hwnd)| hwnd).collect()
    }

    /// `desktop` 这个桌面上的顶层窗口，几个进程的一起，按 Z 序从上往下（消息窗口不算）
    pub fn everywhere_on(&self, desktop: u64) -> Vec<u32> {
        self.everywhere(|w| w.parent == 0 && !w.message && w.desktop == desktop)
    }

    /// 别的进程的窗口里照 `keep` 挑出来的，次序不定
    fn cards(&self, keep: impl Fn(&Card) -> bool) -> Vec<Card> {
        let mut found = Vec::new();
        self.abroad(|card| {
            if keep(card) {
                found.push(*card);
            }
        });
        found
    }

    pub fn new() -> Windows {
        Windows::default()
    }

    /// 以后句柄的段向 `claim` 要。只能设一次，要在放进第一个窗口以前
    pub fn claim_from(&self, claim: Claim) {
        let _ = self.claim.set(claim);
    }

    /// 头一回有顶层窗口的时候叫 `tell` 一声（[`Windows::had_any`]），窗口还没放进来。只能设一次
    pub fn on_first(&self, tell: Box<dyn Fn() + Send + Sync>) {
        let _ = self.first.set(tell);
    }

    /// 要一段新的，接在 `slots` 后面
    fn grow(&self, slots: &mut Slots) -> Option<()> {
        if slots.len() >= BLOCKS_EACH * BLOCK {
            return None;
        }
        let block = match self.claim.get() {
            Some(claim) => claim()?,
            None => slots.len() / BLOCK,
        };
        if block >= BLOCKS {
            return None;
        }
        // 占着它的上一个进程可能没来得及收
        let desk = self.desk();
        desk.clear_block(block);
        let first = block * BLOCK;
        slots.all.extend((first..first + BLOCK).map(|index| Slot {
            index,
            uses: desk.used(index),
            window: None,
            z: 0,
            kids: Vec::new(),
        }));
        Some(())
    }

    /// 放进一个窗口，答它的句柄。满了答 None。新的顶层窗口在 Z 序的最上面（文档「Window Features」的 Z-Order）；
    /// **子窗口在兄弟里是后建的在下面**（真 Windows 的 `Window/enum_child`、`find_ex`：GetWindow(GW_CHILD) 是先建的那个，
    /// 对话框的 Tab 次序就是建的次序，ADR 0286）
    pub fn add(&self, window: Window) -> Option<u32> {
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let at = match slots.free() {
            Some(at) => at,
            None => {
                self.grow(&mut slots)?;
                slots.free()?
            }
        };
        let z = if window.parent == 0 { self.desk().rise() } else { self.child_z(&slots, window.parent, false)? };
        slots.mark(at, true);
        let parent = window.parent;
        if window.is_top() && !self.had.swap(true, Ordering::Relaxed) {
            self.first.get().inspect(|tell| tell());
        }
        let slot = &mut slots[at];
        slot.uses = slot.uses % USES + 1;
        slot.window = Some(window);
        self.objects.add();
        slot.z = z;
        // 上一个窗口比它的子窗口先没的，还留着
        slot.kids.clear();
        let hwnd = slot.handle();
        let desk = self.desk();
        if desk.has_cards() {
            desk.replace_slot(slot.index, slot.card());
        }
        Windows::link(&mut slots, parent, at);
        Some(hwnd)
    }

    /// Window/enum_child、文档「SetParent」：只在跨进程的这一层合并次序。
    fn child_z(&self, slots: &Slots, parent: u32, first: bool) -> Option<u64> {
        let step = zorder::CHILD_STEP;
        if let Some(up) = Self::find(slots, parent.into()) {
            if !self.desk().guests(parent) {
                let zs = Self::kids(slots, up).map(|(slot, _)| slot.z);
                return Some(if first {
                    zs.max().map_or(CHILD_Z - step, |z| z.saturating_add(step))
                } else {
                    zs.min().unwrap_or(CHILD_Z).saturating_sub(step)
                });
            }
        } else {
            self.raw_card(parent.into())?;
            self.desk().guest(parent, true)?;
        }
        let mut edge = None;
        let mut take = |z: u64| edge = Some(edge.map_or(z, |old: u64| if first { old.max(z) } else { old.min(z) }));
        slots.level(parent).for_each(|(slot, _)| take(slot.z));
        self.abroad(|w| {
            if w.parent == parent {
                take(w.z)
            }
        });
        Some(match edge {
            None => CHILD_Z - step,
            Some(z) if first => z.saturating_add(step),
            Some(z) => z.saturating_sub(step),
        })
    }

    /// 窗口里头摆没摆别的进程的子窗口（摆着它的窗口是谁的都行）
    pub fn has_guests(&self, handle: u64) -> bool {
        self.desk().guests(handle as u32)
    }

    /// 「GetWindow」的同层次序。内部清理消息、销毁对象仍然只走 children。
    pub fn family(&self, parent: u32) -> Vec<u32> {
        // Window/destroy_tree。只在本进程的，核对父窗口时就取齐孩子。放开锁后才问别的进程。
        if !self.desk().guests(parent) {
            let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(up) = Self::find(&slots, parent.into()) {
                return Self::by_z(Self::kids(&slots, up));
            }
        }
        self.ranked_everywhere(parent, |w| w.parent == parent).into_iter().map(|(_, h)| h).collect()
    }

    /// farchild 的 kill-child：进程突然退出没走 unlink。只补扣还留着原牌的孩子，正常撤牌时已经扣过。
    /// 父窗口的代数由 Desk::guest 再核一回。调用方每个孩子至多报一次。
    pub fn lost_guest(&self, parent: u32, child: u32) {
        if self.last_seen(child.into()).is_some_and(|c| c.parent == parent) && self.raw_card(child.into()).is_none() {
            let _ = self.desk().guest(parent, false);
        }
    }

    /// 表里第 `at` 个成了 `parent` 的子窗口
    fn link(slots: &mut Slots, parent: u32, at: usize) {
        if parent == 0 {
            slots.tops.push(at as u32);
        } else if let Some(up) = Windows::find(slots, parent.into()) {
            slots[up].kids.push(at as u32);
        }
    }

    /// 表里第 `at` 个不再是 `parent` 的子窗口了
    fn unlink(&self, slots: &mut Slots, parent: u32, at: usize) {
        if parent == 0 {
            slots.tops.retain(|&top| top as usize != at);
        } else if let Some(up) = Windows::find(slots, parent.into()) {
            slots[up].kids.retain(|&kid| kid as usize != at);
        } else {
            let _ = self.desk().guest(parent, false);
        }
    }

    /// 表里第 `up` 个的子窗口，次序不定
    fn kids(slots: &[Slot], up: usize) -> impl Iterator<Item = (&Slot, &Window)> {
        slots[up].kids.iter().filter_map(|&at| {
            let slot = &slots[at as usize];
            Some((slot, slot.window.as_ref()?))
        })
    }

    /// `parent` 看得见的子窗口，Z 值从 `floor` 起
    fn seen_kids(slots: &[Slot], parent: u32, floor: u64) -> impl Iterator<Item = (&Slot, &Window)> {
        let kids = Windows::find(slots, parent.into()).map(|up| Windows::kids(slots, up));
        kids.into_iter().flatten().filter(move |(slot, w)| slot.z >= floor && w.style & WS_VISIBLE != 0)
    }

    /// `thread` 这条线程的顶层窗口，按 Z 序从上往下（WM_ACTIVATEAPP 发给它们，ADR 0273）；消息窗口不算
    pub fn top_levels(&self, thread: u64) -> Vec<u32> {
        self.listed_tops(|w| !w.message && w.thread == thread)
    }

    /// 桌面上的顶层窗口（消息窗口不算），按 Z 序从上往下；给了线程只要它的（EnumWindows、EnumThreadWindows，ADR 0286）
    pub fn desktop_children(&self, thread: Option<u64>) -> Vec<u32> {
        self.listed_tops(|w| !w.message && thread.is_none_or(|t| w.thread == t))
    }

    /// 这条线程建的所有窗口（顶层的、消息窗口、别的线程窗口里的子窗口都算）
    pub fn of_thread(&self, thread: u64) -> Vec<u32> {
        self.listed(|w| w.thread == thread)
    }

    /// 同上，只要 `desktop` 这个桌面上的（`find_from_there`、`windows_there`）
    pub fn on_desktop(&self, desktop: u64) -> Vec<u32> {
        self.listed_tops(|w| !w.message && w.desktop == desktop)
    }

    /// `desktop` 上的消息窗口，按 Z 序从上往下（FindWindowEx(HWND_MESSAGE, ...)）
    pub fn message_windows(&self, desktop: u64) -> Vec<u32> {
        self.listed_tops(|w| w.message && w.desktop == desktop)
    }

    /// 线程 `thread` 有没有窗口
    pub fn any_of(&self, thread: u64) -> bool {
        !self.listed(|w| w.thread == thread).is_empty()
    }

    /// `parent` 下面所有的子孙，先序：一个子窗口、它的子孙、下一个子窗口（真 Windows 的 `Window/enum_child`）；给了线程只要它的
    /// 别的进程的窗口也答
    pub fn descendants(&self, parent: u32, thread: Option<u64>) -> Vec<u32> {
        // EnumChildWindows：按层合并，再先序走。跨进程同时换父时不追着环走。
        let mut out = Vec::new();
        let mut todo = self.family(parent);
        todo.reverse();
        let mut visited = std::collections::BTreeSet::new();
        while let Some(child) = todo.pop() {
            if child == parent || !visited.insert(child) || visited.len() > MOST {
                continue;
            }
            if thread.is_none_or(|t| self.see(child.into(), |w| u64::from(w.thread)) == Some(t)) {
                out.push(child);
            }
            todo.extend(self.family(child).into_iter().rev());
        }
        out
    }

    /// `top` 和它下面所有的子孙照画的先后：每扇来两回，头一回（true）画它自己，里头的都画完了第二回（false）画盖在里头的
    /// 上面的那一层（dcomp 的 CreateTargetForHwnd 的 topmost）；兄弟从下往上。别的进程的也答
    pub fn painted_order(&self, top: u32) -> Vec<(u32, bool)> {
        let mut out = Vec::new();
        let mut todo = vec![(top, true)];
        let mut visited = std::collections::BTreeSet::new();
        while let Some((hwnd, first)) = todo.pop() {
            if first {
                if !visited.insert(hwnd) || visited.len() > MOST {
                    continue;
                }
                todo.push((hwnd, false));
                todo.extend(self.family(hwnd).into_iter().map(|kid| (kid, true)));
            }
            out.push((hwnd, first));
        }
        out
    }

    /// 和它同一层的（顶层窗口、消息窗口、同一个父窗口的子窗口），按 Z 序从上往下，连它自己，别的进程的也在里面
    pub fn siblings(&self, handle: u64) -> Vec<u32> {
        match self.see(handle, |w| (w.parent, Windows::beside(w))) {
            None => Vec::new(),
            Some((parent, _)) if parent != 0 => self.family(parent),
            Some((parent, beside)) => {
                self.ranked_everywhere(parent, beside).into_iter().map(|(_, hwnd)| hwnd).collect()
            }
        }
    }

    /// 是不是和 `me` 同一层的
    #[inline]
    fn beside(me: &Card) -> impl Fn(&Card) -> bool {
        let (parent, message, desktop) = (me.parent, me.message, me.desktop);
        move |w| w.parent == parent && (parent != 0 || w.message == message && w.desktop == desktop)
    }

    /// GetWindow（文档「GetWindow」，真 Windows 的 `Window/get_window`）：没有的答 0；关系不认识的答 None。别的进程的窗口也答
    pub fn relative(&self, handle: u64, relation: u32) -> Option<u32> {
        // 外壳的窗口在顶层窗口的最下面（tools/nt-answers/progman.c 的 `walked to`）
        let shell = || self.card(SHELL.into());
        let above = |desktop| self.everywhere_on(desktop);
        if handle as u32 == SHELL {
            let desktop = shell()?.desktop;
            return Some(match relation {
                GW_HWNDFIRST => above(desktop).first().copied().unwrap_or(SHELL),
                GW_HWNDPREV => above(desktop).last().copied().unwrap_or(0),
                GW_HWNDLAST | GW_ENABLEDPOPUP => SHELL,
                GW_HWNDNEXT | GW_OWNER | GW_CHILD => 0,
                _ => return None,
            });
        }
        let found = self.relative_in_table(handle, relation)?;
        if relation == GW_HWNDLAST || relation == GW_HWNDNEXT && found == 0 {
            let on = self.see(handle, |w| (w.parent == 0 && !w.message).then_some(w.desktop)).flatten();
            if on.is_some() && shell().map(|shell| shell.desktop) == on {
                return Some(SHELL);
            }
        }
        Some(found)
    }

    fn relative_in_table(&self, handle: u64, relation: u32) -> Option<u32> {
        type Better = fn(&Place, &Place) -> bool;
        let (me, parent, owner, at, beside) = self.see(handle, |w| {
            let owner = if w.parent == 0 { w.owner } else { 0 };
            (w.hwnd, w.parent, owner, (w.rank(), std::cmp::Reverse(w.hwnd)), Windows::beside(w))
        })?;
        // 从头到尾看一趟，留下最合适的那个：程序会顺着 GW_HWNDNEXT 一个个走完，每走一步都排一遍太贵
        let highest: Better = |new, old| new > old;
        let lowest: Better = |new, old| new < old;
        Some(
            match relation {
                GW_HWNDFIRST => self.pick(parent, beside, |_| true, highest),
                GW_HWNDLAST => self.pick(parent, beside, |_| true, lowest),
                GW_HWNDNEXT => self.pick(parent, beside, |place| *place < at, highest),
                GW_HWNDPREV => self.pick(parent, beside, |place| *place > at, lowest),
                GW_OWNER => Some(owner),
                GW_CHILD => self.pick(me, |w| w.parent == me, |_| true, highest),
                GW_ENABLEDPOPUP => {
                    let ready = |w: &Card| w.style & (WS_VISIBLE | WS_DISABLED) == WS_VISIBLE;
                    self.pick(0, |w| w.parent == 0 && w.owner == me && ready(w), |_| true, highest).or(Some(me))
                }
                _ => return None,
            }
            .unwrap_or(0),
        )
    }

    /// 照 `keep` 挑出来的窗口（几个进程的一起，`under` 见 [`Windows::places`]）里，在 Z 序里的地方 `fits`、又比别的都 `better` 的那一个
    #[inline]
    fn pick(
        &self,
        under: u32,
        keep: impl Fn(&Card) -> bool,
        fits: impl Fn(&Place) -> bool,
        better: impl Fn(&Place, &Place) -> bool,
    ) -> Option<u32> {
        let mut best: Option<Place> = None;
        self.places(under, keep, |place| {
            if fits(&place) && best.as_ref().is_none_or(|best| better(&place, best)) {
                best = Some(place);
            }
        });
        best.map(|(_, hwnd)| hwnd.0)
    }

    /// 有没有看得见的顶层窗口（消息窗口不算；缩到程序坞里的算）
    pub fn any_seen(&self) -> bool {
        !self.seen().is_empty()
    }

    fn put_away(&self) -> std::sync::MutexGuard<'_, (BTreeMap<u64, u64>, Option<std::time::Instant>)> {
        self.put_away.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 线程 `thread` 有一扇看得见的顶层窗口没了、藏起来了（拿着窗口表的锁）
    fn went_out(&self, thread: u64) {
        let mut put_away = self.put_away();
        *put_away.0.entry(thread).or_default() += 1;
        put_away.1 = Some(std::time::Instant::now());
    }

    /// 线程 `gone` 没了。它收起过看得见的窗口的、跟它说过「结束」的（`told`），换看 `heir`：接着收尾的多半是等着它的那条（主线程）
    pub fn thread_gone(&self, gone: u64, heir: Option<u64>, told: bool) {
        let threads = &mut self.put_away().0;
        let watched = threads.remove(&gone).is_some() || told;
        if let Some(heir) = heir.filter(|_| watched) {
            threads.entry(heir).or_default();
        }
    }

    /// 看得见的顶层窗口，和收起过这种窗口的线程、各收过几回，是同一刻的：分两回读，窗口刚好在中间收起来的两边都看不到
    pub fn on_screen(&self) -> (Vec<Seen>, BTreeMap<u64, u64>) {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (Windows::seen_in(&slots), self.put_away().0.clone())
    }

    /// 开过顶层窗口没有，看得见看不见、还在不在都算，消息窗口不算
    pub fn had_any(&self) -> bool {
        self.had.load(Ordering::Relaxed)
    }

    /// 最近一回收起看得见的顶层窗口是什么时候
    pub fn last_put_away(&self) -> Option<std::time::Instant> {
        self.put_away().1
    }

    /// 看得见的顶层窗口
    pub fn seen(&self) -> Vec<Seen> {
        Windows::seen_in(&self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    fn seen_in(slots: &Slots) -> Vec<Seen> {
        let seen = slots.level(0).filter(|(_, w)| w.seen());
        seen.map(|(slot, w)| Seen { hwnd: slot.handle(), thread: w.thread, dialog: w.dialog != 0 }).collect()
    }

    /// 文档「Managing Taskbar Buttons」「GetLastActivePopup」（Window/bits_popup）：这个进程看得见、有任务栏按钮的窗口。
    /// 禁用的换成最近激活的弹窗。再按本进程的 Z 序捡一遍，弹窗自己也有按钮的只算一次，别的进程的不在表里。
    pub fn quit_windows(&self) -> Vec<u32> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let wanted = slots.level(0).filter(|(_, w)| w.seen() && crate::zoom::on_taskbar(w.style, w.ex_style, w.owner));
        let targets: std::collections::HashSet<_> =
            wanted.map(|(slot, w)| if w.style & WS_DISABLED != 0 { w.last_popup } else { slot.handle() }).collect();
        Windows::ranked(
            slots
                .level(0)
                .filter(|(slot, w)| targets.contains(&slot.handle()) && w.seen() && w.style & WS_DISABLED == 0),
        )
    }

    /// ADR 0324：任务栏上还有窗口，或者代主人关的弹窗还在。两样要一起看，弹窗关了主人可能又能用了。
    pub fn has_quit_window(&self, targets: &[u32]) -> bool {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut tops = slots.level(0);
        tops.any(|(slot, w)| {
            w.seen() && (targets.contains(&slot.handle()) || crate::zoom::on_taskbar(w.style, w.ex_style, w.owner))
        })
    }

    /// 有顶层窗口的线程，照它们最上面那个顶层窗口的 Z 序从上往下（结束会话一条条问，ADR 0279）。只有消息窗口的不算，和
    /// [`Windows::top_levels`] 一样：叫过 CoInitialize 的线程都有一扇，问它也没有窗口可问，它不取消息就白等到没响应
    pub fn top_level_threads(&self) -> Vec<u64> {
        let mut threads: Vec<u64> = Vec::new();
        for hwnd in self.listed_tops(Window::is_top) {
            if let Some(thread) = self.with(u64::from(hwnd), |w| w.thread) {
                if !threads.contains(&thread) {
                    threads.push(thread);
                }
            }
        }
        threads
    }

    /// 照 `keep` 挑出来的窗口，按 Z 序从上往下（子窗口也有 Z 值：建的时候给的，后建的在上面）
    fn listed(&self, keep: impl Fn(&Window) -> bool) -> Vec<u32> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Windows::ranked(slots.live().filter(|(_, w)| keep(w)))
    }

    /// 同 [`Windows::listed`]，只在没有父窗口的里头挑，子窗口开着多少都不碰
    fn listed_tops(&self, keep: impl Fn(&Window) -> bool) -> Vec<u32> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Windows::ranked(slots.level(0).filter(|(_, w)| keep(w)))
    }

    /// 这些窗口的句柄，按 Z 序从上往下
    fn ranked<'a>(windows: impl Iterator<Item = (&'a Slot, &'a Window)>) -> Vec<u32> {
        let mut found: Vec<(Rank, u32)> = Vec::new();
        windows.for_each(|(slot, _)| found.push((slot.rank(), slot.handle())));
        found.sort_by_key(|&(rank, _)| std::cmp::Reverse(rank));
        found.into_iter().map(|(_, hwnd)| hwnd).collect()
    }

    /// `parent` 的子窗口（只是下一层），按 Z 序从上往下（DestroyWindow 一个个销毁，ADR 0275）
    pub fn children(&self, parent: u32) -> Vec<u32> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if parent == 0 {
            return Vec::new();
        }
        Self::by_z(slots.level(parent))
    }

    fn by_z<'a>(kids: impl Iterator<Item = (&'a Slot, &'a Window)>) -> Vec<u32> {
        let mut found: Vec<(u64, u32)> = Vec::new();
        kids.for_each(|(slot, _)| found.push((slot.z, slot.handle())));
        found.sort_by_key(|&(z, _)| std::cmp::Reverse(z));
        found.into_iter().map(|(_, hwnd)| hwnd).collect()
    }

    /// `parent` 的子窗口里看得见、和 `near`（屏幕坐标）有重叠的，按 Z 序从上往下；给了 `over` 的只要排在它上面的。
    /// 一趟扫完，不一个个去问
    pub fn children_near(&self, parent: u32, near: &Rect, over: Option<u32>) -> Vec<Near> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let floor = match over {
            Some(over) => match Windows::find(&slots, u64::from(over)) {
                Some(index) => slots[index].z + 1,
                None => return Vec::new(),
            },
            None => 0,
        };
        Windows::from_top(&slots, parent, floor, |w| !crate::paint::is_empty(&crate::paint::intersect(&w.window, near)))
    }

    /// `parent` 的子窗口里看得见的，按 Z 序从上往下：照一份那时的次序和位置
    pub fn children_seen(&self, parent: u32) -> Vec<Near> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Windows::from_top(&slots, parent, 0, |_| true)
    }

    /// `parent` 的子窗口里看得见、Z 序不在 `floor` 底下、合 `keep` 的，从上往下
    fn from_top(slots: &[Slot], parent: u32, floor: u64, keep: impl Fn(&Window) -> bool) -> Vec<Near> {
        let mut found: Vec<(u64, Near)> = Windows::seen_kids(slots, parent, floor)
            .filter(|(_, w)| keep(w))
            .map(|(slot, w)| (slot.z, slot.near(w)))
            .collect();
        found.sort_by_key(|&(z, _)| std::cmp::Reverse(z));
        found.into_iter().map(|(_, near)| near).collect()
    }

    /// 窗口 `hwnd` 上要画 `near`（屏幕坐标）那一块：答裁到每一层父窗口的客户区里以后剩下的外框、这几层的形状，和盖在那里的窗口——
    /// `clip_children` 的是它的子窗口，再是每一层带 WS_CLIPSIBLINGS 的，Z 序在它上面的兄弟；看不见的、碰不着的不算，次序不定。
    /// 带 WS_EX_TRANSPARENT 的也不算（文档「Extended Window Styles」：底下的兄弟先画好它才画；真 Windows 的 `Window/seethru_*`，
    /// 建的时候给的、后来改的都算，是子窗口也一样）。窗口不在答 None。
    ///
    /// `drawn` 问的是合成、交换链的内容露出哪几块：没有底图的窗口上也看得见；不是的问 GDI 画得到哪里，
    /// 它自己、哪一层父窗口没有底图（[`Window::unpainted`]）就一点也画不上。没有底图的不挡着别人，两种都一样
    ///
    /// 每画一笔都要问：套了几层都只拿一次锁，只看这几层自己的子窗口，表里别的窗口再多也不碰
    pub fn covering(&self, hwnd: u32, near: &Rect, clip_children: bool, drawn: bool) -> Option<Covering> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(mut at) = Windows::find(&slots, u64::from(hwnd)) else {
            drop(slots);
            return self.shared_covering(hwnd, near, clip_children, drawn);
        };
        if clip_children && self.desk().guests(hwnd) {
            drop(slots);
            return self.shared_covering(hwnd, near, clip_children, drawn);
        }
        // 「DPI_HOSTING_BEHAVIOR」：剪裁指的是当前 DC 的像素。
        let scale = slots[at].window.as_ref()?.scale();
        let mut left = *near;
        let mut inside = Vec::new();
        let mut over = Vec::new();
        let mut shaped = Vec::new();
        let touches = |r: &Rect, left: &Rect| !crate::paint::is_empty(&crate::paint::intersect(r, left));
        if clip_children {
            // 子窗口只有在客户区里头的那一截看得见，伸到边框、滚动条底下的不挡着它们（`Edge/*`，tools/nt-answers/repaint.c）
            let client = slots[at].window.as_ref()?.client;
            let left = crate::paint::intersect(&left, &client);
            for (slot, w) in Windows::seen_kids(&slots, hwnd, 0) {
                if w.ex_style & WS_EX_TRANSPARENT != 0
                    || w.unpainted()
                    || !touches(&w.window.in_scale(w.scale(), scale), &left)
                {
                    continue;
                }
                match w.shape {
                    None => over.push(crate::paint::intersect(&w.window.in_scale(w.scale(), scale), &client)),
                    Some(_) => shaped.push(slot.near_at(w, scale).within(&client)),
                }
            }
        }
        let mut look = |parent: u32, floor: u64, left: &Rect| {
            for (slot, w) in Windows::seen_kids(&slots, parent, floor) {
                if w.ex_style & WS_EX_TRANSPARENT != 0
                    || w.unpainted()
                    || !touches(&w.window.in_scale(w.scale(), scale), left)
                {
                    continue;
                }
                match w.shape {
                    None => over.push(w.window.in_scale(w.scale(), scale)),
                    Some(_) => shaped.push(slot.near_at(w, scale)),
                }
            }
        };
        for _ in 0..DEEPEST {
            let slot = &slots[at];
            let Some(w) = slot.window.as_ref() else { break };
            inside.extend(w.shape.as_ref().map(|_| w.extent().in_scale(w.scale(), scale)));
            if !drawn && w.unpainted() {
                left = Rect::default();
            }
            if w.style & WS_CHILD == 0 || w.parent == 0 {
                break;
            }
            if self.desk().guests(w.parent) {
                drop(slots);
                return self.shared_covering(hwnd, near, clip_children, drawn);
            }
            let Some(up) = Windows::find(&slots, w.parent.into()) else { break };
            let Some(parent) = slots[up].window.as_ref() else { break };
            left = crate::paint::intersect(&left, &parent.client.in_scale(parent.scale(), scale));
            if w.style & WS_CLIPSIBLINGS != 0 {
                look(w.parent, slot.z + 1, &left);
            }
            at = up;
        }
        over.retain(|window| touches(window, &left));
        shaped.retain(|n| touches(&n.window, &left));
        Some(Covering { left, inside, over, shaped })
    }

    /// childview.c、文档「Window Styles」：跨进程时沿完整父链算裁剪。外来的牌用原来的单位，
    /// 本地的形状仍用窗口表。台子另向窗口主人要形状（stage/shot.rs）。
    fn shared_covering(&self, hwnd: u32, near: &Rect, clip_children: bool, drawn: bool) -> Option<Covering> {
        let read = |h: u32| self.original(h.into());
        let mut w = read(hwnd)?;
        let scale = w.scale.clamp(1, 2);
        let mut left = *near;
        let mut inside = Vec::new();
        let mut over = Vec::new();
        let mut obscure = |parent: u32, stop: u32, clip: Rect| {
            for h in self.family(parent) {
                if h == stop {
                    break;
                }
                let Some(c) = read(h) else { continue };
                let clear = self.with(h.into(), |v| v.unpainted()).unwrap_or(bare(c.parent != 0, c.ex_style));
                if c.style & WS_VISIBLE == 0 || c.ex_style & WS_EX_TRANSPARENT != 0 || clear {
                    continue;
                }
                let rect = crate::paint::intersect(&clip, &c.viewed(scale).window);
                if crate::paint::is_empty(&rect) {
                    continue;
                }
                let shaped =
                    self.with(h.into(), |v| v.shape.as_ref().map(|_| v.extent().in_scale(v.scale(), scale))).flatten();
                if let Some(shape) = shaped {
                    over.extend(shape.rects().iter().map(|r| crate::paint::intersect(r, &rect)));
                } else {
                    over.push(rect);
                }
            }
        };
        if clip_children {
            obscure(hwnd, 0, w.client);
        }
        for _ in 0..DEEPEST {
            if let Some(Some(region)) =
                self.with(w.hwnd.into(), |v| v.shape.as_ref().map(|_| v.extent().in_scale(v.scale(), scale)))
            {
                inside.push(region);
            }
            if !drawn && self.with(w.hwnd.into(), |v| v.unpainted()).unwrap_or(bare(w.parent != 0, w.ex_style)) {
                left = Rect::default();
            }
            if w.parent == 0 {
                return Some(Covering { left, inside, over, shaped: Vec::new() });
            }
            let p = read(w.parent)?;
            left = crate::paint::intersect(&left, &p.viewed(scale).client);
            if w.style & WS_CLIPSIBLINGS != 0 {
                obscure(w.parent, w.hwnd, left);
            }
            w = p;
        }
        None
    }

    /// 主人是 `owner` 的顶层窗口，按 Z 序从上往下（DestroyWindow 先销毁它们，真 Windows 的 `Window/destroy_tree`，ADR 0275）
    pub fn owned(&self, owner: u32) -> Vec<u32> {
        self.listed_tops(|w| w.owner == owner && owner != 0)
    }

    /// 活动窗口 `gone` 隐藏、最小化、销毁以后该激活谁（ADR 0275）：看得见、没最小化、没禁用、不是 WS_EX_NOACTIVATE 的顶层窗口，
    /// 在同一个桌面上，不是它自己、也不是它拥有的，别的进程的也算（two/fore.c 的 `hide`、`leave`）。它的主人合适就先给主人（对话框关了回到主窗口），再给 `previous` 里头一个合适的（动手的线程的
    /// 上一个活动窗口，[`crate::attach::Input::previous`]，真 Windows 2025 的 `Window/seam_next_*_before`；前台来以前那条线程的，
    /// [`crate::attach::Input::behind`]），都不行的看 `fallback`。一个也没有答 None
    pub fn next_active(&self, gone: &Left, previous: &[u32], fallback: Fallback) -> Option<u32> {
        let fits = |w: &Card| {
            w.parent == 0
                && w.style & (WS_VISIBLE | WS_DISABLED | WS_MINIMIZE) == WS_VISIBLE
                && w.ex_style & WS_EX_NOACTIVATE == 0
                && w.owner != gone.hwnd
                && w.desktop == gone.desktop
        };
        let mut found = self.ranked_everywhere(0, fits);
        found.retain(|&(_, hwnd)| hwnd != gone.hwnd);
        let fits = |hwnd: &u32| found.iter().any(|(_, fit)| fit == hwnd);
        let first = std::iter::once(&gone.owner).chain(previous).copied().find(fits);
        first.or_else(|| match fallback {
            // 一样近的（都没激活过）取前头的
            Fallback::Recent => {
                let recent = |hwnd: u32| self.with(u64::from(hwnd), |w| w.activated).unwrap_or(0);
                found.iter().rev().max_by_key(|&&(_, hwnd)| recent(hwnd)).map(|&(_, hwnd)| hwnd)
            }
            Fallback::Top => found.first().map(|&(_, hwnd)| hwnd),
            Fallback::Under => found.iter().find(|&&(rank, _)| rank < gone.rank).map(|&(_, hwnd)| hwnd),
        })
    }

    /// 用户把这个程序换到前面来了（Mac 的程序坞、切换程序）：给它哪一扇。最近激活过的那扇，和它自己让出去以前一样；都没激活过的给
    /// 最上面的。浮在上面的工具窗口只是显示着、没激活过，轮不到它；带 WS_EX_NOACTIVATE 的从来不挑（文档「Extended Window Styles」）。
    /// 禁用着的（开着对话框的主人）给它最近激活过的弹窗（文档「GetLastActivePopup」说的就是这件事）。没有合适的答 None
    pub fn to_come_back(&self) -> Option<u32> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let state = |w: &Window| w.style & (WS_VISIBLE | WS_DISABLED | WS_MINIMIZE);
        let on_top = |w: &Window| {
            w.is_top() && w.desktop == crate::winstation::INPUT_DESKTOP && w.ex_style & WS_EX_NOACTIVATE == 0
        };
        let mut all: Vec<(&Slot, &Window)> =
            slots.level(0).filter(|(_, w)| on_top(w) && state(w) & (WS_VISIBLE | WS_MINIMIZE) == WS_VISIBLE).collect();
        all.sort_by_key(|(slot, w)| std::cmp::Reverse((w.activated, slot.rank())));
        all.iter().find_map(|(slot, w)| {
            let popup = || {
                let popup = &slots[Windows::find(&slots, w.last_popup.into())?];
                popup.window.as_ref().filter(|w| on_top(w) && state(w) == WS_VISIBLE).map(|_| popup.handle())
            };
            if state(w) == WS_VISIBLE {
                Some(slot.handle())
            } else {
                popup()
            }
        })
    }

    /// 挑下一个激活谁要看 `hwnd` 的哪几样，趁它还在表里记下来；不在答 None
    pub fn leaving(&self, hwnd: u32) -> Option<Left> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let slot = &slots[Windows::find(&slots, u64::from(hwnd))?];
        let w = slot.window.as_ref()?;
        Some(Left { hwnd, owner: w.owner, desktop: w.desktop, rank: slot.rank() })
    }

    /// 文档「DPI_HOSTING_BEHAVIOR」：相同单位的父子共用画面，跨倍数的子树单独画。
    pub fn canvas_root(&self, handle: u64) -> Option<u32> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut index = Self::find(&slots, handle)?;
        for _ in 0..DEEPEST {
            let slot = &slots[index];
            let w = slot.window.as_ref()?;
            if w.parent == 0 {
                return Some(slot.handle());
            }
            // ADR 0352：越过进程边界的孩子也有自己的一张画布。
            let Some(up) = Self::find(&slots, w.parent.into()) else { return Some(slot.handle()) };
            if slots[up].window.as_ref()?.scale() != w.scale() {
                return Some(slot.handle());
            }
            index = up;
        }
        None
    }

    /// ADR 0352、WindowFromPoint：查本地顶层时顺手看沿途有没有外来的孩子。
    /// 只取一次窗口表锁。挂上共享牌和 JOIN 到达之间，也以共享牌为准。
    pub fn top_and_guests(&self, mut hwnd: u32) -> Option<(u32, bool)> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut guests = false;
        for _ in 0..MOST {
            let at = Self::find(&slots, hwnd.into())?;
            guests |= self.desk().guests(hwnd);
            match slots[at].window.as_ref()?.parent {
                0 => return Some((hwnd, guests)),
                parent => hwnd = parent,
            }
        }
        None
    }

    /// 文档「IsChild」：`child` 往上一层层的父窗口里有 `parent`，中间每一层都是子窗口（WS_CHILD）才算。`parent` 是桌面的也一样：
    /// 一路子窗口到桌面的才是它的孩子，顶层窗口（WS_CHILD、WS_POPUP 都给的也算）和它里头的都不是（真 Windows 的 deskparent.c 的
    /// child、child_popup、family_*）
    pub fn is_child(&self, parent: u64, child: u64) -> bool {
        let desktop = parent as u32 == DESKTOP;
        let parent = if desktop { Some(0) } else { self.see(parent, |w| w.hwnd) };
        let Some(parent) = parent else { return false };
        let mut at = child;
        for _ in 0..0x8000 {
            let look = |w: &Card| (w.style, w.parent, w.message);
            let Some((style, up, message)) = self.see(at, look) else { return false };
            if style & WS_CHILD == 0 || up == 0 && (!desktop || message || style & WS_POPUP != 0) {
                return false;
            }
            if up == parent {
                return true;
            }
            at = u64::from(up);
        }
        false
    }

    /// 往上找到顶层窗口（父窗口是 0 的那个）；不在答 None
    pub fn top_level(&self, handle: u64) -> Option<u32> {
        let mut hwnd = self.full(handle)?;
        for _ in 0..MOST {
            match self.with(u64::from(hwnd), |w| w.parent)? {
                0 => return Some(hwnd),
                parent => hwnd = parent,
            }
        }
        None
    }

    /// `hwnd` 激活了：记在它主人那一串最上面的窗口上（孙辈的弹出窗口也算到最上面的主人，真 Windows 的 `Window/bits_popup`）
    pub fn note_activated(&self, hwnd: u32) {
        let times = self.activations.fetch_add(1, Ordering::Relaxed) + 1;
        self.with(u64::from(hwnd), |w| w.off_card().activated = times);
        let mut top = hwnd;
        for _ in 0..MOST {
            match self.with(u64::from(top), |w| w.owner) {
                Some(owner) if owner != 0 && self.full(u64::from(owner)).is_some() => top = owner,
                _ => break,
            }
        }
        self.with(u64::from(top), |w| {
            if w.last_popup != hwnd {
                w.last_popup = hwnd;
            }
        });
    }

    /// 文档「GetLastActivePopup」：自己，或者它这一串里最后激活的弹出窗口（没了就又是自己）。
    /// 有主人的、子窗口都答自己（`Window/bits_popup`）；窗口不在答 None
    pub fn last_active_popup(&self, handle: u64) -> Option<u32> {
        let (me, last) = self.see(handle, |w| (w.hwnd, w.last_popup))?;
        Some(self.see(last.into(), |w| w.hwnd).unwrap_or(me))
    }

    /// 句柄对得上的那个窗口的格子号，只看低 32 位。查矩形、发消息都经过这里。
    #[inline]
    fn find(slots: &[Slot], handle: u64) -> Option<usize> {
        let (at, slot) = Self::slot_at(slots, handle)?;
        (slot.window.is_some() && handle as u32 == slot.handle()).then_some(at)
    }

    /// 只定位，不核对使用次数。普通窗口调用仍须经过 find。
    #[inline]
    fn slot_at(slots: &[Slot], handle: u64) -> Option<(usize, &Slot)> {
        let index = index_of(handle)?;
        // 只有这一个进程开窗口的时候，各段是连续的。直接拿这一格，不再查第二遍。
        match slots.get(index) {
            Some(slot) if slot.index == index => Some((index, slot)),
            _ => Self::other_block(slots, index),
        }
    }

    /// 真机 events32 的 notify_at_once_thread 和 notify_later_thread：只给本进程
    /// 窗口句柄的低字也能找到线程。只供 32 位 NotifyWinEvent 查归属，不放宽一般句柄检查。
    pub fn event_thread_from_low_word(&self, low: u16) -> Option<u32> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_, slot) = Self::slot_at(&slots, low.into())?;
        Some(slot.window.as_ref()?.thread as u32)
    }

    #[inline(never)]
    fn other_block(slots: &[Slot], index: usize) -> Option<(usize, &Slot)> {
        let block = slots.chunks(BLOCK).position(|range| range[0].index / BLOCK == index / BLOCK)?;
        let at = block * BLOCK + index % BLOCK;
        Some((at, slots.get(at)?))
    }

    /// 文档「SetThreadDpiAwarenessContext」：给 SendMessage、DispatchMessage 一次取齐，锁外调。
    #[inline]
    pub fn procedure(&self, handle: u64) -> Option<(u64, bool, u64, u32)> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let w = slots[Windows::find(&slots, handle)?].window.as_ref()?;
        Some((w.procedure, w.takes_ansi, w.thread, w.dpi_context))
    }

    /// 无头题在窗口线程都停稳时核对。包括隐藏窗口和消息窗口。
    #[cfg(feature = "ui-audit")]
    pub fn live_count(&self) -> usize {
        self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner).live().count()
    }

    /// 有没有这个窗口，有的话答它完整的句柄
    pub fn full(&self, handle: u64) -> Option<u32> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Self::find(&slots, handle).map(|_| handle as u32)
    }

    /// 文档「GetWindowThreadProcessId」。只问本进程的窗口，核对句柄和取线程共用一把锁。
    #[inline]
    pub fn handle_thread(&self, handle: u64) -> Option<(u32, u64)> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let w = slots[Self::find(&slots, handle)?].window.as_ref()?;
        Some((handle as u32, w.thread))
    }

    /// 真机 reshape.c 的 Order/_4 对照 p_4：外层没画，父窗不裁孩子时，两条
    /// WM_NCPAINT 的外框都从外层欠的角延到孩子右下角。照 Shape/kid 共用屏幕区域，
    /// 只合并已欠的边框，不扩大客户区，不把区域换成 1。两扇窗一起查、一起改。
    pub fn share_pending_borders(&self, parent: u32, child: u32, thread: u64) {
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let find = |h: u32| Self::find(&slots, h.into());
        let (Some(up), Some(at)) = (find(parent), find(child)) else { return };
        let Ok([up, at]) = slots.all.get_disjoint_mut([up, at]) else { return };
        let (Some(p), Some(c)) = (&mut up.window, &mut at.window) else { return };
        if c.parent != parent
            || p.thread != thread
            || c.thread != thread
            || p.scale() != c.scale()
            || p.style & WS_CLIPCHILDREN != 0
        {
            return;
        }
        let (Some(a), Some(b)) = (&mut p.update.border, &mut c.update.border) else { return };
        let outer = a.offset(p.window.left, p.window.top);
        if !outer.touches(c.window) || b.is_empty() {
            return;
        }
        let inner = b.offset(c.window.left, c.window.top);
        if let Some(both) = outer.combine(&inner, crate::region::RGN_OR) {
            let local = |r: Rect| both.offset(r.left.saturating_neg(), r.top.saturating_neg());
            *a = local(p.window);
            *b = local(c.window);
        }
    }

    /// 对这个窗口做 `f`。不在答 None。`f` 里不要再碰窗口表
    pub fn with<R>(&self, handle: u64, f: impl FnOnce(&mut Held) -> R) -> Option<R> {
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let index = Windows::find(&slots, handle)?;
        let mut held = Held(slots[index].window.as_mut()?, Change::Nothing);
        let (seen, thread) = (held.0.seen(), held.0.thread);
        let answer = f(&mut held);
        // 看得见的变成看不见的有好几处（SetWindowPos、WM_SETREDRAW、改样式），都要过这里
        let hid = seen && !held.0.seen();
        match held.1 {
            Change::Nothing => {}
            Change::UserData => {
                let value = held.0.user_data;
                let desk = self.desk();
                if desk.has_cards() {
                    desk.show_user_data(slots[index].index, value);
                }
            }
            Change::Any => self.show(&slots[index]),
        }
        if hid {
            self.went_out(thread);
        }
        Some(answer)
    }

    /// 主人、父窗口建好了、换了：答它以前为哪条线程连着输入、现在该连哪条（0 是没有），记下现在的。子窗口（WS_CHILD）看父窗口，
    /// 别的看主人：弹窗换进别的窗口里（SetParent）不算（真 Windows 2025 的 `Window/out_link_*`）
    pub fn rejoin(&self, hwnd: u32) -> (u64, u64) {
        self.input_parent(hwnd).map_or((0, 0), |(_, old, new, _)| (old, new))
    }

    /// farchild 的 focus、detach-input：只在本表找不到父窗口时才交给宿主查别的进程。
    /// 在同一把锁下记好本地的关联，答自己的线程、旧线程、新线程和还要查的父窗口。锁外才去问对方。
    pub fn input_parent(&self, hwnd: u32) -> Option<(u64, u64, u64, u32)> {
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let at = Self::find(&slots, hwnd.into())?;
        let w = slots[at].window.as_ref()?;
        let child = w.style & WS_CHILD != 0;
        let by = if child { w.parent } else { w.owner };
        let me = w.thread;
        let owner = Self::find(&slots, by.into()).and_then(|i| slots[i].window.as_ref()).map(|w| w.thread);
        let far = if child && owner.is_none() { by } else { 0 };
        let new = owner.filter(|&thread| thread != me).unwrap_or(0);
        let old = std::mem::replace(&mut slots[at].window.as_mut()?.joined, new);
        Some((me, old, new, far))
    }

    /// HiDpi/4_view0：一次改完所有跟进程的窗口和牌，放开窗口表才重建画面。
    pub fn declare_dpi(&self, context: u32, scale: i32) -> Vec<u32> {
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut changed = Vec::new();
        for slot in slots.iter_mut() {
            if let Some(w) = slot.window.as_mut().filter(|w| w.follows_process) {
                if w.declare_dpi(context, scale) {
                    changed.push(slot.handle());
                }
                self.show(slot);
            }
        }
        changed
    }

    /// 每个窗口做一遍 `f`（换类的背景画刷：同一类的窗口都跟着换）。`f` 里不要再碰窗口表
    pub fn each(&self, mut f: impl FnMut(&mut Window)) {
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        slots.iter_mut().filter_map(|slot| slot.window.as_mut()).for_each(&mut f);
        slots.live().for_each(|(slot, _)| self.show(slot));
    }

    /// 鼠标消息给谁（ADR 0271、0276）：光标下面看得见的顶层窗口里 Z 序最上面的，再往下找盖住那一点、看得见的子窗口，
    /// 一层层找到最里面的（真 Windows 的 `Window/activate_child`：点在子窗口上，消息给子窗口）。答窗口和它的客户区；
    /// 只看客户区，边框、标题栏还没算（Mac 那一半自己有边框）
    pub fn client_at(&self, x: i32, y: i32) -> Option<(u32, Rect)> {
        self.point_in(x, y, 1, &[], |w| w.client)
    }

    /// 那一点在哪个窗口上（文档「WindowFromPoint」，ADR 0290）：和 [`Windows::client_at`] 一样找，只是看整个窗口矩形（边框、标题栏也算）
    pub fn window_at(&self, x: i32, y: i32) -> Option<u32> {
        self.window_under(x, y, &[])
    }

    /// 同 [`Windows::window_at`]，顶层窗口里 `clear` 这几个不算（那一点是透明的，点到底下去，[`crate::layered::Layer::takes`]）
    pub fn window_under(&self, x: i32, y: i32, clear: &[u32]) -> Option<u32> {
        self.window_under_at(x, y, 1, clear)
    }

    pub fn window_under_at(&self, x: i32, y: i32, scale: i32, clear: &[u32]) -> Option<u32> {
        self.point_in(x, y, scale, clear, |w| w.window).map(|(hwnd, _)| hwnd)
    }

    /// 文档「WindowFromPoint」「Window Features」：同一桌面按顶层窗口的 Z 序比，不能拿子窗口的 Z 值跨进程比。
    /// 本进程的命中已扣掉形状、透明像素。别的进程只看共享的窗口矩形和样式，不等它取消息。
    /// 子窗口像 Window/enable_click_child 那样跳过禁用的。这里只给查询用，不改变输入交给谁。
    pub fn desktop_hit(&self, desktop: u64, (x, y): (i32, i32), local: Option<u32>) -> Option<u32> {
        self.desktop_hit_at(desktop, (x, y), 1, local)
    }

    pub fn desktop_hit_at(&self, desktop: u64, (x, y): (i32, i32), scale: i32, local: Option<u32>) -> Option<u32> {
        // 文档「Window Features」的 Layered Windows：分层窗口带透明样式时整个穿透。
        const THROUGH: u32 = WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let there = self.cards(|w| {
            let r = w.viewed(scale).window;
            w.desktop == desktop
                && !w.message
                && !w.cloaked
                && w.style & WS_VISIBLE != 0
                && x >= r.left
                && x < r.right
                && y >= r.top
                && y < r.bottom
                && (w.parent == 0 || w.style & WS_DISABLED == 0)
                && (w.parent != 0 || w.ex_style & THROUGH != THROUGH)
        });
        // WindowFromPoint：沿胜出的根往下，每一层都可能再次跨进程。
        // 保留本地顶层的透明和形状命中结果，不把另一个进程的子窗口当成顶层。
        let here = local.and_then(|h| self.top_level(h.into())).and_then(|top| self.peek(top.into()));
        let best = |parent| there.iter().filter(|w| w.parent == parent).max_by_key(|w| w.rank()).copied();
        let remote = best(0);
        if here.is_some_and(|w| remote.is_none_or(|r| w.rank() >= r.rank())) {
            return local.map(|h| self.mouse_child(h, (x, y), scale));
        }
        if let Some(mut at) = remote {
            // 和原来一样，用同一轮拿到的牌往下找。遇到跨进程的那层才合并本地的孩子。
            for _ in 0..DEEPEST {
                if self.desk().guests(at.hwnd) {
                    return Some(self.hit_in(at, x, y, scale));
                }
                let r = at.viewed(scale).client;
                if x < r.left || x >= r.right || y < r.top || y >= r.bottom || at.style & WS_MINIMIZE != 0 {
                    break;
                }
                let Some(child) = best(at.hwnd) else { break };
                at = child;
            }
            return Some(at.hwnd);
        }
        // 「WindowFromPoint」、progman.c 的 whole、last in order：外壳在所有顶层窗口下面，
        // 只补输入桌面内的空处。别把鼠标投递的本地命中也换成外壳。
        local.or_else(|| {
            let shell = self.raw_card(SHELL.into())?.viewed(scale);
            let r = shell.window;
            (shell.desktop == desktop
                && shell.style & WS_VISIBLE != 0
                && x >= r.left
                && x < r.right
                && y >= r.top
                && y < r.bottom)
                .then_some(SHELL)
        })
    }

    /// 文档「Mouse Input Overview」：本机交给这扇顶层窗口的点，只在它的子树里找。
    /// 普通窗口命中路径上没有外进程孩子，沿用已算出的结果。
    pub fn mouse_child(&self, local: u32, (x, y): (i32, i32), scale: i32) -> u32 {
        let mut at = local;
        let mut highest = None;
        for _ in 0..DEEPEST {
            if self.desk().guests(at) {
                highest = Some(at);
            }
            let Some(parent) = self.with(at.into(), |w| w.parent) else { break };
            if parent == 0 {
                break;
            }
            at = parent;
        }
        highest.and_then(|h| self.original(h.into())).map_or(local, |w| self.hit_in(w, x, y, scale))
    }

    fn hit_in(&self, mut at: Card, x: i32, y: i32, scale: i32) -> u32 {
        for _ in 0..DEEPEST {
            let r = at.viewed(scale).client;
            if x < r.left || x >= r.right || y < r.top || y >= r.bottom || at.style & WS_MINIMIZE != 0 {
                break;
            }
            let next = self.family(at.hwnd).into_iter().find_map(|h| {
                let c = self.original(h.into())?;
                let r = c.viewed(scale).window;
                if c.parent != at.hwnd
                    || c.style & (WS_VISIBLE | WS_DISABLED) != WS_VISIBLE
                    || x < r.left
                    || x >= r.right
                    || y < r.top
                    || y >= r.bottom
                {
                    return None;
                }
                let shape = self.with(h.into(), |w| {
                    let (px, py) = crate::metrics::point_in((x, y), scale, w.scale());
                    w.shape_has(px, py)
                });
                (shape != Some(false)).then_some(c)
            });
            let Some(child) = next else { break };
            at = child;
        }
        at.hwnd
    }

    /// 顶层窗口按 Z 序找 `area` 含这一点、看得见的（禁用的也算，真 Windows 的 `Window/enable_click_top`：WindowFromPoint 答它），
    /// 再一层层往里找看得见、没禁用的子窗口（禁用的子窗口不算，落在父窗口上，`Window/enable_click_child`）。落在形状外面的不算
    /// （`Window/wr_child` 的 out、`Shape/popup` 的 hit）
    fn point_in(
        &self,
        x: i32,
        y: i32,
        scale: i32,
        clear: &[u32],
        area: impl Fn(&Window) -> Rect,
    ) -> Option<(u32, Rect)> {
        let slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let inside = |c: &Rect| x >= c.left && x < c.right && y >= c.top && y < c.bottom;
        let top_most = |parent: u32| {
            slots
                .level(parent)
                .filter_map(|(slot, w)| {
                    let usable = parent == 0 || w.style & WS_DISABLED == 0;
                    let there = w.style & WS_VISIBLE != 0 && usable && !w.frame.cloaked;
                    // 文档「WindowFromPoint」：先在输入坐标里比较半开区间，不能把右边缘的半点先舍入。
                    let hit = there
                        && inside(&area(w).in_scale(w.scale(), scale))
                        && (w.shape.is_none() || {
                            let pixel = |v: i32| v.saturating_mul(w.scale()).div_euclid(scale);
                            w.shape_has(pixel(x), pixel(y))
                        });
                    let hwnd = slot.handle();
                    (hit && !clear.contains(&hwnd)).then(|| (slot.rank(), hwnd, area(w)))
                })
                .max_by_key(|&(rank, _, _)| rank)
                .map(|(_, hwnd, rect)| (hwnd, rect))
        };
        let mut found = top_most(0)?;
        while let Some(child) = top_most(found.0) {
            found = child;
        }
        Some(found)
    }

    /// `parent` 的子孙都挪 (dx, dy)（父窗口的客户区挪了：矩形存的是屏幕坐标，子窗口的位置从父窗口客户区算，跟着走）
    pub fn shift_descendants(&self, parent: u32, dx: i32, dy: i32) -> Vec<u32> {
        let mut away = Vec::new();
        if (dx, dy) == (0, 0) {
            return away;
        }
        let below = self.descendants(parent, None);
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let scale =
            Windows::find(&slots, parent.into()).and_then(|i| slots[i].window.as_ref()).map_or(1, Window::scale);
        for hwnd in below {
            let Some(at) = Windows::find(&slots, u64::from(hwnd)) else {
                away.push(hwnd);
                continue;
            };
            if let Some(w) = slots[at].window.as_mut() {
                let (dx, dy) = crate::metrics::point_in((dx, dy), scale, w.scale());
                let shift = |r: &mut Rect| *r = crate::paint::offset(r, dx, dy);
                shift(&mut w.window);
                shift(&mut w.client);
            }
            self.show(&slots[at]);
        }
        away
    }

    /// 换父窗口（文档「SetParent」），0 是桌面：答旧的父窗口（不是子窗口的答 0）。窗口不在、新父窗口不在、换给自己或自己的子孙答 None。
    /// 换过去在新的兄弟里最上面（Z 值照建窗口的两种算）；矩形不动，由调的人摆
    pub fn set_parent(&self, handle: u64, parent: u32) -> Option<u32> {
        let me = self.full(handle)?;
        if parent != 0 && (parent == me || self.descendants(me, None).contains(&parent)) {
            return None;
        }
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let index = Windows::find(&slots, handle)?;
        let z = if parent == 0 { self.desk().rise() } else { self.child_z(&slots, parent, true)? };
        let w = slots[index].window.as_mut()?;
        // 文档「SetParent」：换到普通父窗口或桌面后，就不再挂在 HWND_MESSAGE 下。
        w.message = false;
        let old = std::mem::replace(&mut w.parent, parent);
        slots[index].z = z;
        self.show(&slots[index]);
        self.unlink(&mut slots, old, index);
        Windows::link(&mut slots, parent, index);
        Some(old)
    }

    /// 拿走这个窗口
    pub fn remove(&self, handle: u64) -> Option<Window> {
        let mut slots = self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let index = Windows::find(&slots, handle)?;
        let gone = slots[index].window.take()?;
        self.objects.remove();
        slots.mark(index, false);
        let desk = self.desk();
        if desk.has_cards() {
            desk.replace_slot(slots[index].index, Card::default());
        }
        if gone.seen() {
            self.went_out(gone.thread);
        }
        self.unlink(&mut slots, gone.parent, index);
        Some(gone)
    }
}

/// 攒起来一起摆的（文档「BeginDeferWindowPos」「DeferWindowPos」「EndDeferWindowPos」）：句柄到攒下的一条条位置。
/// 句柄是这张表自己发的，高 16 位 0x7fff、低 16 位递增（不是 0，和窗口句柄的低 16 位从 0x20 起、隔 2 也分得开，
/// 用的地方只拿它回来问这张表）
#[derive(Default)]
pub struct Deferred {
    objects: crate::gui::UserObjects,
    next: u16,
    open: HashMap<u32, Vec<WindowPos>>,
}

impl Deferred {
    pub fn counted(objects: crate::gui::UserObjects) -> Self {
        Self { objects, ..Self::default() }
    }

    /// 微软「BeginDeferWindowPos」：`count` 只是预计几个，不够时自己长。开不出新的一份答 NULL。
    pub fn begin(&mut self, count: usize) -> u32 {
        // 低 16 位只有一半能用。满了再绕也没有空号，不能拿着锁让 End 一直等。
        if self.open.len() >= 1 << 15 {
            return 0;
        }
        loop {
            self.next = self.next.wrapping_add(1) | 1;
            let handle = 0x7fff_0000 | u32::from(self.next);
            if let std::collections::hash_map::Entry::Vacant(slot) = self.open.entry(handle) {
                slot.insert(Vec::with_capacity(count.min(64)));
                self.objects.add();
                return handle;
            }
        }
    }

    /// 攒一条；句柄不对答 false
    pub fn add(&mut self, handle: u32, pos: WindowPos) -> bool {
        self.open.get_mut(&handle).map(|list| list.push(pos)).is_some()
    }

    /// 拿走攒下的（结束、放弃）；句柄不对答 None
    pub fn take(&mut self, handle: u32) -> Option<Vec<WindowPos>> {
        let list = self.open.remove(&handle)?;
        self.objects.remove();
        Some(list)
    }
}

/// 非客户区有多宽（见模块说明）：左右各几、上下各几、标题栏多高
fn frame(style: u32, ex_style: u32) -> (i32, i32, i32) {
    frame_for(style, ex_style, new_program(), crate::metrics::layout_dpi())
}

/// 同 [`frame`]，新老程序由 `new` 给（ADR 0285，真 Windows 的 Window/spi_subsystem、spi_subsystem6）：
/// - 从外往里一层一层加（真 Windows 的考题 edit/edges.c，和窗口、AdjustWindowRectEx 都对过）：凸起的两圈（WS_DLGFRAME、
///   WS_THICKFRAME、WS_EX_DLGMODALFRAME 任一个），要是浅的一圈（[`static_edge`]）就只有那一圈；能拖大小的再加 SM_CXFRAME 加
///   SM_CXPADDEDBORDER 少 SM_CXDLGFRAME（5）；有 WS_BORDER、WS_DLGFRAME、WS_EX_DLGMODALFRAME 的里面还有一圈；
/// - 新程序里带标题栏的窗口不能拖大小也当能拖的算（8，老程序是 3）；不带标题栏的新老一样
///
/// `dpi` 不是 96 的，每个数都换成那个 DPI 的（文档「AdjustWindowRectExForDpi」，真 Windows 的 `Window/bits_adjust_*`）
fn frame_for(style: u32, ex_style: u32, new: bool, dpi: u32) -> (i32, i32, i32) {
    frame_layers(style, ex_style, new, dpi, false)
}

fn frame_layers(style: u32, ex_style: u32, new: bool, dpi: u32, flat: bool) -> (i32, i32, i32) {
    let metric = |index| metric_for_dpi(index, &Screen::FALLBACK, dpi);
    let modal = ex_style & WS_EX_DLGMODALFRAME != 0;
    let wide = style & WS_THICKFRAME != 0 || (new && style & WS_CAPTION == WS_CAPTION);
    let raised = modal || style & (WS_DLGFRAME | WS_THICKFRAME) != 0;
    let lined = modal || style & (WS_BORDER | WS_DLGFRAME) != 0;
    // SM_CXBORDER、SM_CXDLGFRAME、SM_CXFRAME（高的号各大一），凸起的两圈是 SM_CXDLGFRAME 少一条边框
    let across = |border, dialog, sizing| {
        let line = metric(border);
        let outer = match () {
            () if static_edge(ex_style) => line,
            () if raised && !flat => metric(dialog) - line,
            () => 0,
        };
        outer + if wide { metric(sizing) + metric(92) - metric(dialog) } else { 0 } + if lined { line } else { 0 }
    };
    let (mut x, mut y) = (across(5, 7, 32), across(6, 8, 33));
    if ex_style & WS_EX_CLIENTEDGE != 0 {
        x += metric(45);
        y += metric(46);
    }
    let caption = match style & WS_CAPTION == WS_CAPTION {
        true if ex_style & WS_EX_TOOLWINDOW != 0 => metric(51),
        true => metric(4),
        false => 0,
    };
    (x, y, caption)
}

/// 边框左右、上下各多宽（不算客户区边框）：最大化的窗口四边各露出去这么多（真 Windows 的 `Window/zn_info_*`）
pub fn border(style: u32, ex_style: u32) -> (i32, i32) {
    let (x, y, _) = frame(style, ex_style & !WS_EX_CLIENTEDGE);
    (x, y)
}

/// 浅的一圈（WS_EX_STATICEDGE）算不算：不是对话框的凸边（WS_EX_DLGMODALFRAME）时才算（真 Windows 的 `Window/frame_static_modal`）；
/// 重叠窗口刚建好还带着 WS_EX_WINDOWEDGE（[`created_styles`]），那时不算（考题 edit/edges.c 的 make_0_*_20000）
pub fn static_edge(ex_style: u32) -> bool {
    ex_style & (WS_EX_STATICEDGE | WS_EX_DLGMODALFRAME | WS_EX_WINDOWEDGE) == WS_EX_STATICEDGE
}

/// 边框是不是窗口自己画（子窗口的，没标题栏也不能拖大小的弹出窗口的）；别的顶层窗口 Mac 那一半画
pub fn has_own_frame(style: u32) -> bool {
    style & WS_CHILD != 0 || (style & WS_CAPTION != WS_CAPTION && style & WS_THICKFRAME == 0)
}

/// 建窗口、改大小时问不问最大最小（文档「WM_GETMINMAXINFO」）：能拖大小的、重叠窗口（不是弹出、不是子窗口）问
pub fn asks_min_max(style: u32) -> bool {
    style & WS_THICKFRAME != 0 || style & (WS_POPUP | WS_CHILD) == 0
}

/// 默认的非客户区处理：窗口矩形 `window` 换成客户区（见模块说明）。边框比窗口还大时客户区是空的。
/// 显示着的滚动条右边、下边各让出 SM_CXVSCROLL、SM_CYHSCROLL（真 Windows 的 `Window/scroll_fresh`：200 宽的让成 183）。
///
/// 放不下的不让（真 Windows 的 `ClientSmall/*`，二十种样式、宽高各二十二样）：
/// - 边框、标题栏、菜单栏总是让，让过头的那一边当 0；
/// - 客户区边框：剩下的宽、高都放得下两边（4）才让；
/// - 滚动条：让客户区边框以前就是空的，两条都不让；竖的要剩下的宽够 17，横的要剩下的高比 17 还多。
///
/// 0 高的窗口显示、藏起滚动条，客户区因此一样大，不会再发 WM_SIZE：在 WM_SIZE 里显示滚动条的控件（RichEdit）才停得下来
/// （`RichSmall/*`）
pub fn client_rect(style: u32, ex_style: u32, menu: bool, window: Rect) -> Rect {
    client_and_bars(style, ex_style, menu, window, false).0
}

/// 样式里有滚动条的窗口，[竖的, 横的] 让没让出地方：没让的不画，点还点得中（[`bar_hit`]）
pub fn bars_fit(style: u32, ex_style: u32, menu: bool, window: Rect) -> [bool; 2] {
    client_and_bars(style, ex_style, menu, window, false).1
}

/// 点（和 `client` 一样的坐标）在滚动条上答 WM_NCHITTEST 的 HTVSCROLL、HTHSCROLL，两条交着的角上能拖大小的答 HTBOTTOMRIGHT、
/// 不能的答 HTGROWBOX；都不在答 None。`fit` 是 [`bars_fit`]：没让出地方的那条，认的是客户区里头贴着右边、下边的 17 点，
/// 压着左边框、上边框也先认它；有标题栏的，横条和角先于客户区，竖条后于客户区（真 Windows 的 `ScrollSmall/caption_vh_60x30`、`17x60`）
pub fn bar_hit(style: u32, client: &Rect, fit: [bool; 2], x: i32, y: i32) -> Option<i64> {
    const HTGROWBOX: i64 = 4;
    const HTHSCROLL: i64 = 6;
    const HTVSCROLL: i64 = 7;
    const HTBOTTOMRIGHT: i64 = 17;
    let band = |has: u32, fit: bool, edge: i32, size: i32, at: i32| {
        let from = if fit { edge } else { edge.saturating_sub(size) };
        style & has != 0 && (from..from.saturating_add(size)).contains(&at)
    };
    let inside = (client.left..client.right).contains(&x) && (client.top..client.bottom).contains(&y);
    let metric = |index| system_metric(index, &Screen::FALLBACK);
    let in_vertical = band(WS_VSCROLL, fit[0], client.right, metric(2), x);
    let in_horizontal = band(WS_HSCROLL, fit[1], client.bottom, metric(3), y);
    match (in_vertical, in_horizontal) {
        (true, true) => Some(if style & WS_THICKFRAME != 0 { HTBOTTOMRIGHT } else { HTGROWBOX }),
        (true, false) if inside && style & WS_CAPTION == WS_CAPTION => None,
        (true, false) if (client.top..client.bottom).contains(&y) => Some(HTVSCROLL),
        (false, true) if (client.left..client.right).contains(&x) => Some(HTHSCROLL),
        // 真机 ScrollSmall/caption_vh_100x80、30x60、60x30：横条下方还有一行 HTCLIENT，
        // 含交角下面和右边界上的点。放不下横条时从客户区末尾起算。
        _ if style & (WS_CAPTION | WS_HSCROLL) == WS_CAPTION | WS_HSCROLL
            && y == client.bottom.saturating_add(if fit[1] { metric(3) } else { 0 })
            && (client.left..=client.right.saturating_add(if fit[0] { metric(2) } else { 0 })).contains(&x) =>
        {
            Some(1)
        }
        _ => None,
    }
}

fn client_and_bars(style: u32, ex_style: u32, menu: bool, window: Rect, flat: bool) -> (Rect, [bool; 2]) {
    // 最小化的没有客户区（真 Windows 的 `Window/zm_min`：客户区 0×0，左上角就是窗口的）
    if style & WS_MINIMIZE != 0 {
        return (Rect { right: window.left, bottom: window.top, ..window }, [true; 2]);
    }
    let metric = |index| system_metric(index, &Screen::FALLBACK);
    let (x, y, caption) =
        frame_layers(style, ex_style & !WS_EX_CLIENTEDGE, new_program(), crate::metrics::layout_dpi(), flat);
    let mut client = window.shrunk(x, y + caption + if menu { metric(15) } else { 0 }, x, y);
    let empty = client.width() == 0 || client.height() == 0;
    let (edge_x, edge_y) = (metric(45), metric(46));
    if ex_style & WS_EX_CLIENTEDGE != 0 && client.width() >= 2 * edge_x && client.height() >= 2 * edge_y {
        client = client.grown(-edge_x, -edge_y);
    }
    let fit = [!empty && client.width() >= metric(2), !empty && client.height() > metric(3)];
    if style & WS_VSCROLL != 0 && fit[0] {
        client.right -= metric(2);
    }
    if style & WS_HSCROLL != 0 && fit[1] {
        client.bottom -= metric(3);
    }
    (client, fit)
}

/// 窗口矩形去掉边框、标题栏剩下的那块（菜单栏、客户区边框、滚动条、客户区都在里面）。Mac 那一半自己画边框和标题栏，
/// 顶层窗口在 Mac 上露出来的就是这一块（里程碑 M2：菜单栏要露出来）
pub fn inner_rect(style: u32, ex_style: u32, window: Rect) -> Rect {
    let (x, y, caption) = frame(style, ex_style & !WS_EX_CLIENTEDGE);
    window.shrunk(x, y + caption, x, y)
}

/// 画面最多留多大：窗口能有 65535 见方，那要 16 GB。真 Windows 只画得到屏幕上的那块（farshape.c 的 large_*）；
/// 这里从左上角留起，窗口挪动时画面不用重排。每边不过 16384（苹果公开的「Metal Feature Set Tables」：2D 纹理最大边长），一共不过 2^27 点
fn holdable_canvas(r: Rect) -> Rect {
    const LONGEST: i32 = 1 << 14;
    let (w, h) = (r.width().min(LONGEST), r.height().min(LONGEST));
    let h = if i64::from(w) * i64::from(h) > 1 << 27 { h.min(LONGEST / 2) } else { h };
    Rect { right: r.right.min(r.left.saturating_add(w)), bottom: r.bottom.min(r.top.saturating_add(h)), ..r }
}

/// 顶层窗口的画面盖住哪一块：平常是 [`inner_rect`]。程序答 WM_NCCALCSIZE 时把客户区留到了边框、标题栏里
/// （文档「Custom Window Frame Using DWM」：标题栏自己画的窗口，浏览器、编辑器都是），连那些地方一起盖住：
/// 客户区里画的都看得见（真 Windows 的 nccalc 题：顶上一行就是程序画的颜色）。客户区伸到窗口外面的不管
pub fn canvas_rect(style: u32, ex_style: u32, window: Rect, client: Rect) -> Rect {
    // 边框自己画的弹出窗口（提示、下拉的列表）：连边框一起
    if has_own_frame(style) {
        return window;
    }
    let inner = inner_rect(style, ex_style, window);
    if client.left >= client.right || client.top >= client.bottom {
        return inner;
    }
    Rect {
        left: inner.left.min(client.left.max(window.left)),
        top: inner.top.min(client.top.max(window.top)),
        right: inner.right.max(client.right.min(window.right)),
        bottom: inner.bottom.max(client.bottom.min(window.bottom)),
    }
}

/// 有标题栏样式的窗口，标题栏是不是程序自己画的：客户区伸进了标题栏里。这种窗口的标题栏、按钮都不用系统的
pub fn own_caption(style: u32, ex_style: u32, window: Rect, client: Rect) -> bool {
    style & WS_CAPTION == WS_CAPTION
        && client.top < client.bottom
        && client.top < inner_rect(style, ex_style, window).top
}

/// 菜单栏（文档「GetMenuBarInfo」的 rcBar）：在 [`inner_rect`] 的最上面，高 `high`（平常 SM_CYMENU 少一行），下面空一行再是客户区
/// （真 Windows 的 `Window/menubar_bar`：400×240 的重叠窗口在窗口里 (8, 31)、384×19，SM_CYMENU 20，客户区在它下面 1 个像素）
pub fn menu_bar_rect(style: u32, ex_style: u32, window: Rect, high: i32) -> Rect {
    let inner = inner_rect(style, ex_style, window);
    let bottom = inner.top.saturating_add(high).min(inner.bottom);
    Rect { bottom, ..inner }
}

/// 文档「AdjustWindowRectEx」（ADR 0259）：想要客户区 `client`，窗口矩形要多大，和 [`client_rect`] 正好反过来；
/// 有菜单（`menu`）的上边再加一行菜单（SM_CYMENU，文档说不算菜单折行）；照哪个 DPI 算由 `dpi` 给（文档「AdjustWindowRectExForDpi」）
pub fn window_rect(style: u32, ex_style: u32, menu: bool, client: Rect, dpi: u32) -> Rect {
    window_rect_for(style, ex_style, menu, client, new_program(), dpi)
}

fn window_rect_for(style: u32, ex_style: u32, menu: bool, client: Rect, new: bool, dpi: u32) -> Rect {
    // 问的是样式，不是哪个窗口：WS_EX_WINDOWEDGE 不管（考题 edit/edges.c 的 make_*_20100）
    let (x, y, caption) = frame_for(style, ex_style & !WS_EX_WINDOWEDGE, new, dpi);
    let bar = if menu { metric_for_dpi(15, &Screen::FALLBACK, dpi) } else { 0 };
    // 答给程序的，真机装不下就绕回来（farpos.c 的 adjust_*）
    Rect {
        left: client.left.wrapping_sub(x),
        top: client.top.wrapping_sub(y + caption + bar),
        right: client.right.wrapping_add(x),
        bottom: client.bottom.wrapping_add(y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::metric_for;

    /// 真 Windows 2025 的 farpos.c：SetWindowPos 的位置、大小收进 16 位，没让它挪、改大小的原样留着；0x8000 也当没给
    #[test]
    fn a_place_is_kept_within_sixteen_bits() {
        let far = WindowPos {
            x: i32::MIN,
            y: i32::MAX,
            cx: -5,
            cy: 70000,
            ..WindowPos::from_bytes(&[0; WINDOW_POS_SIZE]).unwrap()
        };
        let at = |flags| {
            let p = WindowPos { flags, ..far }.asked();
            (p.x, p.y, p.cx, p.cy)
        };
        assert_eq!(at(0), (-32768, 32767, 0, 65535));
        assert_eq!(at(SWP_NOMOVE), (i32::MIN, i32::MAX, 0, 65535));
        assert_eq!(at(SWP_NOSIZE), (-32768, 32767, -5, 70000));
        let work = Rect { left: 0, top: 0, right: 1024, bottom: 720 };
        assert_eq!(default_place(WS_POPUP, (0x8000, 9, 0x8000, 9), work, 0), ((0, 0, 0, 0), false));
    }

    /// 65535 见方的窗口画面要 16 GB：从左上角留一块，平常的一点不少
    #[test]
    fn a_huge_canvas_is_cut_from_the_top_left() {
        let size = |x, y, w, h| {
            let r = holdable_canvas(Rect::sized(x, y, w, h));
            assert_eq!((r.left, r.top), (x, y));
            (r.width(), r.height())
        };
        assert_eq!(size(-8, -8, 7680, 4320), (7680, 4320));
        assert_eq!(size(5, 5, 65535, 65535), (16384, 8192));
        assert_eq!(size(5, 5, 65535, 40), (16384, 40));
        assert_eq!(size(i32::MAX - 3, 5, 9, 9), (3, 9));
        assert_eq!(size(0, 0, 0, 0), (0, 0));
    }

    /// 真 Windows 2025 的 deskparent.c 的 style_*：WS_CHILD、WS_POPUP 都没有的补标题栏，于是也有 WS_EX_WINDOWEDGE；
    /// CREATESTRUCT 里的扩展样式只看程序给的
    #[test]
    fn a_new_window_keeps_more_than_it_was_given() {
        for (style, ex, told, kept) in [
            (0, 0, 0, (0x04C0_0000, 0x100)),
            (WS_BORDER, 0, 0, (0x04C0_0000, 0x100)),
            (WS_DLGFRAME, 0, 0x100, (0x04C0_0000, 0x100)),
            (WS_THICKFRAME, 0, 0x100, (0x04C4_0000, 0x100)),
            (0, WS_EX_CLIENTEDGE, 0x200, (0x04C0_0000, 0x300)),
            (WS_POPUP, 0, 0, (0x8400_0000, 0)),
            (WS_POPUP | WS_BORDER, 0, 0, (0x8480_0000, 0)),
            (WS_CHILD, 0, 0, (0x4000_0000, 0)),
            (WS_CHILD | WS_POPUP, 0, 0, (0xC400_0000, 0)),
        ] {
            assert_eq!((edged(style, ex), created_styles(style, ex)), (told, kept), "{style:x} {ex:x}");
        }
    }

    /// restyle_*：父窗口是桌面的，WS_CLIPSIBLINGS 去不掉；有父窗口的、消息窗口的照给的存
    #[test]
    fn a_top_window_always_clips_its_siblings() {
        for new in [0, WS_POPUP, WS_CHILD, WS_BORDER] {
            assert_eq!(stored_style(false, true, 0x04C0_0000, new), new | WS_CLIPSIBLINGS);
            assert_eq!(stored_style(false, false, 0x4000_0000, new), new);
        }
        assert_eq!(stored_style(true, true, WS_EX_TOPMOST, 0), WS_EX_TOPMOST);
        // 有没有底图也是（barewin.cpp 的 later）：加不上，去不掉，WS_EX_LAYERED 照改
        for top in [false, true] {
            let both = WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP;
            assert_eq!(stored_style(true, top, 0, both), WS_EX_LAYERED);
            assert_eq!(stored_style(true, top, both, 0), WS_EX_NOREDIRECTIONBITMAP);
        }
    }

    /// `Window/default_*`（ADR 0307，2022 那台第一遍，工作区 1024×728）：弹出窗口、子窗口给 CW_USEDEFAULT 当 0；
    /// 重叠窗口大小是工作区宽的 3/4、高的 3/4 少 21（768×525），位置在第几格就离工作区左上角几个 26；
    /// 位置给了、宽给 CW_USEDEFAULT 的，右下角是下一格加上系统挑的大小（第 4 格：812×559），这一格不占
    #[test]
    fn use_default_places_like_real_windows() {
        use crate::metrics::Rect;
        let d = USE_DEFAULT;
        let work = Rect { left: 0, top: 0, right: 1024, bottom: 728 };
        let popup = |x, y, cx, cy| default_place(WS_POPUP, (x, y, cx, cy), work, 1);
        assert_eq!(popup(d, d, d, d), ((0, 0, 0, 0), false));
        assert_eq!(popup(d, 50, 120, 33), ((0, 0, 120, 33), false));
        assert_eq!(popup(10, 20, d, 40), ((10, 20, 0, 0), false));
        assert_eq!(default_place(WS_CHILD, (d, 30, 50, 60), work, 1), ((0, 0, 50, 60), false));
        let overlapped = 0x00CF_0000;
        assert_eq!(default_place(overlapped, (d, d, d, d), work, 1), ((26, 26, 768, 525), true));
        assert_eq!(default_place(overlapped, (d, 77, 300, 200), work, 3), ((78, 78, 300, 200), true));
        assert_eq!(default_place(overlapped, (60, 70, d, 123), work, 4), ((60, 70, 812, 559), false));
        assert_eq!(default_place(overlapped, (60, 70, 300, d), work, 4), ((60, 70, 300, d), false), "只有宽才管高");
        assert_eq!(default_place(0, (d, d, d, d), work, 6), ((156, 156, 768, 525), true));
        let shifted = Rect { left: -100, top: 40, right: 924, bottom: 768 };
        assert_eq!(default_place(overlapped, (d, d, d, d), shifted, 1), ((-74, 66, 768, 525), true));
        assert_eq!(default_place(overlapped, (60, 70, 300, 200), work, 1), ((60, 70, 300, 200), false));
    }

    const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;

    /// 外壳的窗口：在顶层窗口的最下面，看得到、数得到，不在窗口表里（改不了它），挑下一个前台也轮不到；没有外壳的（测试）什么也没有
    #[test]
    fn the_shell_is_under_every_window() {
        struct Shelled;
        impl Others for Shelled {
            fn changes(&self) -> u64 {
                0
            }
            fn blocks(&self) -> Vec<usize> {
                Vec::new()
            }
            fn hold(&self, _: usize) -> bool {
                false
            }
            fn shell(&self) -> Option<Card> {
                Some(Card {
                    window: Rect { left: -40, top: 0, right: 800, bottom: 600 },
                    hwnd: SHELL,
                    thread: 92,
                    style: WS_VISIBLE,
                    desktop: 0,
                    ..Card::default()
                })
            }
        }
        let windows = Windows::new();
        let top = windows.add(plain()).unwrap();
        let shell = u64::from(SHELL);
        assert_eq!((windows.peek(shell), windows.relative(top.into(), GW_HWNDNEXT)), (None, Some(0)));
        windows.share(Arc::default(), Box::new(Shelled));
        assert_eq!(windows.desktop_hit_at(0, (-80, 0), 2, None), Some(SHELL));
        assert_eq!(windows.desktop_hit_at(0, (800, 0), 1, None), None);
        assert_eq!(windows.desktop_hit_at(1, (0, 0), 1, None), None);
        assert_eq!(windows.desktop_hit_at(0, (10, 10), 1, Some(top)), Some(top));
        let under = windows.add(plain()).unwrap();
        let (first, last) = (windows.everywhere_on(0)[0], windows.everywhere_on(0)[1]);
        assert_eq!([first, last].iter().filter(|w| [top, under].contains(w)).count(), 2);
        let step = |hwnd: u32, how| windows.relative(hwnd.into(), how);
        assert_eq!(
            [GW_HWNDNEXT, GW_HWNDLAST, GW_HWNDFIRST].map(|how| step(first, how)),
            [last, SHELL, first].map(Some)
        );
        assert_eq!(step(last, GW_HWNDNEXT), Some(SHELL));
        assert_eq!([GW_HWNDPREV, GW_HWNDNEXT, GW_HWNDFIRST].map(|how| step(SHELL, how)), [last, 0, first].map(Some));
        assert_eq!(windows.peek(shell).map(|card| card.thread), Some(92));
        assert!(windows.with(shell, |_| ()).is_none() && windows.full(shell).is_none());
        let kid = windows.add(Window { parent: first, ..plain() }).unwrap();
        assert_eq!((step(kid, GW_HWNDNEXT), step(kid, GW_HWNDLAST)), (Some(0), Some(kid)));
    }

    /// 两个进程各一张窗口表，合用一块桌面
    struct Pair {
        tables: [Windows; 2],
        world: Arc<World>,
        words: &'static [AtomicU64],
    }

    /// 哪个进程活着，段换过几回人，占着哪些段问过几回
    struct World {
        living: [std::sync::atomic::AtomicBool; 2],
        changes: AtomicU64,
        asked: AtomicU64,
        /// 那一段还占不占着问过几回：看别的进程的窗口，每回都先问
        held: AtomicU64,
    }

    impl Pair {
        fn new() -> Pair {
            struct Rest(usize, Arc<World>);
            impl Others for Rest {
                fn changes(&self) -> u64 {
                    self.1.changes.load(Ordering::Relaxed)
                }
                fn blocks(&self) -> Vec<usize> {
                    self.1.asked.fetch_add(1, Ordering::Relaxed);
                    (0..2).filter(|&block| self.hold(block)).collect()
                }
                fn hold(&self, block: usize) -> bool {
                    self.1.held.fetch_add(1, Ordering::Relaxed);
                    block == self.0 && self.1.living[block].load(Ordering::Relaxed)
                }
            }
            let words = crate::desk::tests::shared();
            let world = Arc::new(World {
                living: [true.into(), true.into()],
                changes: 0.into(),
                asked: 0.into(),
                held: 0.into(),
            });
            let tables = [0, 1].map(|me| {
                let windows = Windows::new();
                windows.claim_from(Box::new(move || Some(me)));
                windows.share(Arc::new(Desk::over(words).unwrap()), Box::new(Rest(1 - me, world.clone())));
                windows
            });
            Pair { tables, world, words }
        }

        /// 第 1 个进程被杀了：牌还在，段还记在它名下
        fn kill(&self) {
            self.world.living[1].store(false, Ordering::Relaxed);
        }

        /// 又来一个进程，占下第 1 个进程以前的段（宿主的 claim_range：换的回数加一）
        fn start(&self) -> Windows {
            let windows = Windows::new();
            windows.claim_from(Box::new(|| Some(1)));
            let _ = windows.desk.set(Arc::new(Desk::over(self.words).unwrap()));
            self.world.living[1].store(true, Ordering::Relaxed);
            self.world.changes.fetch_add(1, Ordering::Relaxed);
            windows
        }

        /// 在第 `which` 个进程里开一扇看得见的顶层窗口
        fn open(&self, which: usize, owner: u32) -> u32 {
            let thread = 0x100 + which as u64;
            self.tables[which].add(Window { style: WS_VISIBLE, owner, thread, ..plain() }).unwrap()
        }
    }

    #[test]
    fn foreign_rect_and_hit_use_the_readers_scale() {
        let pair = Pair::new();
        let [a, b] = &pair.tables;
        let hwnd = pair.open(1, 0);
        let raw = Card {
            scale: 2,
            window: Rect { left: -11, top: 4, right: 30, bottom: 24 },
            client: Rect { left: -8, top: 6, right: 28, bottom: 22 },
            ..b.peek(hwnd.into()).unwrap()
        };
        b.desk().show(index_of(hwnd.into()).unwrap(), raw);
        let view = a.peek(hwnd.into()).unwrap();
        assert_eq!(view.window, Rect { left: -6, top: 2, right: 15, bottom: 12 });
        assert_eq!(view.client, Rect { left: -4, top: 3, right: 14, bottom: 11 });
        assert_eq!(a.desktop_hit(0, (13, 8), None), Some(hwnd));
        assert_eq!(a.desktop_hit(0, (15, 8), None), None);
        assert_eq!(view.viewed(2).client, raw.client);
        assert_eq!(a.rects_at(hwnd.into(), 1), Some((view.window, view.client)));
        assert_eq!(a.rects_at(hwnd.into(), 2), Some((raw.window, raw.client)));
        let own = b.peek(hwnd.into()).unwrap();
        assert_eq!(b.rects_at(hwnd.into(), 2), Some((own.window.scaled(2), own.client.scaled(2))));
        assert_eq!(a.last_seen(hwnd.into()), Some(raw));
    }

    // 文档「Window Features」「GetWindow」「SetParent」「EnumChildWindows」：
    // 开窗、换父、枚举各从一边问，和同进程的 Window/enum_child 比次序。
    #[test]
    fn far_child_tree() -> Result<(), &'static str> {
        let pair = Pair::new();
        let [a, b] = &pair.tables;
        let top = pair.open(0, 0);
        let local = a.add(Window { parent: top, style: WS_VISIBLE | WS_CHILD, ..plain() }).ok_or("建窗口")?;
        let child =
            b.add(Window { parent: top, style: WS_VISIBLE | WS_CHILD | WS_CLIPSIBLINGS, ..plain() }).ok_or("建窗口")?;
        let deep = a.add(Window { parent: child, style: WS_VISIBLE | WS_CHILD, ..plain() }).ok_or("建窗口")?;
        for table in [a, b] {
            assert_eq!(table.descendants(top, None), [local, child, deep]);
            assert_eq!(table.relative(local.into(), GW_HWNDNEXT), Some(child));
            assert_eq!(table.root(deep.into()), Some(top));
        }
        assert_eq!(a.set_parent(top.into(), deep), None);
        let rect = Rect { left: 0, top: 0, right: 10, bottom: 10 };
        let clip = b.covering(child, &rect, false, false).ok_or("外面的兄弟")?;
        assert_eq!(clip.over, [rect]);
        assert_eq!(a.mouse_child(local, (3, 4), 1), local);
        assert!(b.put(Move { hwnd: child, after: HWND_TOP, topmost: None, stay: false }));
        assert_eq!(a.relative(top.into(), GW_CHILD), Some(child));
        assert_eq!(a.mouse_child(local, (3, 4), 1), deep);
        assert_eq!(a.shift_descendants(top, 2, 3), [child]);
        assert_eq!(a.shift_descendants(top, -2, -3), [child]);
        assert!(b.covering(child, &rect, false, false).ok_or("露出来")?.over.is_empty());
        assert_eq!(a.desktop_hit(0, (3, 4), Some(local)), Some(deep));
        assert_eq!(b.desktop_hit(0, (3, 4), None), Some(deep));
        assert_eq!(b.set_parent(child.into(), 0), Some(top));
        assert!(!a.desk().guests(top));
        assert_eq!(a.descendants(top, None), [local]);
        assert_eq!(b.set_parent(child.into(), local), Some(0));
        assert_eq!(a.descendants(top, None), [local, child, deep]);
        pair.kill();
        assert_eq!(a.descendants(top, None), [local]);
        Ok(())
    }

    #[test]
    #[ignore = "手动量普通建窗，不问别的进程"]
    fn far_child_cost() -> Result<(), &'static str> {
        let pair = Pair::new();
        let a = &pair.tables[0];
        let top = pair.open(0, 0);
        for parent in [0, top] {
            let mut times = [0; 9];
            for time in &mut times {
                let start = std::time::Instant::now();
                for _ in 0..20000 {
                    let w = a.add(Window { parent, ..plain() }).ok_or("建窗口")?;
                    a.remove(w.into());
                }
                *time = start.elapsed().as_nanos() / 20000;
            }
            times.sort_unstable();
            println!("子窗口={} 建完拿走中位数 {} 纳秒", parent != 0, times[4]);
        }
        assert_eq!(pair.world.held.load(Ordering::Relaxed), 0);
        Ok(())
    }

    #[test]
    fn desktop_hit_compares_roots_then_descends_in_the_winner() {
        let pair = Pair::new();
        let [a, b] = &pair.tables;
        let here = pair.open(0, 0);
        let there = pair.open(1, 0);
        let kid = |parent| b.add(Window { style: WS_CHILD | WS_VISIBLE, parent, ..plain() }).unwrap();
        let child = kid(there);
        let deep = kid(child);
        let hit = || a.desktop_hit(0, (3, 4), Some(here));
        assert_eq!(hit(), Some(deep));
        assert_eq!(a.desktop_hit(1, (3, 4), None), None);
        assert_eq!(a.desktop_hit(0, (10, 4), None), None);
        b.with(deep.into(), |w| w.style |= WS_DISABLED);
        assert_eq!(hit(), Some(child));
        b.with(child.into(), |w| w.style &= !WS_VISIBLE);
        assert_eq!(hit(), Some(there));
        a.put(Move { hwnd: here, after: HWND_TOP, topmost: None, stay: false });
        assert_eq!(hit(), Some(here));
        pair.kill();
        assert_eq!(a.desktop_hit(0, (3, 4), None), None);
    }

    /// 后台的进程轮流把自己的几扇提到最上面（只到前台那扇的下面）：提多少回也盖不到前台那扇上面，最后提的在自己别的上面
    /// （two/order.c 的 `rise`）。前台那扇下面还有前台进程别的、两个进程抢着提、下面什么也没有，都一样
    #[test]
    fn rising_behind_the_front_never_covers_it() {
        for (under, both) in [(true, false), (false, false), (true, true), (false, true)] {
            let pair = Pair::new();
            let [a, b] = &pair.tables;
            let mut lifted = vec![(1, pair.open(1, 0)), (1, pair.open(1, 0))];
            if both {
                lifted.push((0, pair.open(0, 0)));
            }
            let still = under.then(|| pair.open(0, 0));
            let front = pair.open(0, 0);
            for (who, hwnd) in lifted.iter().chain(&lifted) {
                pair.tables[*who].put(Move { hwnd: *hwnd, after: front, topmost: None, stay: false });
            }
            for round in 0..3_000 {
                let (who, hwnd) = lifted[round % lifted.len()];
                assert!(pair.tables[who].put(Move { hwnd, after: front, topmost: None, stay: false }));
                let order = a.everywhere_on(0);
                assert_eq!(order[..2], [front, hwnd], "第 {round} 回，{under} {both}");
                assert_eq!(b.everywhere_on(0), order);
                assert!(still.is_none_or(|still| order.contains(&still)));
            }
        }
    }

    /// 一个跟在一个下面、夹在别的进程的两扇中间：放不下了自己这几扇一起重新排，次序不乱，也不出去
    #[test]
    fn a_crowd_between_two_foreign_windows_keeps_its_order() {
        let pair = Pair::new();
        let [_, b] = &pair.tables;
        let (low, mut mine) = (pair.open(0, 0), Vec::new());
        (0..40).for_each(|_| mine.push(pair.open(1, 0)));
        let high = pair.open(0, 0);
        for round in 0..20 {
            let mut last = high;
            for &hwnd in mine.iter().skip(round % 3).chain(mine.iter().take(round % 3)) {
                b.put(Move { hwnd, after: last, topmost: None, stay: false });
                last = hwnd;
            }
            let order = b.everywhere_on(0);
            let want: Vec<u32> = mine.iter().skip(round % 3).chain(mine.iter().take(round % 3)).copied().collect();
            assert_eq!((order[0], &order[1..41], order[41]), (high, &want[..], low), "第 {round} 回");
        }
    }

    /// 别的进程的一扇下面自己好些扇一扇跟一扇，中间放不下重新排过以后，送到最下面的还是真在最下面，再摆到它下面的也是（真 Windows 2025 的
    /// two/order.c 的 `crowd`）
    #[test]
    fn the_bottom_is_below_a_crowd_that_was_spread_again() {
        for many in [4, 11, 12, 13, 14, 24, 60] {
            let pair = Pair::new();
            let [a, b] = &pair.tables;
            let front = pair.open(0, 0);
            let crowd: Vec<u32> = (0..many).map(|_| pair.open(1, 0)).collect();
            let put = |hwnd, after| b.put(Move { hwnd, after, topmost: None, stay: false });
            put(crowd[many - 1], front);
            let mut want = vec![front, crowd[many - 1]];
            for (i, &hwnd) in crowd[..many - 1].iter().enumerate() {
                put(hwnd, want[i]);
                want.insert(i + 1, hwnd);
                assert_eq!(a.everywhere_on(0)[many - 2 - i..], want, "{many} 扇，第 {i} 扇");
            }
            for after in [crate::window::zorder::HWND_BOTTOM, 0] {
                let new = pair.open(1, 0);
                put(new, if after == 0 { want[many + 1] } else { after });
                want.push(new);
                assert_eq!((a.everywhere_on(0), b.everywhere_on(0)), (want.clone(), want.clone()), "{many} 扇");
            }
            put(crowd[0], crate::window::zorder::HWND_BOTTOM);
            want.remove(1);
            want.push(crowd[0]);
            assert_eq!(a.everywhere_on(0), want);
        }
    }

    /// 别的进程的两扇一点空也没留：落在下面那扇的下面，不到上面那扇的上面去
    #[test]
    fn no_room_at_all_falls_below() {
        let pair = Pair::new();
        let [a, b] = &pair.tables;
        let (mine, low, high) = (pair.open(1, 0), pair.open(0, 0), pair.open(0, 0));
        {
            let mut slots = a.slots.lock().unwrap();
            let [low, high] = [low, high].map(|hwnd| Windows::find(&slots, hwnd.into()).unwrap());
            slots[high].z = slots[low].z + 1;
            a.show(&slots[high]);
        }
        b.put(Move { hwnd: mine, after: high, topmost: None, stay: false });
        assert_eq!(a.everywhere_on(0), [high, low, mine]);
    }

    /// 置顶的消息窗口、别的桌面上置顶的，不挡这张桌面上的提到最上面（two/order.c 的 `msg`）；这张桌面上的置顶窗口照样在上面
    #[test]
    fn topmost_windows_elsewhere_do_not_stand_in_the_way() {
        let pair = Pair::new();
        let [a, b] = &pair.tables;
        let top = |w: Window| Window { ex_style: WS_EX_TOPMOST, style: WS_VISIBLE, thread: 0x101, ..w };
        let one = b.add(top(Window { message: true, ..plain() })).unwrap();
        b.add(top(Window { desktop: 7, ..plain() })).unwrap();
        let (first, second) = (pair.open(0, 0), pair.open(0, 0));
        let lift = |hwnd: u32, after: u32| {
            let plan = a.plan(hwnd, after, false).unwrap();
            (plan[0].after, plan.into_iter().any(|m| a.put(m)))
        };
        assert_eq!((lift(first, HWND_TOP), a.everywhere_on(0)), ((HWND_TOP, true), vec![first, second]));
        assert_eq!((lift(second, HWND_NOTOPMOST), a.everywhere_on(0)), ((HWND_TOP, false), vec![first, second]));
        let real = b.add(top(plain())).unwrap();
        assert_eq!((lift(second, HWND_TOP), a.everywhere_on(0)), ((real, true), vec![real, second, first]));
        assert_eq!(b.last_seen(one.into()).map(|w| w.message), Some(true));
    }

    /// 一个进程开了又关很多回以后没了：占到同一段的下一个进程的句柄，和它用过的一个也不重（two/order.c 的 `reuse`）。数到头从 1 再来
    #[test]
    fn handles_of_a_gone_process_do_not_come_back() {
        for times in [1, 64, 65, 200, 0x3ffe, 0x3fff] {
            let pair = Pair::new();
            let mut last = 0;
            for time in 0..times {
                if time != 0 {
                    pair.tables[1].remove(last.into());
                }
                last = pair.open(1, 0);
            }
            let beside = pair.open(1, 0);
            pair.kill();
            let next = pair.start();
            let new = [0, 1].map(|_| next.add(plain()).unwrap());
            assert_eq!(new.map(|h| h & 0xffff), [last, beside].map(|h| h & 0xffff), "同样的两格");
            assert_eq!(new.map(|h| h >> 16), [times % 0x3fff + 1, 2], "开关了 {times} 回");
        }
    }

    /// 两个进程的窗口排在同一个 Z 序里：后开的在上面，提到最上面的盖住对面的（two/fore.c 的 `behind`、`first`）
    #[test]
    fn windows_of_two_processes_share_one_order() {
        let pair = Pair::new();
        let [a, b] = &pair.tables;
        let (a1, b1, a2) = (pair.open(0, 0), pair.open(1, 0), pair.open(0, 0));
        assert_eq!((a.everywhere_on(0), b.everywhere_on(0)), (vec![a2, b1, a1], vec![a2, b1, a1]));
        b.put(Move { hwnd: b1, after: HWND_TOP, topmost: None, stay: false });
        assert_eq!(a.everywhere_on(0), [b1, a2, a1]);
        // 摆到对面的窗口下面
        b.put(Move { hwnd: b1, after: a2, topmost: None, stay: false });
        assert_eq!(a.everywhere_on(0), [a2, b1, a1]);
        let step = |table: &Windows, from: u32, relation| table.relative(from.into(), relation);
        assert_eq!((step(a, a2, GW_HWNDNEXT), step(a, b1, GW_HWNDNEXT)), (Some(b1), Some(a1)));
        assert_eq!((step(b, a1, GW_HWNDPREV), step(b, a1, GW_HWNDFIRST)), (Some(b1), Some(a2)));
    }

    /// 前台窗口没了轮到谁，对面的窗口也算（`hide`）；对面的进程没了，它的窗口就都不在了（`killed`）
    #[test]
    fn the_next_active_window_may_belong_to_another_process() {
        let pair = Pair::new();
        let [a, b] = &pair.tables;
        let (a1, b1, a2) = (pair.open(0, 0), pair.open(1, 0), pair.open(0, 0));
        let gone = a.leaving(a2).unwrap();
        assert_eq!(a.next_active(&gone, &[], Fallback::Under), Some(b1));
        b.with(b1.into(), |w| w.style |= WS_DISABLED);
        assert_eq!(a.next_active(&gone, &[], Fallback::Under), Some(a1));
        b.with(b1.into(), |w| w.style &= !WS_DISABLED);
        pair.kill();
        assert_eq!((a.next_active(&gone, &[], Fallback::Under), a.peek(b1.into())), (Some(a1), None));
        assert_eq!((a.last_seen(b1.into()).map(|w| w.hwnd), a.everywhere_on(0)), (Some(b1), vec![a2, a1]));
    }

    /// 段没换过人的不重新问，牌没写过的不重新看；进程没了、又来一个占了它的段，看见的马上是新的。没了的进程的句柄不会指着新来的窗口
    #[test]
    fn others_are_asked_about_again_only_when_something_changed() {
        let pair = Pair::new();
        let asked = || pair.world.asked.load(Ordering::Relaxed);
        let [a, b] = &pair.tables;
        let (a1, b1) = (pair.open(0, 0), pair.open(1, 0));
        assert_eq!((a.everywhere_on(0), asked()), (vec![b1, a1], 1));
        let b2 = pair.open(1, 0);
        b.with(b1.into(), |w| w.message = true);
        assert_eq!((a.everywhere_on(0), asked()), (vec![b2, a1], 1), "牌写过了，看见新的，不用重新问");
        // 牌没写过的用上回看来的：偷偷改了共享内存，数没变
        let place = crate::desk::tests::hwnd_of(BLOCK + 1);
        let before = pair.words[place].swap(0, Ordering::Relaxed);
        assert_eq!(a.everywhere_on(0), [b2, a1]);
        pair.words[place].store(before, Ordering::Relaxed);

        pair.kill();
        assert_eq!((a.everywhere_on(0), a.relative(a1.into(), GW_HWNDPREV), asked()), (vec![a1], Some(0), 1));
        let new = pair.start();
        let c1 = new.add(Window { style: WS_VISIBLE, thread: 0x200, ..plain() }).unwrap();
        assert_eq!((a.everywhere_on(0), asked()), (vec![c1, a1], 2));
        assert_eq!((c1 & 0xffff, c1 == b1), (b1 & 0xffff, false), "同一格，句柄不一样");
        assert_eq!((a.peek(b1.into()), a.last_seen(b2.into())), (None, None));
        assert_eq!(a.see(c1.into(), |w| w.thread), Some(0x200));
    }

    /// 窗口没了、那一格又给了新窗口：旧句柄别的进程也认得出不是它，前台、Z 序、关系都不会错到新窗口头上
    #[test]
    fn an_old_handle_does_not_reach_the_window_that_took_its_place() {
        let pair = Pair::new();
        let [a, b] = &pair.tables;
        let (a1, old) = (pair.open(0, 0), pair.open(1, 0));
        assert_eq!(a.relative(old.into(), GW_HWNDNEXT), Some(a1));
        b.remove(old.into());
        let new = pair.open(1, a1);
        assert_eq!((new & 0xffff, new == old), (old & 0xffff, false));
        for table in [a, b] {
            assert_eq!((table.peek(old.into()), table.root(old.into())), (None, None));
            assert_eq!((table.last_seen(old.into()), table.relative(old.into(), GW_OWNER)), (None, None));
            assert_eq!(table.siblings(old.into()), []);
            assert_eq!(table.plan(a1, old, false), None, "摆到没了的窗口下面");
            assert_eq!(table.relative(new.into(), GW_OWNER), Some(a1));
        }
        // 占满一格的次数会转回来，但不会是 0
        assert_ne!(new >> 16, 0);
    }

    /// 一个进程开满了自己的就开不出来，关一扇又能开一扇，别的进程照样开（two/full.c）
    #[test]
    fn a_process_that_leaks_windows_runs_out_alone() {
        let windows = Windows::new();
        let kid = |parent| Window { style: WS_CHILD, parent, ..plain() };
        let top = windows.add(plain()).unwrap();
        // 只有最后一段会满：前面的直接当成满的，不一扇扇开
        {
            let mut slots = windows.slots.lock().unwrap();
            while slots.len() < BLOCKS_EACH * BLOCK {
                windows.grow(&mut slots).unwrap();
            }
            for at in 1..slots.len() {
                let slot = &mut slots[at];
                (slot.uses, slot.z, slot.window) = (1, CHILD_Z - slot.index as u64, Some(kid(top)));
                slots.mark(at, true);
                Windows::link(&mut slots, top, at);
            }
        }
        assert_eq!(windows.add(plain()), None);
        let gone = windows.children(top)[5];
        windows.remove(gone.into());
        let again = windows.add(kid(top));
        assert_eq!((again.map(|hwnd| hwnd & 0xffff), windows.add(plain())), (Some(gone & 0xffff), None));
        const { assert!(BLOCKS_EACH * 3 < BLOCKS, "几个开满了的进程，别的进程还开得了") };
    }

    /// 随便建、换父窗口（换进换出、父窗口先没了的）、换桌面、删：每一层的单子和一格格数出来的一样，问顶层的几样也一样
    #[test]
    fn every_level_is_listed_as_it_is() {
        let windows = Windows::new();
        let mut turn = 0x9e37_79b9_7f4a_7c15_u64;
        let mut roll = |n: usize| {
            turn = turn.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
            (turn >> 33) as usize % n
        };
        let (mut all, mut gone): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new());
        for step in 0..3000 {
            match roll(8) {
                0..=3 if all.len() < 2 * BLOCK => {
                    let parent = if all.is_empty() || roll(4) == 0 { 0 } else { all[roll(all.len())] };
                    let (message, desktop) = (parent == 0 && roll(5) == 0, 1 + roll(2) as u64);
                    let style = if parent == 0 { 0 } else { WS_CHILD };
                    all.push(windows.add(Window { parent, message, desktop, style, ..plain() }).unwrap());
                }
                0..=5 if all.len() > 1 => {
                    let to = if roll(3) == 0 { 0 } else { all[roll(all.len())] };
                    windows.set_parent(all[roll(all.len())].into(), to);
                }
                _ if !all.is_empty() => {
                    let hwnd = all.swap_remove(roll(all.len()));
                    windows.remove(hwnd.into()).unwrap();
                    gone.push(hwnd);
                }
                _ => {}
            }
            let slots = windows.slots.lock().unwrap();
            for &parent in [0, 0x1234].iter().chain(&all).chain(gone.iter().rev().take(8)) {
                let mut listed: Vec<u32> = slots.level(parent).map(|(slot, _)| slot.handle()).collect();
                let there = slots.iter().filter(|slot| slot.window.as_ref().is_some_and(|w| w.parent == parent));
                let mut counted: Vec<u32> = there.map(Slot::handle).collect();
                listed.sort_unstable();
                counted.sort_unstable();
                assert_eq!(listed, counted, "第 {step} 步 {parent:x}");
            }
            drop(slots);
            assert_eq!(windows.everywhere(|_| true), windows.listed(|w| w.parent == 0), "第 {step} 步");
            assert_eq!(windows.on_desktop(1), windows.listed(|w| w.is_top() && w.desktop == 1), "第 {step} 步");
            if let Some(&hwnd) = all.last() {
                let up = windows.with(hwnd.into(), |w| w.parent).unwrap();
                let level = windows.listed(|w| w.parent == up);
                let mine = windows.see(hwnd.into(), Windows::beside).unwrap();
                let slow: Vec<u32> =
                    level.into_iter().filter(|&h| windows.see(h.into(), &mine) == Some(true)).collect();
                assert_eq!(windows.siblings(hwnd.into()), slow, "第 {step} 步 {hwnd:x} 同一层的");
                let next = slow.iter().skip_while(|&&h| h != hwnd).nth(1).copied().unwrap_or(0);
                assert_eq!(windows.relative(hwnd.into(), GW_HWNDNEXT), Some(next), "第 {step} 步 {hwnd:x}");
            }
        }
        assert!(gone.len() > 500);
    }

    /// 真机 Order/_4、p_4：GetRgnBox 问到的都是屏幕坐标。合并前后客户区欠画的地方不变。
    #[test]
    fn reframed_child_shares_pending_borders() -> Result<(), &'static str> {
        let windows = Windows::new();
        let rect = |left, top, right, bottom| Rect { left, top, right, bottom };
        let make = |parent, window: Rect, part: Region| {
            let mut w = Window { parent, window, client: window, style: WS_CHILD | WS_VISIBLE, ..plain() };
            w.update.add_border(&part, (window.width(), window.height()));
            w.update.invalidate(rect(1, 2, 5, 6), true);
            windows.add(w).ok_or("建窗口")
        };
        let g = windows.add(plain()).ok_or("建外层")?;
        let p = make(g, rect(30, 30, 410, 310), Region::rect(rect(-10, -10, 90, 90)))?;
        // 内层宽 360、高 260，重算的一圈细边连同原先欠的角。
        let ring = Region::rect(rect(0, 0, 360, 260))
            .combine(&Region::rect(rect(1, 1, 359, 259)), crate::region::RGN_DIFF)
            .ok_or("扣掉客户区")?;
        let part = Region::union_all(vec![ring, Region::rect(rect(-10, -10, 80, 80))]);
        let c = make(p, rect(40, 40, 400, 300), part)?;
        let bounds = |h: u32| {
            windows
                .with(h.into(), |w| {
                    assert_eq!(w.update.rect(), rect(1, 2, 5, 6));
                    assert!(w.update.frame && w.update.erase);
                    w.update.border.as_ref().map(|b| b.offset(w.window.left, w.window.top).bounds())
                })
                .flatten()
        };
        let before = [bounds(p), bounds(c)];
        windows.with(p.into(), |w| w.style |= WS_CLIPCHILDREN);
        windows.share_pending_borders(p, c, 1);
        assert_eq!([bounds(p), bounds(c)], before);
        windows.with(p.into(), |w| w.style &= !WS_CLIPCHILDREN);
        windows.share_pending_borders(p, c, 2);
        windows.share_pending_borders(g, c, 1);
        assert_eq!([bounds(p), bounds(c)], before);
        windows.share_pending_borders(p, c, 1);
        assert_eq!([bounds(p), bounds(c)], [Some(rect(20, 20, 400, 300)); 2]);
        Ok(())
    }

    /// 子窗口从上往下、父窗口没了还答得出、换了父窗口跟着走：和从头到尾看一遍的一样
    #[test]
    fn children_are_the_ones_whose_parent_it_is() {
        let windows = Windows::new();
        let kid = |parent| windows.add(Window { style: WS_CHILD, parent, ..plain() }).unwrap();
        let (one, two) = (windows.add(plain()).unwrap(), windows.add(plain()).unwrap());
        let kids: Vec<u32> = (0..70).map(|i| kid(if i % 3 == 0 { two } else { one })).collect();
        let same = |step: &str| {
            for parent in [one, two, kids[1], kids[5], 0, 0x1234] {
                let slow = windows.listed(|w| w.parent == parent && parent != 0);
                assert_eq!(windows.children(parent), slow, "{step} {parent:x}");
                if parent != 0 {
                    assert_eq!(windows.family(parent), slow, "销毁次序 {step} {parent:x}");
                }
            }
        };
        same("建好");
        windows.put(Move { hwnd: kids[1], after: 1, topmost: None, stay: false });
        windows.put(Move { hwnd: kids[69], after: 0, topmost: None, stay: false });
        same("挪过");
        for (hwnd, to) in [(kids[2], two), (kids[3], kids[1]), (kids[4], 0)] {
            windows.set_parent(hwnd.into(), to);
        }
        same("换过父窗口");
        for hwnd in [kids[7], kids[8], kids[5]] {
            windows.remove(hwnd.into());
        }
        (0..3).for_each(|_| _ = kid(two));
        same("没了又开");
        windows.remove(one.into());
        assert!(!windows.children(one).is_empty());
        same("父窗口先没");
    }

    /// 子窗口挪来挪去，次序、答的变没变和从头排的（[`zorder::shift`]）一样：老往一处塞、塞到没空的，半路换了父窗口、开了新的、有一扇带
    /// WS_EX_TOPMOST 的；没塞满的，合用的牌只写自己那一张
    #[test]
    fn a_child_moves_alone_among_its_siblings() {
        let pair = Pair::new();
        let a = &pair.tables[0];
        let kid = |parent, ex_style| a.add(Window { style: WS_CHILD, parent, ex_style, ..plain() }).unwrap();
        let (top, other) = (pair.open(0, 0), pair.open(0, 0));
        let stranger = kid(other, 0);
        let mut order: zorder::Order = (0..12).map(|_| (kid(top, 0), false)).collect();
        let (mut seed, mut slow) = (7u64, 0);
        let mut next = |most: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % most
        };
        let written = || a.desk().times(block_of(top.into()).unwrap());
        for round in 0..1500 {
            let one = order[next(order.len())].0;
            let after = match next(9) {
                0 => HWND_TOP,
                1 => zorder::HWND_BOTTOM,
                2 => order[next(order.len())].0,
                // 不是兄弟的
                3 => stranger,
                // 老往头一扇下面塞
                _ => order[0].0,
            };
            let m = Move { hwnd: one, after, topmost: None, stay: false };
            let (before, was) = (written(), order.clone());
            let turns = a.turns(m);
            let moved = zorder::shift(&mut order, m);
            assert_eq!(turns, moved, "第 {round} 回 {m:x?} {was:x?}");
            assert_eq!(a.put(m), moved, "第 {round} 回 {m:x?} {was:x?}");
            assert_eq!(a.children(top), order.iter().map(|&(w, _)| w).collect::<Vec<_>>(), "第 {round} 回 {m:x?}");
            let wrote = written() - before;
            slow += u64::from(wrote > 1);
            assert!(
                wrote == u64::from(moved) || (2..=order.len()).contains(&(wrote as usize)),
                "第 {round} 回写了 {wrote} 张"
            );
            if round % 100 == 99 {
                order.push((kid(top, 0), false));
                let gone = order.remove(3).0;
                a.set_parent(gone.into(), other);
            }
        }
        assert!((1..150).contains(&slow), "从头排了 {slow} 回");
        // 文档「SetWindowPos」：本来就不置顶的又取消置顶，不动
        assert!(!a.put(Move { hwnd: order[5].0, after: HWND_TOP, topmost: None, stay: true }));
        assert_eq!(a.children(top)[5], order[5].0);
        // 带 WS_EX_TOPMOST 的在头里，提到最上面的停在它下面
        let high = kid(top, WS_EX_TOPMOST);
        a.put(Move { hwnd: high, after: HWND_TOP, topmost: Some(true), stay: false });
        let last = order.pop().unwrap().0;
        assert!(a.put(Move { hwnd: last, after: HWND_TOP, topmost: None, stay: false }));
        assert_eq!(a.children(top)[..2], [high, last]);
    }

    /// 别的进程的窗口开着，在自己的子窗口里走、挪次序：和没有它们时一样，一回也不去问它们；问它们的子窗口照样答得出
    #[test]
    fn walking_ones_own_children_does_not_look_abroad() {
        let pair = Pair::new();
        let [a, b] = &pair.tables;
        let kid = |table: &Windows, parent| table.add(Window { style: WS_CHILD, parent, ..plain() }).unwrap();
        let (mine, theirs) = (pair.open(0, 0), pair.open(1, 0));
        let kids = [0; 5].map(|_| kid(a, mine));
        let far = [0; 3].map(|_| kid(b, theirs));
        let step = |hwnd: u32, how| a.relative(hwnd.into(), how).unwrap();
        // 先把别的进程的看过一回；以后每去看一回，这里都多数一回
        a.everywhere_on(0);
        let looked = || pair.world.held.load(Ordering::Relaxed);
        let before = looked();
        assert_eq!([GW_HWNDFIRST, GW_HWNDLAST].map(|how| step(kids[2], how)), [kids[0], kids[4]]);
        assert_eq!([GW_HWNDNEXT, GW_HWNDPREV].map(|how| step(kids[2], how)), [kids[3], kids[1]]);
        assert_eq!((step(kids[4], GW_HWNDNEXT), step(mine, GW_CHILD), step(kids[0], GW_CHILD)), (0, kids[0], 0));
        assert!(a.put(Move { hwnd: kids[3], after: 0, topmost: None, stay: false }));
        assert_eq!(a.siblings(kids[0].into()), [kids[3], kids[0], kids[1], kids[2], kids[4]]);
        assert_eq!(looked(), before);
        assert_eq!((step(theirs, GW_CHILD), step(far[1], GW_HWNDNEXT)), (far[0], far[2]));
        assert_eq!((a.siblings(far[1].into()), step(mine, GW_HWNDPREV)), (far.to_vec(), theirs));
        assert!(looked() > before);
    }

    /// 平常的顶层窗口客户区外面没有我们画的；有滚动条、菜单栏、没有标题栏、有形状、是子窗口的都有
    #[test]
    fn only_a_plain_top_level_window_leaves_its_outside_to_the_mac() {
        let top = || Window { style: WS_OVERLAPPEDWINDOW, ..plain() };
        assert!(!top().paints_outside());
        assert!(Window { menu: 5, ..top() }.paints_outside());
        assert!(Window { style: WS_OVERLAPPEDWINDOW | WS_VSCROLL, ..top() }.paints_outside());
        assert!(Window { style: WS_OVERLAPPEDWINDOW | WS_HSCROLL, ..top() }.paints_outside());
        assert!(Window { style: WS_POPUP | WS_BORDER, ..top() }.paints_outside());
        assert!(Window { style: WS_CHILD | WS_BORDER, menu: 5, ..top() }.paints_outside());
        assert!(Window { shape: Some(Default::default()), ..top() }.paints_outside());
    }

    /// 只看有窗口的格子：放进去、拿走、段满了再要一段，和从头到尾看一遍的一样，新的总放在头一个空格子里
    #[test]
    fn the_marks_say_which_slots_hold_a_window() {
        let windows = Windows::new();
        let same = || {
            let slots = windows.slots.lock().unwrap();
            let marked: Vec<usize> = slots.live().map(|(slot, _)| slot.index).collect();
            let there: Vec<usize> = slots.iter().filter(|slot| slot.window.is_some()).map(|slot| slot.index).collect();
            assert_eq!(marked, there);
            assert_eq!(slots.free(), slots.iter().position(|slot| slot.window.is_none()));
        };
        same();
        let all: Vec<u32> = (0..2 * BLOCK + 3).map(|_| windows.add(plain()).unwrap()).inspect(|_| same()).collect();
        // 一段的头一个、末一个，中间的，下一段的头一个
        let gone = [0, 5, BLOCK - 1, BLOCK, 2 * BLOCK];
        for at in gone {
            assert!(windows.remove(all[at].into()).is_some());
            same();
        }
        for at in gone {
            let again = windows.add(plain()).unwrap();
            assert_eq!(block_of(again.into()).zip(index_of(again.into())), Some((at / BLOCK, at)));
            same();
        }
        assert_eq!(windows.everywhere(|_| true).len(), all.len());
    }

    /// 对面看得见这边窗口的样子，改了马上就是新的；销毁了就没有了。主人、子窗口、弹窗隔着进程也问得到（`popup`）
    #[test]
    fn another_process_sees_the_window_as_it_is_now() {
        let pair = Pair::new();
        let [a, b] = &pair.tables;
        let a1 = pair.open(0, 0);
        let b1 = pair.open(1, a1);
        let kid = |parent, id| a.add(Window { style: WS_CHILD, parent, menu: id, thread: 0x100, ..plain() }).unwrap();
        let (k1, k2) = (kid(a1, 1), kid(a1, 2));
        let k3 = kid(k1, 3);
        assert_eq!(b.descendants(a1, None), a.descendants(a1, None));
        assert_eq!(b.descendants(a1, None).len(), 3);
        assert_eq!((b.root(k3.into()), b.see(k2.into(), |w| w.menu)), (Some(a1), Some(2)));
        assert_eq!(b.relative(a1.into(), GW_CHILD), a.relative(a1.into(), GW_CHILD));
        assert_eq!((a.relative(b1.into(), GW_OWNER), a.relative(a1.into(), GW_ENABLEDPOPUP)), (Some(a1), Some(b1)));
        let moved = Rect { left: 5, top: 6, right: 7, bottom: 8 };
        a.with(a1.into(), |w| (w.window, w.user_data) = (moved, 9));
        assert_eq!(b.see(a1.into(), |w| (w.window, w.user_data)), Some((moved, 9)));
        // 只换这一格的、和别的一起换的，别的进程都看得到
        assert_eq!(a.with(a1.into(), |w| w.set_user_data(10)), Some(9));
        assert_eq!(b.see(a1.into(), |w| (w.window, w.user_data)), Some((moved, 10)));
        a.with(a1.into(), |w| {
            w.menu = 5;
            w.set_user_data(11)
        });
        assert_eq!(b.see(a1.into(), |w| (w.menu, w.user_data)), Some((5, 11)));
        a.with(a1.into(), |w| {
            w.set_user_data(12);
            w.menu = 6;
        });
        assert_eq!(b.see(a1.into(), |w| (w.menu, w.user_data)), Some((6, 12)));
        // IsWindowUnicode 照现在的过程：换过过程，别的进程问到的也跟着变
        let procedures = crate::winproc::Procedures::default();
        for ansi in [true, false] {
            a.with(a1.into(), |w| procedures.install(w, 0x7ff0_1234, ansi));
            assert_eq!((a.see(a1.into(), |w| w.ansi), b.see(a1.into(), |w| w.ansi)), (Some(ansi), Some(ansi)));
        }
        a.remove(k2.into());
        assert_eq!((b.peek(k2.into()), b.card(b1.into())), (None, None));
    }

    #[test]
    fn mixed_window_keeps_odd_pixels_and_early_default_follows_declaration() {
        // 「WindowFromPoint」「DPI virtualization」及真 Windows HiDpi/4_view0。
        let windows = Windows::new();
        let r = Rect { left: -13, top: 21, right: 788, bottom: 522 };
        let a = windows
            .add(Window { style: WS_VISIBLE, window: r, client: r, retina: true, dpi_context: 0x22, ..plain() })
            .unwrap();
        let b = windows.add(Window { follows_process: true, ..plain() }).unwrap();
        assert_eq!(windows.window_under_at(787, 521, 2, &[]), Some(a));
        assert_eq!(windows.window_under_at(788, 521, 2, &[]), None);
        assert_eq!(windows.rects_at(a.into(), 2), Some((r, r)));
        assert_eq!(windows.declare_dpi(0x11, 2), vec![b]);
        assert_eq!(windows.with(a.into(), |w| (w.window, w.dpi_context)), Some((r, 0x22)));
        assert_eq!(
            windows.with(b.into(), |w| (w.client.width(), w.dpi_context, w.min_position)),
            Some((20, 0x11, (-1, -1)))
        );
        assert!(windows.declare_dpi(0x22, 2).is_empty());
    }

    // MonitorFromWindow、Window/zm_max_min：最小化前的矩形与普通矩形分别换单位。
    // 再次最小化不能记下停放点，也不能沿用上一次的屏。
    #[test]
    fn minimized_monitor_follows_the_last_maximized_rect() {
        use crate::zoom::State;
        let normal = Rect { left: 20, top: 30, right: 300, bottom: 180 };
        let window = Rect { left: -800, top: 100, right: 0, bottom: 700 };
        let parked = Rect { left: -32000, top: -32000, right: -31840, bottom: -31972 };
        let mut w = Window { normal, window, style: WS_MAXIMIZE, ..plain() };
        w.change_state(State::Minimized);
        assert_eq!(w.monitor_rect(), window);
        w.window = parked;
        w.change_state(State::Minimized);
        assert_eq!(w.monitor_rect(), window);
        assert!(w.rescale(2));
        assert_eq!(w.monitor_rect(), window.scaled(2));
        assert_eq!(w.normal, normal.scaled(2));
        w.change_state(State::Maximized);
        w.window = Rect { left: 2000, top: 0, right: 3600, bottom: 1200 };
        let right = w.window;
        w.change_state(State::Minimized);
        w.window = parked;
        assert_eq!(w.monitor_rect(), right);
        w.change_state(State::Normal);
        w.window = w.normal;
        w.change_state(State::Minimized);
        w.window = parked;
        assert_eq!(w.monitor_rect(), normal.scaled(2));
    }

    #[test]
    fn mixed_child_moves_in_its_own_units() {
        // 「DPI_HOSTING_BEHAVIOR_MIXED」「SetWindowPos」：父窗口移动两个像素，子窗口只移动一点。
        let windows = Windows::new();
        let p = windows.add(Window { retina: true, mixed_host: true, ..plain() }).unwrap();
        let c = windows.add(Window { parent: p, style: WS_CHILD, ..plain() }).unwrap();
        windows.shift_descendants(p, 2, -8);
        assert_eq!(windows.with(c.into(), |w| (w.window.left, w.client.top)), Some((1, -4)));
    }

    pub(super) fn plain() -> Window {
        Window {
            class: 0xC000,
            procedure: 0x1000,
            takes_ansi: false,
            first: (0x1000, false),
            address: 0x1000,
            shown_ansi: false,
            both_versions: false,
            scroll_ansi: false,
            made_ansi: false,
            in_destroy: false,
            style: 0,
            ex_style: 0,
            window: Rect { left: 0, top: 0, right: 10, bottom: 10 },
            client: Rect { left: 0, top: 0, right: 10, bottom: 10 },
            parent: 0,
            owner: 0,
            instance: 0,
            menu: 0,
            desktop: 0,
            thread: 1,
            text: Vec::new(),
            update: crate::paint::Update::default(),
            background: 0,
            need_size: true,
            being_made: false,
            user_data: 0,
            extra: Vec::new(),
            normal: Rect::default(),
            minimized_from_max: None,
            restore_max: false,
            parked: false,
            min_position: (-1, -1),
            max_position: (-1, -1),
            message: false,
            dialog: 0,
            mdi_client: 0,
            last_popup: 0,
            kept: Kept::default(),
            activated: 0,
            joined: 0,
            fnid: 0,
            private: Vec::new(),
            props: Vec::new(),
            help_id: 0,
            layer: Default::default(),
            bare: false,
            glass: Default::default(),
            shape: None,
            parts: 0,
            affinity: 0,
            frame: Default::default(),
            scroll: None,
            dpi_context: 0,
            follows_process: false,
            mixed_host: false,
            retina: false,
            composition_rect: None,
            candidate_rect: None,
            tsf_rect: None,
            touch_flags: None,
            system_menu: 0,
            private_dc: None,
            flashing: false,
        }
    }

    /// 鼠标消息给谁（ADR 0271、0276）：看得见的顶层窗口的客户区里 Z 序最上面的，再往里找子窗口；看不见的、客户区外的不算，
    /// 父窗口外面的子窗口也不算
    #[test]
    fn the_client_under_a_point() {
        let windows = Windows::new();
        let at = |left, top| Rect { left, top, right: left + 100, bottom: top + 80 };
        let shown = |client| Window { style: WS_VISIBLE, client, ..plain() };
        let back = windows.add(shown(at(100, 100))).unwrap();
        let front = windows.add(shown(at(150, 120))).unwrap();
        let _hidden = windows.add(Window { client: at(0, 0), ..plain() }).unwrap();
        let _outside = windows.add(Window { parent: back, ..shown(at(0, 300)) }).unwrap();
        let small = |left, top| Rect { left, top, right: left + 20, bottom: top + 20 };
        let child =
            windows.add(Window { parent: back, style: WS_CHILD | WS_VISIBLE, ..shown(small(100, 100)) }).unwrap();
        let inner =
            windows.add(Window { parent: child, style: WS_CHILD | WS_VISIBLE, ..shown(small(110, 110)) }).unwrap();
        let _hidden_child = windows.add(Window { parent: back, style: WS_CHILD, ..shown(small(130, 100)) }).unwrap();
        assert_eq!(windows.client_at(105, 105).map(|(h, _)| h), Some(child));
        assert_eq!(windows.client_at(115, 115).map(|(h, c)| (h, c.left)), Some((inner, 110)));
        assert_eq!(windows.client_at(135, 105).map(|(h, _)| h), Some(back), "看不见的子窗口不算");
        assert_eq!(windows.client_at(160, 130).map(|(h, c)| (h, c.left)), Some((front, 150)), "后建的在上面");
        windows.bring_to_top(u64::from(back));
        assert_eq!(windows.client_at(160, 130).map(|(h, _)| h), Some(back), "摆到最上面的先");
        assert_eq!(windows.client_at(120, 100 + 80), None, "下边那一行不算");
        assert_eq!(windows.client_at(5, 5), None);
        assert_eq!(windows.client_at(5, 305), None);
        // 禁用的子窗口不算、落在父窗口上；禁用的顶层窗口照样找得到（真 Windows 的 `Window/enable_click_child`、`enable_click_top`）
        windows.with(u64::from(child), |w| w.style |= WS_DISABLED);
        assert_eq!(windows.client_at(105, 105).map(|(h, _)| h), Some(back));
        assert_eq!(windows.client_at(115, 115).map(|(h, _)| h), Some(back), "禁用的子窗口里面的也不算");
        windows.with(u64::from(back), |w| w.style |= WS_DISABLED);
        assert_eq!(windows.client_at(105, 105).map(|(h, _)| h), Some(back));
    }

    /// WindowFromPoint（ADR 0290）：看整个窗口矩形，标题栏上的也是这个窗口
    #[test]
    fn the_window_under_a_point() {
        let windows = Windows::new();
        let top = windows
            .add(Window {
                style: WS_VISIBLE,
                window: Rect { left: 92, top: 69, right: 508, bottom: 431 },
                client: Rect { left: 100, top: 100, right: 500, bottom: 423 },
                ..plain()
            })
            .unwrap();
        let area = Rect { left: 120, top: 120, right: 200, bottom: 160 };
        let child = windows
            .add(Window { parent: top, style: WS_CHILD | WS_VISIBLE, window: area, client: area, ..plain() })
            .unwrap();
        assert_eq!(windows.window_at(95, 80), Some(top), "标题栏上");
        assert_eq!(windows.client_at(95, 80), None);
        assert_eq!(windows.window_at(130, 130), Some(child));
        windows.with(u64::from(child), |w| w.style |= WS_DISABLED);
        assert_eq!(windows.window_at(130, 130), Some(top));
        assert_eq!(windows.window_at(600, 600), None);
    }

    #[test]
    fn handles_are_32_bit_and_avoid_the_special_small_values() {
        let windows = Windows::new();
        let a = windows.add(plain()).unwrap();
        let b = windows.add(plain()).unwrap();
        assert_ne!(a, b);
        for h in [a, b] {
            assert!(!matches!(h & 0xffff, 0 | 1 | 0xffff), "{h:#x}");
            assert_eq!(windows.full(u64::from(h)), Some(h));
        }
        // 64 位里高 32 位不算（文档：只有低 32 位有意义）
        assert_eq!(windows.full(0xffff_ffff_0000_0000 | u64::from(a)), Some(a));
        assert_eq!(windows.full(0), None);
        assert_eq!(windows.full(1), None);
    }

    #[test]
    fn event_low_word_only_sees_live_local_windows() -> Result<(), &'static str> {
        let windows = Windows::new();
        windows.claim_from(Box::new(|| Some(2)));
        let h = windows.add(Window { thread: 84, ..plain() }).ok_or("建窗")?;
        let low = h as u16;
        assert_eq!(windows.event_thread_from_low_word(low), Some(84));
        assert_eq!(windows.full(low.into()), None);
        assert_eq!(windows.handle_thread(low.into()), None);
        for missing in [0, 1, DESKTOP as u16, 0x20, low + 1, low + 2, u16::MAX] {
            assert_eq!(windows.event_thread_from_low_word(missing), None);
        }
        assert!(windows.remove(h.into()).is_some());
        assert_eq!(windows.event_thread_from_low_word(low), None);
        Ok(())
    }

    #[test]
    fn a_reused_slot_gets_a_new_handle() {
        let windows = Windows::new();
        let a = windows.add(plain()).unwrap();
        assert!(windows.remove(u64::from(a)).is_some());
        assert_eq!(windows.full(u64::from(a)), None);
        assert!(windows.remove(u64::from(a)).is_none());
        let b = windows.add(plain()).unwrap();
        assert_eq!(a & 0xffff, b & 0xffff, "同一格");
        assert_ne!(a, b);
        assert_eq!(windows.handle_thread(a.into()), None);
        assert_eq!(windows.handle_thread(u64::from(b) | (1 << 48)), Some((b, plain().thread)));
        assert_eq!(windows.full(u64::from(a)), None, "旧句柄碰不到新窗口");
    }

    #[test]
    fn the_overlapped_window_gets_the_client_area_windows_gave() {
        // 真 Windows 2022、2025：320×240 的 WS_OVERLAPPEDWINDOW 客户区 304×201
        let window = Rect { left: 100, top: 100, right: 420, bottom: 340 };
        let client = client_rect(WS_OVERLAPPEDWINDOW, 0, false, window);
        assert_eq!((client.width(), client.height()), (304, 201));
        assert_eq!((client.left, client.top), (108, 131));
    }

    /// edit/top.c 的 COMBOBOX_2 k0 f00040000，窗口宽 300，客户区第 5 版 288、第 6 版 284。
    #[test]
    fn classic_combo_drops_only_the_raised_edge() {
        let style = WS_DLGFRAME | WS_THICKFRAME;
        let window = Rect { left: 30, top: 40, right: 330, bottom: 79 };
        for (kind, edge, width) in [
            (FNID_COMBO, WS_EX_WINDOWEDGE, 288),
            (FNID_COMBO, WS_EX_STATICEDGE, 286),
            (FNID_CLOSED, WS_EX_WINDOWEDGE, 284),
        ] {
            let mut w = Window { style, ex_style: edge, window, ..plain() };
            assert!(w.note_kind(kind << 8 | 8));
            assert_eq!(w.finish_nc_create(), window);
            assert_eq!(w.default_client(false, window).width(), width);
            assert_eq!(w.ex_style, if kind == FNID_COMBO { edge & !WS_EX_WINDOWEDGE } else { edge });
            assert!(w.program_bytes(0, 8, true).is_none());
        }
    }

    #[test]
    fn borderless_windows_are_all_client() {
        let window = Rect { left: 5, top: 6, right: 50, bottom: 60 };
        assert_eq!(client_rect(WS_POPUP, 0, false, window), window);
        assert_eq!(client_rect(WS_CHILD, 0, false, window), window);
        // 太小的：空的客户区，不倒过来
        let tiny = Rect { left: 0, top: 0, right: 4, bottom: 4 };
        let client = client_rect(WS_OVERLAPPEDWINDOW, 0, false, tiny);
        assert_eq!((client.width(), client.height()), (0, 0));
    }

    /// 文档「AdjustWindowRectEx」（ADR 0259）：给想要的客户区，答窗口矩形，和 [`client_rect`] 正好反过来。
    /// 真 Windows 2022、2025：照它算出 320×240 客户区的 WS_OVERLAPPEDWINDOW 窗口，建出来客户区就是 320×240（小游戏题 `Game/window`）
    #[test]
    fn the_menu_bar_sits_under_the_caption_and_above_the_client() {
        let window = Rect { left: 120, top: 120, right: 520, bottom: 360 };
        let overlapped = 0x00CF_0000;
        let bar = menu_bar_rect(overlapped, 0, window, crate::menubar::ROW);
        assert_eq!((bar.left - window.left, bar.top - window.top, bar.width(), bar.height()), (8, 31, 384, 19));
        assert_eq!(client_rect(overlapped, 0, true, window).top - bar.bottom, 1);
        let inner = inner_rect(overlapped, 0, window);
        assert_eq!((inner.top, inner.bottom), (bar.top, window.bottom - 8));
        assert_eq!(inner_rect(WS_POPUP, 0, window), window, "没边框没标题栏的就是整个窗口");
    }

    /// 标题栏自己画的窗口：画面连客户区伸进去的那块一起盖住；平常的、最小化时客户区空了的照旧
    #[test]
    fn a_client_area_in_the_caption_is_part_of_the_picture() {
        let overlapped = 0x00CF_0000;
        let window = Rect { left: 100, top: 100, right: 500, bottom: 400 };
        let inner = inner_rect(overlapped, 0, window);
        let usual = client_rect(overlapped, 0, false, window);
        assert_eq!(canvas_rect(overlapped, 0, window, usual), inner);
        assert!(!own_caption(overlapped, 0, window, usual));
        // 顶上不留，左右下照旧（nccalc 题的 mode1）
        let own = Rect { top: 100, ..usual };
        assert_eq!(canvas_rect(overlapped, 0, window, own), Rect { top: 100, ..inner });
        assert!(own_caption(overlapped, 0, window, own));
        // 四边都不留；伸到窗口外面的不管
        assert_eq!(canvas_rect(overlapped, 0, window, window), window);
        let outside = Rect { left: 90, top: 80, right: 520, bottom: 410 };
        assert_eq!(canvas_rect(overlapped, 0, window, outside), window);
        // 客户区空的（最小化）：不当成自己画的
        let empty = Rect { left: 100, top: 100, right: 100, bottom: 100 };
        assert_eq!(canvas_rect(overlapped, 0, window, empty), inner);
        assert!(!own_caption(overlapped, 0, window, empty));
        // 本来就没有标题栏的
        assert!(!own_caption(WS_POPUP, 0, window, window));
    }

    #[test]
    fn window_rect_is_the_inverse_of_client_rect() {
        let client = Rect { left: 0, top: 0, right: 320, bottom: 240 };
        assert_eq!(
            window_rect(WS_OVERLAPPEDWINDOW, 0, false, client, 96),
            Rect { left: -8, top: -31, right: 328, bottom: 248 }
        );
        for (style, ex_style) in [
            (WS_OVERLAPPEDWINDOW, 0),
            (WS_POPUP, 0),
            (WS_CAPTION, 0),
            (WS_THICKFRAME, 0),
            (WS_BORDER, WS_EX_CLIENTEDGE),
            (WS_CAPTION, WS_EX_TOOLWINDOW | WS_EX_DLGMODALFRAME),
        ] {
            let window = window_rect(style, ex_style, false, client, 96);
            assert_eq!(client_rect(style, ex_style, false, window), client, "{style:#x} {ex_style:#x}");
        }
        // 有菜单的上边再加一行菜单（SM_CYMENU）；客户区照样让出这一行（`Window/menu_window`，ADR 0310）
        let with_menu = window_rect(WS_OVERLAPPEDWINDOW, 0, true, client, 96);
        let without = window_rect(WS_OVERLAPPEDWINDOW, 0, false, client, 96);
        assert_eq!(without.top - with_menu.top, system_metric(15, &Screen::FALLBACK));
        assert_eq!((with_menu.left, with_menu.right, with_menu.bottom), (without.left, without.right, without.bottom));
        assert_eq!(client_rect(WS_OVERLAPPEDWINDOW, 0, true, with_menu), client);
    }

    /// 新老程序的窗口框（ADR 0285）：真 Windows 的 Window/spi_subsystem（子系统 5.2）、spi_subsystem6（改成 6.0 的拷贝），
    /// 客户区 0,0,100,100 的 AdjustWindowRectEx 答的左、上
    #[test]
    fn frames_follow_the_subsystem_version() {
        /// 样式、扩展样式、有没有菜单、老程序答的左上、新程序答的左上
        type Case = (u32, u32, bool, (i32, i32), (i32, i32));
        #[rustfmt::skip]
        let cases: [Case; 14] = [
            (WS_OVERLAPPEDWINDOW, 0, false, (-8, -31), (-8, -31)),
            (WS_POPUP | WS_CAPTION, 0, false, (-3, -26), (-8, -31)),
            (WS_POPUP | WS_DLGFRAME, 0, false, (-3, -3), (-3, -3)),
            (WS_POPUP | WS_BORDER, 0, false, (-1, -1), (-1, -1)),
            (WS_POPUP | WS_THICKFRAME, 0, false, (-7, -7), (-7, -7)),
            (WS_POPUP | WS_CAPTION | WS_THICKFRAME, 0, false, (-8, -31), (-8, -31)),
            (WS_POPUP, WS_EX_DLGMODALFRAME, false, (-3, -3), (-3, -3)),
            (WS_POPUP | WS_CAPTION, WS_EX_TOOLWINDOW, false, (-3, -26), (-8, -31)),
            (WS_CHILD | WS_BORDER, 0, false, (-1, -1), (-1, -1)),
            (WS_CHILD | WS_DLGFRAME, 0, false, (-3, -3), (-3, -3)),
            (WS_POPUP | WS_BORDER, WS_EX_CLIENTEDGE, false, (-3, -3), (-3, -3)),
            (WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME, false, (-3, -26), (-8, -31)),
            (WS_POPUP, 0, false, (0, 0), (0, 0)),
            (WS_OVERLAPPEDWINDOW, 0, true, (-8, -51), (-8, -51)),
        ];
        for (style, ex_style, menu, old, new) in cases {
            for (is_new, want) in [(false, old), (true, new)] {
                let (x, y, caption) = frame_for(style, ex_style, is_new, 96);
                let bar = if menu { system_metric(15, &Screen::FALLBACK) } else { 0 };
                assert_eq!((-x, -y - caption - bar), want, "{style:#x} {ex_style:#x} 新程序 {is_new}");
            }
        }
        assert_eq!([metric_for(32, &Screen::FALLBACK, false), metric_for(92, &Screen::FALLBACK, false)], [8, 0]);
        assert_eq!([metric_for(32, &Screen::FALLBACK, true), metric_for(92, &Screen::FALLBACK, true)], [4, 4]);
    }

    /// Z 序（ADR 0273）：新建的在上面；挪到最上面答挪了没有，本来就在上面的不算；按线程、从上往下列顶层窗口；子窗口往上找到顶层的
    #[test]
    fn z_order_of_top_levels() {
        let windows = Windows::new();
        let a = windows.add(Window { thread: 1, ..plain() }).unwrap();
        let b = windows.add(Window { thread: 1, ..plain() }).unwrap();
        let c = windows.add(Window { thread: 2, ..plain() }).unwrap();
        let child = windows.add(Window { thread: 1, parent: b, ..plain() }).unwrap();
        assert_eq!(windows.top_levels(1), vec![b, a]);
        assert!(!windows.bring_to_top(u64::from(c)));
        assert!(windows.bring_to_top(u64::from(a)));
        assert!(!windows.bring_to_top(u64::from(a)));
        assert_eq!(windows.top_levels(1), vec![a, b]);
        assert_eq!(windows.top_levels(2), vec![c]);
        assert_eq!(windows.top_level(u64::from(child)), Some(b));
        assert_eq!(windows.top_level(u64::from(a)), Some(a));
        assert_eq!(windows.top_level(0x1234), None);
    }

    /// 文档「Managing Taskbar Buttons」「GetLastActivePopup」：弹窗也有按钮时只关一次，按弹窗自己的 Z 序。
    #[test]
    fn quit_uses_taskbar_buttons_and_the_active_popup() {
        let windows = Windows::new();
        let add = |owner, style, ex_style| windows.add(Window { owner, style, ex_style, ..plain() }).unwrap();
        let main = add(0, WS_VISIBLE | WS_DISABLED, 0);
        let middle = add(0, WS_VISIBLE, 0);
        let popup = add(main, WS_VISIBLE, 0);
        windows.note_activated(popup);
        add(0, 0, WS_EX_APPWINDOW);
        add(main, WS_VISIBLE, 0);
        add(0, WS_VISIBLE, WS_EX_TOOLWINDOW);
        let app = add(main, WS_VISIBLE, WS_EX_APPWINDOW | WS_EX_TOOLWINDOW);
        assert_eq!(windows.quit_windows(), [app, popup, middle]);
        windows.note_activated(app);
        assert_eq!(windows.quit_windows(), [app, middle]);
    }

    /// ADR 0324：共享桌面上，别的进程的主窗口、它替这边弹的窗口都不关。
    #[test]
    fn quit_stays_in_its_own_process() {
        let pair = Pair::new();
        let [here, there] = &pair.tables;
        let mine = pair.open(0, 0);
        let theirs = pair.open(1, 0);
        let popup = pair.open(1, mine);
        assert_eq!(here.quit_windows(), [mine]);
        here.with(mine.into(), |w| {
            w.style |= WS_DISABLED;
            w.last_popup = popup;
        });
        assert!(here.quit_windows().is_empty());
        assert!(here.has_quit_window(&[]));
        assert_eq!(there.quit_windows(), [theirs]);
        here.with(mine.into(), |w| w.style &= !WS_VISIBLE);
        assert!(!here.has_quit_window(&[]));
    }

    /// 真 Windows 的 `Window/bits_popup`（GetLastActivePopup）
    #[test]
    fn the_last_active_popup_is_kept_on_the_root_owner() {
        let windows = Windows::new();
        let owner = windows.add(plain()).unwrap();
        let one = windows.add(Window { owner, ..plain() }).unwrap();
        let two = windows.add(Window { owner: one, ..plain() }).unwrap();
        let last = |w: u32| windows.last_active_popup(u64::from(w));
        assert_eq!(last(owner), Some(owner), "还没激活过谁");
        windows.note_activated(one);
        assert_eq!((last(owner), last(one)), (Some(one), Some(one)));
        windows.note_activated(two);
        assert_eq!(
            (last(owner), last(one), last(two)),
            (Some(two), Some(one), Some(two)),
            "孙辈的也记在最上面的主人上"
        );
        windows.note_activated(owner);
        assert_eq!(last(owner), Some(owner));
        windows.note_activated(two);
        windows.remove(u64::from(two));
        assert_eq!(last(owner), Some(owner), "没了的不答");
        assert_eq!(windows.last_active_popup(0x7ffe_1234), None);
    }

    /// 真 Windows 的 `Window/bits_adjust_*`（AdjustWindowRectExForDpi，老程序）：100×100 的客户区从 (100, 100) 起
    #[test]
    fn frames_scale_with_the_dpi() {
        let client = Rect { left: 100, top: 100, right: 200, bottom: 200 };
        #[rustfmt::skip]
        let cases = [
            (WS_OVERLAPPEDWINDOW, 0, false, 120, (91, 62, 209)), (WS_OVERLAPPEDWINDOW, 0, true, 120, (91, 37, 209)),
            (WS_OVERLAPPEDWINDOW, 0, true, 144, (89, 25, 211)), (WS_OVERLAPPEDWINDOW, 0, true, 168, (88, 14, 212)),
            (WS_OVERLAPPEDWINDOW, 0, true, 192, (87, 3, 213)), (WS_CAPTION, 0, false, 192, (97, 52, 203)),
            (WS_BORDER, 0, true, 144, (99, 69, 201)), (WS_THICKFRAME, 0, false, 144, (90, 90, 210)),
            (WS_OVERLAPPEDWINDOW, WS_EX_CLIENTEDGE | WS_EX_TOOLWINDOW, true, 192, (85, 1, 215)),
        ];
        for (style, ex_style, menu, dpi, want) in cases {
            let r = window_rect_for(style, ex_style, menu, client, false, dpi);
            assert_eq!((r.left, r.top, r.right), want, "{style:#x} {ex_style:#x} {menu} {dpi}");
        }
    }

    /// 真 Windows 2025 的 `Window/out_nosend_*`：哪些不等那条线程就答成了
    #[test]
    fn placing_what_is_already_there_needs_no_waiting() {
        const BASE: u32 = SWP_NOSENDCHANGING | SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        let mut top = plain();
        (top.style, top.window) = (WS_VISIBLE, Rect { left: 20, top: 30, right: 120, bottom: 90 });
        let mut child = top.clone();
        child.style |= WS_CHILD;
        let hidden = Window { style: 0, ..top.clone() };
        let pos = |flags| WindowPos { hwnd: 1, after: 0, x: 20, y: 30, cx: 100, cy: 60, flags };
        let already = |w: &Window, flags: u32| pos(flags).already(w, (0, 0));
        assert!(already(&top, BASE) && already(&top, BASE & !SWP_NOACTIVATE) && already(&child, BASE));
        assert!(already(&top, BASE & !SWP_NOMOVE & !SWP_NOSIZE), "位置、大小给的就是现在的");
        assert!(already(&top, BASE | SWP_SHOWWINDOW) && already(&hidden, BASE | SWP_HIDEWINDOW));
        for flags in [BASE & !SWP_NOSENDCHANGING, BASE & !SWP_NOZORDER, BASE | SWP_FRAMECHANGED, BASE | SWP_HIDEWINDOW]
        {
            assert!(!already(&top, flags), "{flags:#x}");
        }
        assert!(!already(&hidden, BASE | SWP_SHOWWINDOW) && !already(&child, BASE & !SWP_NOACTIVATE));
        let place = BASE & !SWP_NOMOVE;
        assert!(!pos(place).already(&child, (5, 0)), "子窗口的位置从父窗口的客户区算");
        assert!(WindowPos { x: 15, ..pos(place) }.already(&child, (5, 0)));
        assert!(!WindowPos { cx: 101, ..pos(BASE & !SWP_NOSIZE) }.already(&top, (0, 0)));
        let plain_again = WindowPos { after: u64::from(HWND_NOTOPMOST), ..pos(BASE & !SWP_NOZORDER) };
        assert!(plain_again.already(&top, (0, 0)), "本来就不置顶");
        top.ex_style |= WS_EX_TOPMOST;
        assert!(!plain_again.already(&top, (0, 0)));
    }

    // Window/out_nosend_other、layout_defer_no_move：只有实际位置相同才免等。
    // 这里检查底座能否证明相同，不限定超出 LONG 的位置最后落在哪。
    #[test]
    fn child_position_compares_both_axes_without_overflow() {
        let flags = SWP_NOSENDCHANGING | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE;
        let mut child = plain();
        child.style = WS_CHILD;
        let xs = [i32::MIN, -1, 0, 1, i32::MAX];
        for origin in xs {
            for x in xs {
                for left in xs {
                    let same = i64::from(origin) + i64::from(x) == i64::from(left);
                    for vertical in [false, true] {
                        let point = |v| if vertical { (0, v) } else { (v, 0) };
                        let (x, y) = point(x);
                        (child.window.left, child.window.top) = point(left);
                        let pos = WindowPos { hwnd: 1, after: 0, x, y, cx: 0, cy: 0, flags };
                        assert_eq!(pos.already(&child, point(origin)), same, "{pos:?} {origin} {left}");
                        let fixed = WindowPos { flags: flags | SWP_NOMOVE, ..pos };
                        assert!(fixed.already(&child, point(origin)));
                    }
                }
            }
        }
    }

    /// 真 Windows 的 `Window/hide_flags`：五种窗口各显示、隐藏一次，WM_WINDOWPOSCHANGED 里多给的那一位
    #[test]
    fn extra_bit_when_shown_or_hidden() {
        let owner = 0x10020;
        let both = |owner, ex| (show_hide_extra(true, false, owner, ex), show_hide_extra(false, true, owner, ex));
        assert_eq!(both(0, 0), (SWP_SHOWN_EXTRA, SWP_HIDDEN_EXTRA), "普通的");
        assert_eq!(both(owner, 0), (SWP_SHOWN_EXTRA, 0), "有主人的");
        assert_eq!(both(0, WS_EX_TOOLWINDOW), (0, 0), "工具窗口");
        assert_eq!(both(owner, WS_EX_APPWINDOW), (SWP_SHOWN_EXTRA, SWP_HIDDEN_EXTRA), "有主人但 WS_EX_APPWINDOW");
        assert_eq!(both(0, WS_EX_TOOLWINDOW | WS_EX_APPWINDOW), (SWP_SHOWN_EXTRA, SWP_HIDDEN_EXTRA));
        assert_eq!(show_hide_extra(false, false, 0, 0), 0);
    }

    /// 列窗口、GetWindow（ADR 0286，真 Windows 的 `Window/enum_child`、`enum_thread`、`get_window`）：
    /// 顶层窗口后建的在上面，子窗口先建的在上面；子孙先序；消息窗口自己一层，不进桌面的列表
    #[test]
    fn listing_and_relatives_follow_windows() {
        let windows = Windows::new();
        let a = windows.add(plain()).unwrap();
        let b = windows.add(plain()).unwrap();
        let c1 = windows.add(Window { parent: a, style: WS_CHILD, ..plain() }).unwrap();
        let c2 = windows.add(Window { parent: a, style: WS_CHILD, ..plain() }).unwrap();
        let g = windows.add(Window { parent: c1, style: WS_CHILD, ..plain() }).unwrap();
        let o = windows.add(Window { owner: b, style: WS_POPUP, ..plain() }).unwrap();
        let m = windows.add(Window { message: true, ..plain() }).unwrap();
        let other = windows.add(Window { thread: 2, ..plain() }).unwrap();
        assert_eq!(windows.desktop_children(None), vec![other, o, b, a]);
        assert_eq!(windows.desktop_children(Some(1)), vec![o, b, a]);
        assert_eq!(windows.message_windows(0), vec![m]);
        assert_eq!(windows.top_levels(1), vec![o, b, a]);
        assert_eq!(windows.children(a), vec![c1, c2]);
        assert_eq!(windows.descendants(a, None), vec![c1, g, c2]);
        assert_eq!(windows.descendants(a, Some(2)), Vec::<u32>::new());
        assert_eq!(windows.siblings(u64::from(m)), vec![m]);
        let relative = |h: u32, r: u32| windows.relative(u64::from(h), r);
        assert_eq!(relative(a, GW_CHILD), Some(c1));
        assert_eq!(relative(c1, GW_HWNDFIRST), Some(c1));
        assert_eq!(relative(c1, GW_HWNDLAST), Some(c2));
        assert_eq!(relative(c1, GW_HWNDNEXT), Some(c2));
        assert_eq!(relative(c2, GW_HWNDNEXT), Some(0));
        assert_eq!(relative(c1, GW_HWNDPREV), Some(0));
        assert_eq!(relative(b, GW_HWNDNEXT), Some(a));
        assert_eq!(relative(o, GW_OWNER), Some(b));
        assert_eq!(relative(c1, GW_OWNER), Some(0));
        assert_eq!(relative(g, GW_CHILD), Some(0));
        assert_eq!(relative(m, GW_HWNDNEXT), Some(0));
        assert_eq!(relative(a, 99), None);
        assert_eq!(windows.relative(0xdead, GW_CHILD), None);
        // 四种挨着的和 `siblings` 排出来的一样，换了次序也是
        for lifted in [a, b, c1, c2] {
            let z = windows.slots.lock().unwrap().iter().map(|slot| slot.z).max().unwrap() + 1;
            let at = Windows::find(&windows.slots.lock().unwrap(), lifted.into()).unwrap();
            windows.slots.lock().unwrap()[at].z = z;
            for h in [a, b, o, c1, c2, g, m] {
                let list = windows.siblings(h.into());
                let i = list.iter().position(|&x| x == h).unwrap();
                let beside = [list[0], list[list.len() - 1], *list.get(i + 1).unwrap_or(&0)];
                assert_eq!([GW_HWNDFIRST, GW_HWNDLAST, GW_HWNDNEXT].map(|r| relative(h, r).unwrap()), beside);
                assert_eq!(relative(h, GW_HWNDPREV), Some(i.checked_sub(1).map_or(0, |i| list[i])));
            }
        }
    }

    /// 滚动条让出客户区（`Window/scroll_show_horz`：200×80 的两条都显示是 183×63）；AdjustWindowRectEx 不算滚动条（文档）
    #[test]
    fn scroll_bars_take_from_the_client_area() {
        let window = Rect { left: 0, top: 0, right: 200, bottom: 80 };
        let both = client_rect(WS_CHILD | WS_VSCROLL | WS_HSCROLL, 0, false, window);
        assert_eq!((both.width(), both.height()), (183, 63));
        let vertical = client_rect(WS_CHILD | WS_VSCROLL, 0, false, window);
        assert_eq!((vertical.width(), vertical.height()), (183, 80));
        assert_eq!(window_rect(WS_CHILD | WS_VSCROLL, 0, false, window, 96), window);
    }

    /// 让不出地方的滚动条：竖的要剩 17 宽，横的要比 17 高；不画，点还点得中，压着边框也先认它（`ScrollSmall/*`）
    #[test]
    fn a_bar_without_room_is_still_hit() {
        const V: u32 = WS_CHILD | WS_VSCROLL;
        const H: u32 = WS_CHILD | WS_HSCROLL;
        let at = |width, height| Rect { left: 0, top: 0, right: width, bottom: height };
        let fit = |style, width, height| bars_fit(style, 0, false, at(width, height));
        assert!(!fit(V | WS_THICKFRAME, 30, 60)[0] && fit(V | WS_THICKFRAME, 31, 60)[0]);
        assert!(!fit(V | WS_BORDER, 18, 60)[0] && fit(V | WS_BORDER, 19, 60)[0]);
        assert!(!fit(H, 60, 17)[1] && fit(H, 60, 18)[1]);
        // 从头到尾走一遍，答的和次数连着数
        let walk = |style, width, height, point: &dyn Fn(i32) -> (i32, i32), n: i32| {
            let (window, mut runs) = (at(width, height), Vec::<(i64, i32)>::new());
            let client = client_rect(style, 0, false, window);
            for i in 0..n {
                let (x, y) = point(i);
                let hit = bar_hit(style, &client, bars_fit(style, 0, false, window), x, y).unwrap_or(0);
                match runs.last_mut() {
                    Some((last, count)) if *last == hit => *count += 1,
                    _ => runs.push((hit, 1)),
                }
            }
            runs
        };
        let across = |y| move |x| (x, y);
        assert_eq!(walk(V | WS_THICKFRAME, 30, 60, &across(30), 30), [(0, 6), (7, 17), (0, 7)], "thick_v_30x60");
        assert_eq!(walk(H, 60, 16, &across(8), 60), [(6, 60)], "h_60x16");
        assert_eq!(walk(V | H, 100, 80, &across(8), 100), [(0, 83), (7, 17)], "vh_100x80");
        assert_eq!(walk(V | H, 100, 80, &across(72), 100), [(6, 83), (4, 17)], "不能拖大小的角答 HTGROWBOX");
        assert_eq!(walk(V | H | WS_THICKFRAME, 100, 80, &across(60), 100), [(0, 7), (6, 69), (17, 17), (0, 7)]);
        assert_eq!(walk(V | H, 14, 14, &across(7), 14), [(4, 14)], "两条都没地方的全是角");
        let caption = V | H | WS_CAPTION;
        assert_eq!(walk(caption, 17, 60, &across(30), 17), [(7, 3), (0, 14)], "caption_vh_17x60：客户区先认");
        assert_eq!(walk(caption, 17, 60, &across(54), 17), [(4, 14), (0, 3)]);
        assert_eq!(walk(caption, 60, 30, &across(26), 60), [(0, 3), (6, 37), (4, 17), (0, 3)]);
        assert_eq!(walk(caption, 60, 30, &across(27), 60), [(0, 3), (1, 55), (0, 2)]);
        assert_eq!(walk(caption, 100, 80, &across(77), 100), [(0, 3), (1, 95), (0, 2)]);
        assert_eq!(walk(WS_CHILD | WS_BORDER, 60, 30, &across(7), 60), [(0, 60)], "没有滚动条的");
    }

    /// 自带控件的字节和程序自己多要的分开放（真 Windows 的 `StaticImage/*`：类上写着 8 个，图标、字体各记一个句柄，
    /// 再做一个类多要 8 个的，自己放的还在）
    #[test]
    fn a_control_keeps_its_own_bytes_apart_from_the_programs() {
        let mut w = Window { extra: vec![0; 16], ..plain() };
        crate::long::write_extra(w.own_bytes(), 0, 8, 7);
        assert_eq!(crate::long::read_extra(&w.extra, 0, 8), 7, "没说要几个的：就是窗口多出来的字节");
        crate::long::write_extra(&mut w.extra, 8, 8, 0x5566_7788_1122_3344);
        assert!(w.note_kind(16) && w.note_kind(16) && !w.note_kind(8), "只记头一回的");
        assert_eq!(w.own_bytes().len(), 16);
        crate::long::write_extra(w.own_bytes(), 8, 8, 0x10025);
        assert_eq!(crate::long::read_extra(w.own_bytes(), 8, 8), 0x10025);
        assert_eq!(crate::long::read_extra(&w.extra, 8, 8), 0x5566_7788_1122_3344, "程序放的没动");
    }

    /// 自带控件自己的字节，程序写不进（真 Windows 的 `CtlBytes/*`）；照它再做的类多要的随便用
    #[test]
    fn a_program_cannot_reach_a_controls_own_bytes() {
        let control = |fnid: u16, extra: usize| {
            let mut w = Window { extra: vec![0; extra], ..plain() };
            assert!(w.note_kind(fnid));
            w
        };
        let reach = |w: &mut Window, at, size| [false, true].map(|write| w.program_bytes(at, size, write).is_some());
        let mut list = control(FNID_CLOSED << 8 | 8, 24);
        for (at, size) in [(0, 8), (0, 4), (0, 2), (4, 4), (6, 2), (6, 4)] {
            assert_eq!(reach(&mut list, at, size), [false, false], "{at} {size}");
        }
        assert_eq!(reach(&mut list, 8, 8), [true, true], "再做的类自己的");
        let mut edit = control(FNID_EDIT << 8 | 8, 8);
        crate::long::write_extra(edit.own_bytes(), 0, 8, 0x1_0000_0002);
        assert_eq!((reach(&mut edit, 0, 8), reach(&mut edit, 0, 4)), ([true, false], [true, false]));
        assert_eq!(crate::long::read_extra(edit.program_bytes(0, 8, false).unwrap(), 0, 8), 0x1_0000_0002);
        assert_eq!((reach(&mut edit, 0, 2), reach(&mut edit, 4, 4)), ([false, false], [false, false]));
        // 32 位的那一个指针 4 个字节；借给 8 个字节的读会读过头
        assert_eq!(reach(&mut control(FNID_EDIT << 8 | 4, 8), 0, 8), [false, false]);
        assert_eq!(reach(&mut control(FNID_EDIT << 8, 8), 0, 4), [false, false], "说要 0 个字节的");
        assert_eq!(reach(&mut control(FNID_BUTTON << 8, 8), 0, 2), [false, false]);
        let mut button = control(FNID_BUTTON << 8 | 20, 8);
        assert_eq!((reach(&mut button, 0, 2), reach(&mut button, 0, 4)), ([true, true], [false, false]));
        let mut bar = control(FNID_SCROLL_BAR << 8, 88);
        assert_eq!((reach(&mut bar, 72, 8), reach(&mut bar, 80, 8)), ([false, false], [true, true]));
        let mut mdi = control(FNID_MDI_CLIENT << 8, 16);
        assert_eq!((reach(&mut mdi, 0, 8), reach(&mut mdi, 0, 2)), ([true, false], [true, true]));
        assert_eq!(reach(&mut mdi, 8, 8), [false, false]);
        let mut own = Window { extra: vec![0; 8], ..plain() };
        assert_eq!(reach(&mut own, 0, 8), [true, true], "程序自己的类");
    }

    /// 真 Windows 2025 的 ctlbytes/MDIClient_long：64 位程序能写位置 0 的 LONG。
    /// 给底座自己的 MDI 信息和相邻字节放上标记，检查写入只落在程序的四个字节里。
    #[test]
    fn mdi_client_long_is_separate_from_the_controls_info() {
        use crate::long::{read_extra, write_extra};
        let mut w = Window { extra: vec![0x55; 16], mdi_client: 0x1_2345_6789, ..plain() };
        assert!(w.note_kind(FNID_MDI_CLIENT << 8));
        assert!(w.program_bytes(0, 8, true).is_none());
        let old = w.program_bytes(0, 4, true).map(|bytes| write_extra(bytes, 0, 4, 0xfedc_ba98));
        assert_eq!(old, Some(0x5555_5555));
        assert_eq!(w.program_bytes(0, 8, false).map(|bytes| read_extra(bytes, 0, 8)), Some(0x5555_5555_fedc_ba98));
        assert_eq!(&w.extra[4..], &[0x55; 12]);
        assert_eq!(w.mdi_client, 0x1_2345_6789);
    }

    /// 放不下的边框、滚动条不让（真 Windows 的 `ClientSmall/*`）：样式、扩展样式、窗口宽高、客户区（左、上、宽、高）
    #[test]
    fn a_window_too_small_for_its_bars_keeps_its_client_area() {
        const V: u32 = WS_CHILD | WS_VSCROLL;
        const H: u32 = WS_CHILD | WS_HSCROLL;
        const EDGE: u32 = WS_EX_CLIENTEDGE;
        let cases = [
            // 空的不让；竖的够 17 就让，横的要比 17 还多
            ((V, 0), (100, 0), (0, 0, 100, 0)),
            ((V, 0), (100, 1), (0, 0, 83, 1)),
            ((V, 0), (16, 100), (0, 0, 16, 100)),
            ((V, 0), (17, 100), (0, 0, 0, 100)),
            ((V | H, 0), (100, 17), (0, 0, 83, 17)),
            ((V | H, 0), (100, 18), (0, 0, 83, 1)),
            ((V | H, 0), (0, 100), (0, 0, 0, 100)),
            // 客户区边框两边都放得下才让；空不空看让它以前的
            ((WS_CHILD, EDGE), (3, 100), (0, 0, 3, 100)),
            ((WS_CHILD, EDGE), (4, 100), (2, 2, 0, 96)),
            ((WS_CHILD, EDGE), (100, 3), (0, 0, 100, 3)),
            ((V, EDGE), (100, 0), (0, 0, 100, 0)),
            ((V, EDGE), (100, 3), (0, 0, 83, 3)),
            ((V, EDGE), (100, 4), (2, 2, 79, 0)),
            ((V, EDGE), (20, 100), (2, 2, 16, 96)),
            ((V, EDGE), (21, 100), (2, 2, 0, 96)),
            // 别的边框总是让，让过头的当 0
            ((V | WS_BORDER, EDGE), (2, 100), (1, 1, 0, 98)),
            ((V | WS_BORDER, EDGE), (100, 5), (1, 1, 81, 3)),
            ((WS_OVERLAPPEDWINDOW | WS_VSCROLL | WS_HSCROLL, EDGE), (19, 100), (8, 31, 3, 44)),
            ((WS_OVERLAPPEDWINDOW | WS_VSCROLL | WS_HSCROLL, EDGE), (100, 39), (8, 31, 84, 0)),
            ((WS_OVERLAPPEDWINDOW | WS_VSCROLL | WS_HSCROLL, EDGE), (100, 40), (8, 31, 67, 1)),
        ];
        for ((style, ex_style), (wide, high), (left, top, width, height)) in cases {
            let window = Rect { left: 1000, top: 500, right: 1000 + wide, bottom: 500 + high };
            let client = client_rect(style, ex_style, false, window);
            assert_eq!(
                (client.left - 1000, client.top - 500, client.width(), client.height()),
                (left, top, width, height),
                "{style:#x} {ex_style:#x} {wide}×{high}"
            );
        }
    }

    /// 父窗口挪了：子孙的矩形（屏幕坐标）跟着挪，别的窗口不动（文档「Window Features」：子窗口的位置从父窗口客户区的左上角算）
    #[test]
    fn descendants_follow_a_moved_parent() {
        let windows = Windows::new();
        let at = |left, top| Rect { left, top, right: left + 10, bottom: top + 10 };
        let p = windows.add(Window { window: at(0, 0), client: at(1, 1), ..plain() }).unwrap();
        let c =
            windows.add(Window { parent: p, style: WS_CHILD, window: at(5, 5), client: at(5, 5), ..plain() }).unwrap();
        let g =
            windows.add(Window { parent: c, style: WS_CHILD, window: at(6, 6), client: at(7, 7), ..plain() }).unwrap();
        let other = windows.add(Window { window: at(5, 5), client: at(5, 5), ..plain() }).unwrap();
        windows.shift_descendants(p, 3, -2);
        let rects = |h: u32| windows.with(u64::from(h), |w| (w.window, w.client)).unwrap();
        assert_eq!(rects(c), (at(8, 3), at(8, 3)));
        assert_eq!(rects(g), (at(9, 4), at(10, 5)));
        assert_eq!(rects(p), (at(0, 0), at(1, 1)), "父窗口自己不在这里挪");
        assert_eq!(rects(other), (at(5, 5), at(5, 5)));
    }

    /// 换父窗口（文档「SetParent」）：答旧的父窗口；换给自己、自己的子孙不行；换到桌面是 0；换过去在新的兄弟里最上面
    #[test]
    fn a_window_changes_parent() {
        let windows = Windows::new();
        let p1 = windows.add(plain()).unwrap();
        let p2 = windows.add(plain()).unwrap();
        let first = windows.add(Window { parent: p2, style: WS_CHILD, ..plain() }).unwrap();
        let a = windows.add(Window { parent: p1, style: WS_CHILD, ..plain() }).unwrap();
        let c = windows.add(Window { parent: a, style: WS_CHILD, ..plain() }).unwrap();
        assert_eq!(windows.set_parent(u64::from(a), a), None, "自己");
        assert_eq!(windows.set_parent(u64::from(a), c), None, "自己的子窗口");
        assert_eq!(windows.set_parent(u64::from(a), p2), Some(p1));
        assert_eq!(windows.children(p2), vec![a, first]);
        assert_eq!(windows.children(p1), Vec::<u32>::new());
        assert_eq!(windows.set_parent(u64::from(a), 0), Some(p2));
        assert_eq!(windows.with(u64::from(a), |w| w.parent), Some(0));
        assert!(windows.desktop_children(None).contains(&a));
        assert_eq!(windows.set_parent(0xdead, p1), None);

        let view = windows.add(Window { message: true, style: WS_CHILD, ..plain() }).unwrap();
        assert_eq!(windows.set_parent(view.into(), p1), Some(0));
        assert_eq!(windows.with(view.into(), |w| w.message), Some(false));
        assert_eq!(windows.children(p1), vec![view]);
    }

    /// 攒起来一起摆（文档「BeginDeferWindowPos」「DeferWindowPos」「EndDeferWindowPos」）：句柄不是 0、各不相同；
    /// 攒的比说的多也行；拿走以后就没了
    #[test]
    fn deferred_positions_are_kept_until_taken() {
        let mut deferred = Deferred::default();
        let pos = |hwnd: u64| WindowPos { hwnd, after: 0, x: 1, y: 2, cx: 3, cy: 4, flags: SWP_NOZORDER };
        let d = deferred.begin(1);
        let e = deferred.begin(0);
        assert!(d != 0 && e != 0 && d != e);
        assert!(deferred.add(d, pos(0x20)));
        assert!(deferred.add(d, pos(0x22)));
        assert!(!deferred.add(0x1234, pos(0x20)));
        assert_eq!(
            deferred.take(d).map(|list| list.iter().map(|p| p.hwnd).collect::<Vec<_>>()),
            Some(vec![0x20, 0x22])
        );
        assert_eq!(deferred.take(d), None);
        assert!(!deferred.add(d, pos(0x20)));
        assert_eq!(deferred.take(e).map(|list| list.len()), Some(0));
    }

    // 微软「BeginDeferWindowPos」：分不出句柄要答 NULL。低 16 位只用奇数是底座自己的限制。
    #[test]
    fn full_deferred_table_preserves_the_other_batches() {
        let mut deferred = Deferred::default();
        let held: Vec<_> = (0..32768).map(|_| deferred.begin(0)).collect();
        let pos = WindowPos { hwnd: 0x20, after: 0, x: -5, y: 6, cx: 30, cy: 40, flags: SWP_NOZORDER };
        assert!(held.iter().all(|&h| h != 0));
        assert_eq!(deferred.open.len(), held.len());
        assert!(deferred.add(held[0], pos));
        assert_eq!(deferred.begin(1), 0);
        assert_eq!(deferred.begin(0), 0);
        // 只还末尾一份。绕回后要跳过前面所有仍有人用的号码。
        let last = held[held.len() - 1];
        assert_eq!(deferred.take(last), Some(vec![]));
        assert_eq!(deferred.begin(1), last);
        assert!(deferred.add(last, WindowPos { x: 99, ..pos }));
        assert_eq!(deferred.begin(0), 0);
        assert_eq!(deferred.take(last), Some(vec![WindowPos { x: 99, ..pos }]));
        assert_eq!(deferred.take(held[0]), Some(vec![pos]));
        for &h in &held[1..held.len() - 1] {
            assert_eq!(deferred.take(h), Some(vec![]));
        }
        assert!(deferred.open.is_empty());
    }

    /// 主人、父窗口在别的线程上的，输入跟着连：子窗口看父窗口，别的看主人，弹窗换进别的窗口里不算（真 Windows 2025 的
    /// `Window/out_link_owner`、`out_popup_in`）；换回来、换到同一条线程的断开
    #[test]
    fn input_follows_the_owner_or_the_parent() {
        let windows = Windows::new();
        let on = |thread| windows.add(Window { thread, ..plain() }).unwrap();
        let (mine, far) = (on(1), on(2));
        assert_eq!(windows.rejoin(mine), (0, 0), "没有主人");
        windows.with(u64::from(mine), |w| w.owner = far);
        assert_eq!((windows.rejoin(mine), windows.rejoin(mine)), ((0, 2), (2, 2)));
        windows.with(u64::from(mine), |w| (w.owner, w.parent) = (0, far));
        assert_eq!(windows.rejoin(mine), (2, 0), "弹窗换进去不算");
        windows.with(u64::from(mine), |w| w.style |= WS_CHILD);
        assert_eq!(windows.rejoin(mine), (0, 2));
        let same = on(1);
        windows.with(u64::from(mine), |w| w.parent = same);
        assert_eq!(windows.rejoin(mine), (2, 0), "自己线程的不用连");
        assert_eq!(windows.rejoin(0x1234), (0, 0), "窗口不在");
    }

    /// 停环境要的（ADR 0320 第 4 条）：问哪几条线程；看得见的有哪些，哪几条线程收起过看得见的、几回
    #[test]
    fn who_put_their_windows_away() {
        let windows = Windows::new();
        let told = std::sync::Arc::new(AtomicU64::new(0));
        let tell = std::sync::Arc::clone(&told);
        windows.on_first(Box::new(move || _ = tell.fetch_add(1, Ordering::Relaxed)));
        let away = || windows.on_screen().1.into_iter().collect::<Vec<_>>();
        let of = |thread: u64| Window { thread, ..plain() };
        let show = |hwnd: u32, on: bool| {
            windows.with(u64::from(hwnd), |w| w.style = if on { w.style | WS_VISIBLE } else { w.style & !WS_VISIBLE })
        };
        let remove = |hwnd: u32| windows.remove(u64::from(hwnd));
        // 只有消息窗口的线程没有可问的，显示、藏起来也不算有过窗口；子窗口也不算
        let com = windows.add(Window { message: true, ..of(4) }).unwrap();
        assert!(!windows.had_any() && told.load(Ordering::Relaxed) == 0);
        let hidden = windows.add(of(8)).unwrap();
        remove(windows.add(of(8)).unwrap());
        assert!(windows.had_any() && told.load(Ordering::Relaxed) == 1, "只说一声");
        let child = windows.add(Window { parent: hidden, style: WS_CHILD, ..of(12) }).unwrap();
        for hwnd in [com, child] {
            show(hwnd, true);
            show(hwnd, false);
        }
        assert_eq!((windows.top_level_threads(), windows.seen(), away()), (vec![8], vec![], vec![]));
        // 藏起来、又出来、关掉
        let main = windows.add(of(16)).unwrap();
        show(main, true);
        assert_eq!((away(), windows.any_seen()), (vec![], true));
        show(main, false);
        assert_eq!((away(), windows.any_seen()), (vec![(16, 1)], false));
        show(main, true);
        remove(main);
        assert_eq!((away(), windows.any_seen()), (vec![(16, 2)], false));
        // 两条线程都有：各记各的，还开着的那扇照样看得见
        let (first, second) = (windows.add(of(20)).unwrap(), windows.add(Window { dialog: 1, ..of(24) }).unwrap());
        show(first, true);
        show(second, true);
        let seen = |hwnd, thread, dialog| Seen { hwnd, thread, dialog };
        assert_eq!(windows.seen(), [seen(first, 20, false), seen(second, 24, true)]);
        remove(second);
        assert_eq!((windows.seen(), away()), (vec![seen(first, 20, false)], vec![(16, 2), (24, 1)]));
        // 线程没了，换看主线程，不算它自己收的；没收起过窗口的没了不相干
        windows.thread_gone(20, Some(2), false);
        assert_eq!(away(), [(16, 2), (24, 1)]);
        windows.thread_gone(24, Some(2), false);
        windows.thread_gone(16, Some(2), false);
        assert_eq!(away(), [(2, 0)]);
        windows.thread_gone(2, None, false);
        assert_eq!(away(), []);
        // 只有藏着的窗口、可是跟它说过「结束」的，一样换看主线程
        windows.thread_gone(8, Some(2), true);
        assert_eq!(away(), [(2, 0)]);
    }

    /// 别的线程不停地显示、藏起的时候读：不许读到「没有看得见的，也没有谁收起过」
    #[test]
    fn a_window_is_open_or_put_away() {
        let windows = Windows::new();
        let main = u64::from(windows.add(Window { thread: 16, style: WS_VISIBLE, ..plain() }).unwrap());
        std::thread::scope(|scope| {
            let flips = scope.spawn(|| {
                for _ in 0..100_000 {
                    windows.with(main, |w| w.style ^= WS_VISIBLE);
                }
            });
            // 上回看见它开着时收起过几回：现在没开着，一定又多收了
            let mut open_at = 0;
            while !flips.is_finished() {
                let (seen, away) = windows.on_screen();
                let times = away.get(&16).copied().unwrap_or_default();
                assert!(!seen.is_empty() || times > open_at, "{times}");
                open_at = if seen.is_empty() { open_at } else { times };
            }
        });
    }

    /// 销毁、隐藏时要的（ADR 0275）：子窗口、拥有的窗口按 Z 序从上往下；下一个活动窗口先给主人，
    /// 主人不合适（看不见、禁用）给 Z 序最上面的；自己、自己拥有的、WS_EX_NOACTIVATE 的、子窗口不算
    #[test]
    fn children_owned_and_next_active() {
        let windows = Windows::new();
        let shown = |style: u32| Window { style: style | WS_VISIBLE, ..plain() };
        let q = windows.add(shown(0)).unwrap();
        let p = windows.add(shown(0)).unwrap();
        let c1 = windows.add(Window { parent: p, ..shown(WS_CHILD) }).unwrap();
        let c2 = windows.add(Window { parent: p, ..shown(WS_CHILD) }).unwrap();
        let o = windows.add(Window { owner: p, ..shown(WS_POPUP) }).unwrap();
        let quiet = windows.add(Window { ex_style: WS_EX_NOACTIVATE, ..shown(0) }).unwrap();
        // 子窗口先建的在上面（真 Windows 的 `Window/enum_child`，ADR 0286）
        assert_eq!(windows.children(p), vec![c1, c2]);
        assert_eq!(windows.children(q), Vec::<u32>::new());
        assert_eq!(windows.children(0), Vec::<u32>::new());
        assert_eq!(windows.owned(p), vec![o]);
        assert_eq!(windows.owned(0), Vec::<u32>::new());
        let next = |gone: u32| windows.next_active(&windows.leaving(gone).unwrap(), &[], Fallback::Recent);
        // p 没了：o 是它拥有的不算，quiet 不激活，给 q
        assert_eq!(next(p), Some(q));
        // o 没了：先给主人 p，哪怕 q 在上面
        assert!(windows.bring_to_top(u64::from(q)));
        assert_eq!(next(o), Some(p));
        // 主人看不见了就给 Z 序最上面的
        windows.with(u64::from(p), |w| w.style &= !WS_VISIBLE);
        assert_eq!(next(o), Some(q));
        // 最小化着的不算
        windows.with(u64::from(q), |w| w.style |= WS_MINIMIZE);
        assert_eq!(next(o), None);
        windows.with(u64::from(q), |w| w.style &= !WS_MINIMIZE);
        // 禁用的也不算；一个也没有答 None
        windows.with(u64::from(q), |w| w.style |= WS_DISABLED);
        assert_eq!(next(o), None);
        assert_eq!(next(quiet), Some(o));
    }

    /// 真 Windows 2025 的 `Window/seam_next_*`、`thr_front_next*`：主人、上一个活动窗口先；藏了、最小化的给最上面的，销毁的给紧挨在下面的
    #[test]
    fn the_next_active_window_depends_on_how_the_last_one_went() {
        let windows = Windows::new();
        let new = |owner| windows.add(Window { style: WS_VISIBLE, owner, ..plain() }).unwrap();
        let [d, c, b, a] = [new(0), new(0), new(0), new(0)]; // 从上往下 a b c d
        let next =
            |gone, previous, fallback| windows.next_active(&windows.leaving(gone).unwrap(), &[previous, 0], fallback);
        use Fallback::*;
        // 都没激活过：Recent 也从最上面找
        assert_eq!([Recent, Top, Under].map(|f| next(b, 0, f)), [Some(a), Some(a), Some(c)]);
        assert_eq!(next(d, 0, Under), None, "它下面没有了");
        windows.note_activated(c);
        windows.note_activated(d);
        assert_eq!([Recent, Top, Under].map(|f| next(b, 0, f)), [Some(d), Some(a), Some(c)]);
        windows.note_activated(c);
        assert_eq!(next(b, 0, Recent), Some(c), "最近的先");
        assert_eq!([Recent, Top, Under].map(|f| next(b, d, f)), [Some(d); 3], "上一个活动窗口先");
        let popup = new(a);
        assert_eq!([Recent, Top, Under].map(|f| next(popup, d, f)), [Some(a); 3], "主人最先");
        // 它自己、看不见的上一个不算；藏起来了的照它原来的地方往下找
        assert_eq!(next(b, b, Top), Some(popup));
        windows.with(u64::from(d), |w| w.style &= !WS_VISIBLE);
        assert_eq!(next(b, d, Recent), Some(c));
        windows.with(u64::from(b), |w| w.style &= !WS_VISIBLE);
        assert_eq!(next(b, 0, Under), Some(c));
        // 几个上一个活动窗口：头一个合适的
        let two = |previous: &[u32]| windows.next_active(&windows.leaving(popup).unwrap(), previous, Top);
        windows.with(u64::from(a), |w| w.style |= WS_DISABLED);
        assert_eq!((two(&[c, b]), two(&[d, c]), two(&[0, a])), (Some(c), Some(c), Some(c)));
        assert_eq!(windows.leaving(0xdead), None);
    }

    /// 用户切回这个程序：给最近激活过的，不给浮在上面的；主人禁用着的给它的对话框；最小化着的、藏着的、从来不激活的不给
    #[test]
    fn coming_back_goes_to_the_window_used_last() {
        let windows = Windows::new();
        let new =
            |owner, ex_style| windows.add(Window { owner, ex_style, style: WS_POPUP | WS_VISIBLE, ..plain() }).unwrap();
        assert_eq!(windows.to_come_back(), None);
        let never = new(0, WS_EX_NOACTIVATE);
        assert_eq!(windows.to_come_back(), None);
        let (first, second) = (new(0, 0), new(0, 0));
        assert_eq!(windows.to_come_back(), Some(second), "都没激活过，最上面的");
        windows.note_activated(second);
        windows.note_activated(first);
        let tool = new(first, WS_EX_TOPMOST);
        let _never = new(0, WS_EX_NOACTIVATE | WS_EX_TOPMOST);
        assert_eq!(windows.to_come_back(), Some(first), "工具窗口在上面，可是没用过");
        let dialog = new(first, 0);
        let style = |hwnd: u32, on: u32, off: u32| {
            windows.with(u64::from(hwnd), |w| w.style = w.style & !off | on);
        };
        style(first, WS_DISABLED, 0);
        windows.note_activated(dialog);
        windows.note_activated(second);
        assert_eq!(windows.to_come_back(), Some(second));
        style(second, WS_MINIMIZE, 0);
        assert_eq!(windows.to_come_back(), Some(dialog));
        // 对话框比主人先激活过、别的窗口更晚：主人是最近的，给它的对话框
        windows.note_activated(tool);
        style(tool, WS_DISABLED, 0);
        style(dialog, 0, WS_VISIBLE);
        assert_eq!(windows.to_come_back(), None);
        style(dialog, WS_VISIBLE, 0);
        windows.with(u64::from(first), |w| (w.activated, w.last_popup) = (99, dialog));
        windows.with(u64::from(dialog), |w| w.activated = 0);
        // 开得了的那扇用得比对话框晚、比主人早，也还是对话框
        style(second, 0, WS_MINIMIZE);
        assert_eq!(windows.to_come_back(), Some(dialog));
        style(second, WS_MINIMIZE, 0);
        windows.note_activated(never);
        assert_eq!(windows.to_come_back(), Some(dialog), "从来不激活的，程序硬激活过也不给");
        windows.with(u64::from(dialog), |w| w.desktop = 7);
        assert_eq!(windows.to_come_back(), None);
    }

    /// 线程没了、窗口已经不在表里的（真 Windows 的 `Window/thr_front_left*`、`thr_front_next*`）：主人合适给主人，没有主人的给它原来的
    /// 地方下面那个；置顶的在哪都在不置顶的上面
    #[test]
    fn next_active_after_a_window_is_gone() {
        let windows = Windows::new();
        let shown = |owner: u32| Window { owner, style: WS_POPUP | WS_VISIBLE, ..plain() };
        let main = windows.add(shown(0)).unwrap();
        let other = windows.add(shown(0)).unwrap();
        let hwnd = windows.add(shown(main)).unwrap();
        let above = windows.add(shown(0)).unwrap();
        let gone = windows.leaving(hwnd).unwrap();
        windows.remove(u64::from(hwnd));
        let after = |owner, fallback| windows.next_active(&Left { owner, ..gone }, &[], fallback);
        use Fallback::*;
        assert_eq!([Recent, Top, Under].map(|f| after(main, f)), [Some(main); 3]);
        assert_eq!([Recent, Top, Under].map(|f| after(0, f)), [Some(above), Some(above), Some(other)]);
        windows.with(u64::from(main), |w| w.style |= WS_DISABLED);
        assert_eq!(after(main, Under), Some(other));
        windows.with(u64::from(other), |w| w.ex_style |= WS_EX_TOPMOST);
        assert_eq!(after(main, Under), None, "它到上面去了");
    }

    /// 画的时候问的：看得见、碰得着的子窗口，从上往下；只要某一个上面的
    #[test]
    fn near_children_come_from_the_top_down() {
        let windows = Windows::new();
        let at = |left| Rect { left, top: 0, right: left + 10, bottom: 10 };
        let p = windows.add(plain()).unwrap();
        let child = |left, style| {
            windows.add(Window { parent: p, style: WS_CHILD | style, window: at(left), ..plain() }).unwrap()
        };
        let a = child(0, WS_VISIBLE | WS_CLIPSIBLINGS);
        let _hidden = child(0, 0);
        let b = child(5, WS_VISIBLE);
        let c = child(8, WS_VISIBLE);
        let _far = child(10, WS_VISIBLE);
        let names = |over| windows.children_near(p, &at(0), over).iter().map(|n| n.hwnd).collect::<Vec<_>>();
        assert_eq!(names(None), [a, b, c], "先建的在上面，只挨着边的不算");
        assert_eq!((names(Some(c)), names(Some(a))), (vec![a, b], vec![]));
        assert_eq!(names(Some(0xdead)), []);
        assert_eq!(
            windows.children_near(p, &at(0), Some(b)),
            [Near { hwnd: a, window: at(0), shape: None, clips: true, see_through: false }]
        );
        assert_eq!(windows.children_near(0, &at(0), None), []);
    }

    /// 画的时候问的：每一层父窗口的客户区都裁到，每一层带 WS_CLIPSIBLINGS 的去掉上面的兄弟，不带的那一层不去
    /// （真 Windows 2025 的 `Window/thr_uncover_clip`、`thr_uncover_clip_plain`）
    #[test]
    fn covering_looks_at_every_level_at_once() {
        const LOOSE: u32 = WS_CHILD | WS_VISIBLE;
        const CLIPS: u32 = LOOSE | WS_CLIPSIBLINGS;
        let windows = Windows::new();
        let at = |left, top, right, bottom| Rect { left, top, right, bottom };
        let new = |parent, style, r| windows.add(Window { parent, style, window: r, client: r, ..plain() }).unwrap();
        let top = new(0, WS_POPUP | WS_VISIBLE, at(0, 0, 100, 100));
        let over_all = new(top, LOOSE, at(0, 0, 100, 20));
        let _hidden = new(top, WS_CHILD, at(0, 0, 100, 100));
        let middle = new(top, CLIPS, at(10, 10, 90, 120));
        let below = new(top, CLIPS, at(0, 0, 100, 100));
        let over_deep = new(middle, CLIPS, at(10, 10, 30, 90));
        let deep = new(middle, LOOSE, at(20, 0, 200, 200));
        let inside = new(deep, LOOSE, at(80, 50, 200, 60));
        let _outside = new(deep, LOOSE, at(95, 50, 200, 60));
        let sorted = |mut over: Vec<Rect>| {
            over.sort_unstable_by_key(|r| (r.left, r.top, r.right, r.bottom));
            over
        };
        let of = |hwnds: &[u32]| {
            sorted(hwnds.iter().map(|&hwnd| windows.with(u64::from(hwnd), |w| w.window).unwrap()).collect())
        };
        let look = |hwnd, near, children| {
            let Covering { left, over, .. } = windows.covering(hwnd, &near, children, false).unwrap();
            (left, sorted(over))
        };
        let whole = at(20, 0, 200, 200);
        // 自己不带 WS_CLIPSIBLINGS，不去 over_deep；中间那层带，去 over_all；裁到 middle、top 的客户区里
        assert_eq!(look(deep, whole, false), (at(20, 10, 90, 100), of(&[over_all])));
        assert_eq!(look(deep, whole, true), (at(20, 10, 90, 100), of(&[over_all, inside])));
        windows.with(u64::from(deep), |w| w.style = CLIPS);
        assert_eq!(look(deep, whole, false).1, of(&[over_all, over_deep]));
        assert_eq!(look(deep, at(20, 30, 40, 40), false), (at(20, 30, 40, 40), of(&[over_deep])), "碰不着的不算");
        windows.with(u64::from(middle), |w| w.style = LOOSE);
        assert_eq!(look(deep, whole, false).1, of(&[over_deep]));
        // 整个在外面的什么也不剩；顶层窗口只看子窗口
        let (left, over) = look(deep, at(150, 0, 200, 200), true);
        assert!(crate::paint::is_empty(&left) && over.is_empty());
        assert_eq!(look(top, at(0, 0, 100, 100), false), (at(0, 0, 100, 100), vec![]));
        assert_eq!(look(top, at(0, 0, 5, 5), true).1.len(), 2);
        assert_eq!(windows.covering(0xdead, &whole, true, false), None);
        // 伸到边框、滚动条底下的只算客户区里的那一截（`Edge/*`），有形状的也是
        let framed = new(0, WS_POPUP | WS_VISIBLE | WS_BORDER, at(200, 0, 300, 100));
        windows.with(u64::from(framed), |w| w.client = at(201, 1, 283, 99));
        let wide = new(framed, LOOSE, at(250, 20, 340, 40));
        assert_eq!(look(framed, at(200, 0, 300, 100), true).1, [at(250, 20, 283, 40)]);
        assert_eq!(look(framed, at(290, 0, 300, 100), true).1, []);
        let round = Region::rect(at(10, 5, 90, 20));
        windows.with(u64::from(wide), |w| w.shape = Some(std::sync::Arc::new(round)));
        let shaped = windows.covering(framed, &at(200, 0, 300, 100), true, false).unwrap().shaped;
        assert_eq!(shaped.iter().map(|n| n.extent()).collect::<Vec<_>>(), [Region::rect(at(260, 25, 283, 40))]);
        // 伸到客户区左边、上边外头的：形状是照窗口左上角算的，截掉一块以后还在屏幕上原来的地方
        windows.with(u64::from(wide), |w| w.window = at(190, -10, 280, 10));
        let shaped = windows.covering(framed, &at(200, 0, 300, 100), true, false).unwrap().shaped;
        assert_eq!(shaped.iter().map(|n| n.extent()).collect::<Vec<_>>(), [Region::rect(at(201, 1, 280, 10))]);
        // 换父窗口、没了，跟着变；格子给了新窗口，以前那个窗口的子窗口不算新窗口的
        assert_eq!(windows.set_parent(u64::from(over_deep), top), Some(middle));
        assert_eq!(look(deep, whole, false).1, vec![]);
        let middle_seen = at(10, 10, 90, 100);
        assert_eq!(look(top, at(0, 30, 100, 40), true).1, [at(0, 0, 100, 100), at(10, 10, 30, 90), middle_seen]);
        windows.remove(u64::from(over_deep)).unwrap();
        assert_eq!(new(middle, LOOSE, at(0, 0, 200, 200)) & 0xffff, over_deep & 0xffff, "用的是它空出来的格子");
        assert_eq!(look(top, at(0, 30, 100, 40), true).1, [at(0, 0, 100, 100), middle_seen]);
        assert!(windows.full(below.into()).is_some());
        windows.remove(u64::from(deep)).unwrap();
        let again = new(top, LOOSE, at(0, 0, 200, 200));
        assert_eq!(again & 0xffff, deep & 0xffff);
        assert_eq!(look(again, at(80, 50, 90, 60), true).1, vec![]);
    }

    /// 形状（SetWindowRgn）：外面的点不到、画不到，里头的子窗口也一样
    #[test]
    fn shapes_cut_what_is_hit_and_painted() {
        let windows = Windows::new();
        let at = |left, top, right, bottom| Rect { left, top, right, bottom };
        let new = |parent, style, r| windows.add(Window { parent, style, window: r, client: r, ..plain() }).unwrap();
        let below = new(0, WS_POPUP | WS_VISIBLE, at(0, 0, 300, 300));
        let top = new(0, WS_POPUP | WS_VISIBLE, at(100, 100, 300, 250));
        let kid = new(top, WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, at(140, 130, 220, 190));
        let shape = |hwnd: u32, r| {
            let shape = Some(std::sync::Arc::new(Region::rect(r)));
            windows.with(u64::from(hwnd), |w| w.shape = shape);
        };
        // `Shape/parent`：顶层窗口只剩左上 100×70，子窗口露在外面的点不到
        shape(top, at(0, 0, 100, 70));
        assert_eq!(windows.window_at(150, 140), Some(kid));
        assert_eq!(windows.window_at(210, 140), Some(below));
        let covering = windows.covering(kid, &at(140, 130, 220, 190), false, false).unwrap();
        assert_eq!(covering.inside, [Region::rect(at(100, 100, 200, 170))]);
        // 子窗口自己的：落在父窗口上；从窗口左上角算，两层都裁
        shape(kid, at(10, 10, 30, 30));
        assert_eq!(windows.window_at(141, 131), Some(top));
        assert_eq!(windows.window_at(155, 145), Some(kid));
        assert_eq!(windows.client_at(141, 131), Some((top, at(100, 100, 300, 250))));
        let covering = windows.covering(kid, &at(140, 130, 220, 190), false, false).unwrap();
        assert_eq!(covering.inside, [Region::rect(at(150, 140, 170, 160)), Region::rect(at(100, 100, 200, 170))]);
        // 盖着父窗口的只有形状那块
        let covering = windows.covering(top, &at(100, 100, 300, 250), true, false).unwrap();
        assert_eq!(covering.over, []);
        assert_eq!(covering.shaped[0].extent().rects(), [at(150, 140, 170, 160)]);
        assert_eq!(
            windows.with(u64::from(top), |w| (w.draws_frame(), w.canvas())),
            Some((true, at(100, 100, 300, 250)))
        );
    }

    /// 没有底图的（barewin.cpp）：GDI 一点也画不上，里头的也是；不挡着父窗口和兄弟；合成的内容照样看得见
    #[test]
    fn unpainted_windows_cover_nothing() {
        use crate::layered::{Layer, LWA_ALPHA};
        const BOTH: u32 = WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP;
        for (child, ex, want) in [
            (true, 0, false),
            (true, WS_EX_NOREDIRECTIONBITMAP, false),
            (true, WS_EX_LAYERED, false),
            (true, BOTH, true),
            (false, WS_EX_NOREDIRECTIONBITMAP, true),
            (false, BOTH, true),
            (false, WS_EX_LAYERED, false),
        ] {
            assert_eq!(bare(child, ex), want, "{child} {ex:x}");
        }
        let windows = Windows::new();
        let at = |left, top, right, bottom| Rect { left, top, right, bottom };
        let new = |parent, ex_style, r| {
            let style = WS_VISIBLE | WS_CLIPSIBLINGS | if parent == 0 { WS_POPUP } else { WS_CHILD };
            let layer = Layer::created(ex_style & WS_EX_LAYERED != 0);
            let bare = bare(parent != 0, ex_style);
            let window = Window { parent, style, ex_style, layer, bare, window: r, client: r, ..plain() };
            windows.add(window).unwrap()
        };
        let whole = at(0, 0, 200, 100);
        let top = new(0, 0, whole);
        let it = new(top, BOTH, at(20, 20, 80, 80));
        let low = new(top, 0, at(40, 20, 140, 80));
        let deep = new(it, 0, at(30, 30, 50, 50));
        let half = Layer::created(true).set(0, 128, LWA_ALPHA).unwrap();
        let over = |hwnd, drawn| windows.covering(hwnd, &whole, true, drawn).unwrap().over;
        let left = |hwnd, drawn| windows.covering(hwnd, &whole, false, drawn).unwrap().left;
        let look = |hwnd: u32| windows.with(hwnd.into(), |w| w.unpainted()).unwrap();
        // 说过怎么透明的也一样：没有底图就是没有
        for layer in [Layer::created(true), half] {
            windows.with(it.into(), |w| w.layer = layer);
            assert_eq!((look(it), look(deep)), (true, false));
            for drawn in [false, true] {
                assert_eq!(over(low, drawn), [], "{drawn}");
                assert_eq!(over(top, drawn), [at(40, 20, 140, 80)], "{drawn}");
            }
            for (hwnd, seen) in [(it, whole), (deep, at(20, 20, 80, 80))] {
                assert_eq!((left(hwnd, false), left(hwnd, true)), (Rect::default(), seen));
            }
            assert_eq!(left(low, false), whole);
        }
        // 只分层的，说过以后就画得上了；去掉分层的子窗口又画在顶层窗口那张上，顶层窗口不是
        let change = |hwnd: u32, bare, layer| windows.with(hwnd.into(), |w| (w.bare, w.layer) = (bare, layer)).unwrap();
        change(it, false, half);
        assert_eq!((look(it), over(low, false)), (false, vec![at(20, 20, 80, 80)]));
        change(it, true, Layer::created(false));
        change(top, true, Layer::created(false));
        assert_eq!((look(it), look(top), left(low, false), left(low, true)), (false, true, Rect::default(), whole));
        // 照画的先后：兄弟从下往上，里头的画完了再画盖在上面的那一层
        let order = [(top, true), (low, true), (low, false), (it, true), (deep, true), (deep, false)];
        assert_eq!(windows.painted_order(top), [&order[..], &[(it, false), (top, false)]].concat());
    }

    /// 能拖大小的窗口宽高照 MINMAXINFO 夹住：最小在最大后面算，不会是负的
    #[test]
    fn sizes_stay_within_min_max_info() {
        let info = [0, 0, 0, 0, 0, 0, 136, 39, 1940, 1100];
        assert_eq!(within(&info, 200, 150), (200, 150));
        assert_eq!(within(&info, 1, 5000), (136, 1100));
        assert_eq!(within(&[0; 10], 200, 150), (0, 0));
        assert_eq!(within(&[0, 0, 0, 0, 0, 0, 300, -5, 200, -9], 250, 250), (300, 0));
    }

    /// 真 Windows 的 twenty/defshow.c
    #[test]
    fn y_says_how_to_show() {
        const OVERLAPPED: u32 = 0x10cf_0000;
        let way = |x, y| show_at_creation(OVERLAPPED, x, y);
        for (y, command) in [
            (0, 0),
            (3, 3),
            (7, 7),
            (9, 9),
            (10, 10),
            (11, 0),
            (50, 0),
            (-1, 0),
            (0x10005, 5),
            (USE_DEFAULT, 5),
            (0x8000, 5),
        ] {
            assert_eq!(way(USE_DEFAULT, y), command, "{y}");
            assert_eq!(way(0x8000, y), command, "{y}");
            assert_eq!(way(10, y), SW_SHOW, "{y}");
        }
        for kind in [WS_POPUP, WS_CHILD] {
            assert_eq!(show_at_creation(kind | WS_VISIBLE, USE_DEFAULT, 0), SW_SHOW);
        }
    }
}
