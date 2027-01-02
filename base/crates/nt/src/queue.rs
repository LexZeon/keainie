// SPDX-License-Identifier: LGPL-2.1-or-later
//! 每条线程的消息队列里投递的那一半（ADR 0240）：PostMessage 放进来，PeekMessage、GetMessage 照过滤条件取。
//! 依据是文档「PostMessageW」「PeekMessageW」「GetMessageW」「PostQuitMessage」「GetQueueStatus」，
//! 和真 Windows 2022、2025 答的窗口题 `Window/peek_keep`、`Window/range_*`、`Window/queue_quit`。
//!
//! - 投递的照先来后到取；给了消息号范围的，只取范围里的，范围外的留着不动（`range_peek`：先投低、高、中，取中到高先得高）；
//!   范围两头都是 0 是全要。
//! - 给了窗口的取它和它的各级子窗口的（文档「IsChild」）；不给（0）取这条线程所有的，连窗口是 0 的线程消息；给 -1 只取窗口是 0 的。
//! - WM_QUIT 不在队列里排：PostQuitMessage 只记一笔，投递的都取完了（照过滤条件没有可取的）才给，
//!   而且不管给的消息号范围（文档「GetMessageW」：无论 wMsgFilterMin、wMsgFilterMax 是几都取得到 WM_QUIT）。
//! - PM_NOREMOVE 取了也留着，再取还是它（`peek_keep`）。
//!
//! - 输入（按键、鼠标，ADR 0271，[`crate::input`]）另排一队，投递的都取不到了才取（文档「About Messages and Message Queues」：
//!   先同步发来的、再投递的、再输入的），取走按键、鼠标按键时更新这条线程看到的键（GetKeyState）；WM_QUIT 在输入前面
//!   （真 Windows 2025 的 `Window/tn_source_quit`）。
//!
//! - 计时器（ADR 0273，文档「SetTimer」「KillTimer」「WM_TIMER」）：不在队列里排，到点只记一笔（QS_TIMER），
//!   别的都取不到了才在取的那一刻生成 WM_TIMER；不取就只有一条，取走以后下次从取走那一刻算起。
//!   PM_NOREMOVE 看到的那一条变成一条投递的、计时器同样重新算（真 Windows 2022、2025：撤掉计时器以后它还取得到，
//!   `Window/timer_noremove_kill`；后投的排在它后面，`timer_noremove_order`；文档「KillTimer」：已经在队列里的 WM_TIMER 不拿走）。
//!   时间由调的一方给（[`Queue::tick`]）。
//!
//! WM_PAINT 不排队：要画的窗口记在 [`Queue::set_paint`]，投递的、输入、WM_QUIT 都没有时才生成，取走了也还在，画完（ValidateRect、
//! BeginPaint）才没有（文档「WM_PAINT」，ADR 0277）。同步发来的消息（别的线程 SendMessage）还没做，以后接在这里。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::desk::{again_since, Desk};
use crate::input::{KeyBits, Keys, Origin, QS_KEY, QS_MOUSEBUTTON, QS_MOUSEMOVE, QS_RAWINPUT, VK_PACKET};
use crate::letter::{Act, Letter};
use crate::window::WindowPos;

/// 微软 PostMessageW、PostThreadMessageW 和 System Error Codes (1700-3999)。
pub const ERROR_NOT_ENOUGH_QUOTA: u32 = 1816;
pub const DEFAULT_POST_LIMIT: usize = 10_000;
/// 文档「WM_QUIT」
pub const WM_QUIT: u32 = 0x0012;
/// 文档「GetQueueStatus」：队列里有投递的消息
pub const QS_POSTMESSAGE: u32 = 0x0008;
/// 文档「PeekMessageW」的 wRemoveMsg
pub const PM_REMOVE: u32 = 0x0001;
/// 文档「WM_TIMER」
pub const WM_TIMER: u32 = 0x0113;
/// 文档「GetQueueStatus」：有到点的计时器
pub const QS_TIMER: u32 = 0x0010;
/// 文档「GetQueueStatus」：有要画的窗口
pub const QS_PAINT: u32 = 0x0020;
pub const QS_SENDMESSAGE: u32 = 0x0040;
/// 快捷键：WM_HOTKEY 也算投递的（真 Windows 2025 的 `Window/hk_match`：问到 0x88）
pub const QS_HOTKEY: u32 = 0x0080;
/// 投递的消息，和 QS_POSTMESSAGE 一起有（文档「GetQueueStatus」）
pub const QS_ALLPOSTMESSAGE: u32 = 0x0100;

/// 文档「WM_PAINT」
pub const WM_PAINT: u32 = 0x000F;
/// 文档「SetTimer」：间隔比这短的按这个算
pub const USER_TIMER_MINIMUM: u32 = 0x0000_000A;
/// 文档「SetTimer」：间隔比这长的按这个算
pub const USER_TIMER_MAXIMUM: u32 = 0x7FFF_FFFF;

/// 此刻（[`Queue::tick`]）：计时器到没到点、生成的 WM_TIMER 里的时间和光标
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Now {
    /// 只往前走的时间，100 纳秒为单位
    pub at: u64,
    /// 此刻的 GetTickCount（MSG 的 time）
    pub tick: u32,
    /// 此刻光标在屏幕上的位置（MSG 的 pt）
    pub pt: (i32, i32),
}

/// NSTextInputClient 提交的一个替换范围。两个端点都是 UTF-16 单位。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    pub hwnd: u32,
    pub start: usize,
    pub end: usize,
    pub before: Vec<u16>,
    pub text: Vec<u16>,
}

/// 系统给这条线程的事（文档「About Messages and Message Queues」里的 system internal events）：别的线程换了前台，
/// 这条线程要在自己身上激活、失去激活（发 WM_ACTIVATEAPP、WM_ACTIVATE 这些，窗口过程要在自己的线程上调）。
/// 取消息时先做（PeekMessage、GetMessage），不交给程序（ADR 0273）
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// ADR 0338：排在投递的布局请求后面，取下一条消息时才按接受或拒绝的结果解释随后来的键。
    LayoutReady(u64),
    Edit(Replacement),
    Ime(crate::imc::Stroke),
    Appearance(u32),
    /// 光标去了另一条线程或离开了本程序，原窗口线程撤掉按钮高亮。
    LeaveCaption(u32),
    /// 鼠标当指针给的，光标去了另一条线程或离开了本程序：告诉原来那个窗口（[`crate::pointer`]）
    LeavePointer(u32),
    /// ADR 0339、0353：Mac 的内容区（半点），没有矩形的是屏幕配置变了。
    Screen(u32, Option<crate::metrics::Rect>),
    /// 工作区变了（程序坞、停靠的条）：最大化着的重新摆
    Room(u32),
    Choose(u32),
    /// 文档「RegisterDragDrop」：在登记窗口的线程取消息时问拖放目标。只排编号，过时的不用做。
    Drag(u64),
    /// 文档「WM_DROPFILES」：跨进程和访达一样，到收件线程才建全局内存句柄。
    DropFiles {
        hwnd: u32,
        data: Vec<u8>,
    },
    /// 激活这条线程的顶层窗口 `hwnd`；原来的前台窗口是 `from` 那条线程的（WM_ACTIVATEAPP 的 lParam，不知道是 0）
    Activate {
        hwnd: u32,
        from: u64,
    },
    /// 前台换到 `to` 那条线程去了：这条线程失去激活
    Deactivate {
        to: u64,
    },
    /// 结束会话（ADR 0279，[`crate::session`]）：`ending` 是 None 时问这条线程的顶层窗口 WM_QUERYENDSESSION，
    /// 是 Some 时给问过的窗口发 WM_ENDSESSION(结束不结束)；`flags` 是 lParam，`step` 是哪一步的（过时的不做）
    EndSession {
        step: u64,
        ending: Option<bool>,
        flags: u32,
    },
    /// 别的线程发给这条线程的窗口的消息（[`crate::letter`]）
    Sent(Arc<Letter>),
    /// 这条线程用 SendMessageCallback 发出去的有答了：调回调
    Replied {
        callback: u64,
        hwnd: u32,
        message: u32,
        data: u64,
        result: i64,
    },
    /// 别的线程要摆这条线程的窗口、不等（SetWindowPos 的 SWP_ASYNCWINDOWPOS）
    Place(WindowPos),
    /// 别的线程要显示、隐藏这条线程的窗口、不等（ShowWindowAsync）
    Show {
        hwnd: u32,
        command: u32,
    },
    /// 真 Windows 的 Window/state_normal_11：同线程强制最小化，取消息时才摆。
    ForceMinimize(u32),
    /// 这条线程的顶层窗口换了样式，照新样式重算边框（SetWindowLong 说完就回去了，过后才算）。`quiet` 见 Placing
    Reframe {
        hwnd: u32,
        quiet: bool,
    },
    /// 这条线程装的窗口事件钩子 `hook` 要听的一件事（[`crate::win_event`]）
    Happened {
        hook: u32,
        what: crate::win_event::Happened,
    },
}

/// 一条线程攒着没送的窗口事件最多几件：不取消息的线程别让它一直攒（文档「PostMessage」：投递的消息一条线程最多攒 10000 条）
const MOST_HAPPENED: usize = DEFAULT_POST_LIMIT;

impl Event {
    /// ADR 0355：第二遍要收走的子窗口和它原来的父窗口，均用完整句柄。
    fn finishing_child(&self) -> Option<(u32, u32)> {
        let Event::Sent(letter) = self else { return None };
        let Some(Act::DestroyChild { parent, non_client: true }) = letter.act else { return None };
        Some((letter.hwnd, parent))
    }

    /// 是别的线程发来的（文档「About Messages and Message Queues」的 nonqueued messages）：最先做，GetQueueStatus 看得见
    /// QS_SENDMESSAGE。换前台、不等的挪窗口和显示不是：投递的取完了才做，GetQueueStatus 看不见，但 MsgWaitForMultipleObjects
    /// 等 QS_SENDMESSAGE 的一样叫醒（真 Windows 2025，tools/ask-windows 问的；`Window/xsend_late`）
    fn sent(&self) -> bool {
        matches!(
            self,
            Event::Choose(_)
                | Event::Appearance(_)
                | Event::LeaveCaption(_)
                | Event::LeavePointer(_)
                | Event::Screen(..)
                | Event::Room(_)
                | Event::Edit(_)
                | Event::Ime(_)
                | Event::Drag(_)
                | Event::DropFiles { .. }
                | Event::Sent(_)
                | Event::Replied { .. }
                | Event::EndSession { .. }
        )
    }
    /// 是窗口事件：和别的线程发来的一样，GetQueueStatus、MsgWaitForMultipleObjects 看得见 QS_SENDMESSAGE，可是投递的取完了才做，
    /// 只看几种消息的 PeekMessage 也不做（真 Windows 2025 的 `Events/when`）
    fn is_happened(&self) -> bool {
        matches!(self, Event::Happened { .. })
    }
    /// 是换前台
    fn is_front(&self) -> bool {
        matches!(self, Event::Activate { .. } | Event::Deactivate { .. })
    }
}

/// 微软 SetTimer、KillTimer：空窗口新建要给独立的非零号，撤掉的号能重用。
/// ADR 0273 先从 0x7fff 降到 1，随后从 0x8000 递增，限系统调用能原样答的 32 位。
/// 位次照发号顺序排，first 之前的字一定已满。窗口计时器不占位。
#[derive(Debug, Default)]
struct ThreadTimerIds {
    used: Vec<u64>,
    first: usize,
}

impl ThreadTimerIds {
    const TOP: usize = 0x7fff;

    fn claim(&mut self) -> Option<u64> {
        while self.used.get(self.first) == Some(&u64::MAX) {
            self.first += 1;
        }
        if self.first == self.used.len() {
            self.used.try_reserve(1).ok()?;
            self.used.push(0);
        }
        let word = self.used.get_mut(self.first)?;
        let bit = word.trailing_ones() as usize;
        let slot = self.first * 64 + bit;
        let id = if slot < Self::TOP { Self::TOP - slot } else { slot.checked_add(1)? };
        let id = u32::try_from(id).ok()?;
        *word |= 1 << bit;
        Some(u64::from(id))
    }

    // 只交回刚从队列里撤掉的线程计时器，不能靠 KillTimer 的入参直接清位。
    fn release(&mut self, id: u64) {
        let id = id as usize;
        let slot = if id <= Self::TOP { Self::TOP - id } else { id - 1 };
        if let Some(word) = self.used.get_mut(slot / 64) {
            *word &= !(1 << (slot % 64));
            self.first = self.first.min(slot / 64);
        }
    }
}

/// 一个计时器（文档「SetTimer」）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Timer {
    /// 窗口（完整句柄），线程计时器是 0
    hwnd: u32,
    id: u64,
    /// 间隔，100 纳秒为单位
    rate: u64,
    /// 回调（WM_TIMER 的 lParam），没给是 0
    callback: u64,
    /// 下次到点的时刻
    due: u64,
}

impl Timer {
    fn message(&self, now: Now) -> Message {
        Message {
            hwnd: self.hwnd,
            message: WM_TIMER,
            wparam: self.id,
            lparam: self.callback,
            time: now.tick,
            pt: now.pt,
        }
    }
}

/// 取消息、等消息的时候看不看输入：没响应（文档「IsHungAppWindow」「SendMessageTimeoutW」）照这个算。真 Windows 2025 一样样问的
/// （tools/ask-windows，问了四十几种；收在 `Window/thr_hung_*` 里的是常见的几种）
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// 键盘、鼠标、原始输入里看得到一样：睡着等的不算没响应
    some: bool,
    /// 不挑窗口，键盘、鼠标都看：IsHungAppWindow 只认这个
    all: bool,
    /// 还等着别的东西（MsgWaitForMultipleObjects 给了句柄）
    more: bool,
    /// 别的线程发来的消息一到就醒：取消息的都是，MsgWaitForMultipleObjects 要有 QS_SENDMESSAGE（[`Queue::silent`]）
    letters: bool,
}

impl Look {
    /// 什么都看
    pub const ALL: Look = Look { some: true, all: true, more: false, letters: true };

    /// MsgWaitForMultipleObjectsEx 等的种类
    pub fn of_mask(mask: u32) -> Look {
        const KEY_AND_MOUSE: u32 = QS_KEY | QS_MOUSEMOVE | QS_MOUSEBUTTON;
        let (some, all) = (mask & (KEY_AND_MOUSE | QS_RAWINPUT) != 0, mask & KEY_AND_MOUSE == KEY_AND_MOUSE);
        Look { some, all, more: false, letters: mask & QS_SENDMESSAGE != 0 }
    }

    /// 除了消息还等 `count` 个句柄
    pub fn and(self, count: u32) -> Look {
        Look { more: count > 0, ..self }
    }

    /// GetMessage、PeekMessage 的过滤条件：消息号范围碰得到按键的看得到键盘，碰得到鼠标消息的看得到鼠标
    pub fn of_filter(filter: &Filter) -> Look {
        // 消息循环平常就是这样取的，快一点
        if (filter.first, filter.last, filter.kinds) == (0, 0, 0) {
            return Look { all: filter.window == Window::Any, ..Look::ALL };
        }
        let reaches = |first: u32, last: u32| {
            (filter.first == 0 && filter.last == 0) || (filter.first <= last && first <= filter.last)
        };
        let mut mask = 0;
        // WM_KEYFIRST 到 WM_KEYLAST，WM_MOUSEFIRST 到 WM_MOUSELAST
        if reaches(0x0100, 0x0109) {
            mask |= QS_KEY;
        }
        if reaches(0x0200, 0x020E) {
            mask |= QS_MOUSEMOVE | QS_MOUSEBUTTON;
        }
        let look = Look::of_mask(if filter.kinds == 0 { mask } else { mask & filter.kinds });
        Look { all: look.all && filter.window == Window::Any, letters: true, ..look }
    }
}

/// 等消息时带着的一样东西，只用来认是不是同一个：拿着它，那块内存就不会给了别人；东西该没还是没
pub type Mark = std::sync::Weak<dyn std::any::Any + Send + Sync>;

/// 这条线程最外面的消息循环：在程序的栈上哪儿睡下去的、带着哪几样东西、从什么时候起都是这样（[`Queue::sleep_at`]）
#[derive(Debug)]
struct Outer {
    stack: u64,
    with: Vec<Mark>,
    since: u64,
    /// 最近一回睡在这儿
    seen: u64,
}

/// 投递的一条消息；`hwnd` 是完整的窗口句柄，线程消息是 0
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message {
    pub hwnd: u32,
    pub message: u32,
    pub wparam: u64,
    pub lparam: u64,
    /// 投递那一刻的 GetTickCount（文档「MSG」的 time）
    pub time: u32,
    /// 投递那一刻光标在屏幕上的位置（文档「MSG」的 pt）
    pub pt: (i32, i32),
}

/// 文档「MSG」，64 位的摆法：hwnd、message（后面空 4 字节）、wParam、lParam、time、pt、lPrivate
pub const MSG_SIZE: usize = 48;

impl Message {
    /// 摆成程序看到的 MSG
    pub fn to_bytes(&self) -> [u8; MSG_SIZE] {
        let mut bytes = [0u8; MSG_SIZE];
        bytes[0..8].copy_from_slice(&u64::from(self.hwnd).to_le_bytes());
        bytes[8..12].copy_from_slice(&self.message.to_le_bytes());
        bytes[16..24].copy_from_slice(&self.wparam.to_le_bytes());
        bytes[24..32].copy_from_slice(&self.lparam.to_le_bytes());
        bytes[32..36].copy_from_slice(&self.time.to_le_bytes());
        bytes[36..40].copy_from_slice(&self.pt.0.to_le_bytes());
        bytes[40..44].copy_from_slice(&self.pt.1.to_le_bytes());
        bytes
    }

    /// 程序给的 MSG 拆回来（[`Message::to_bytes`] 反过来）；窗口句柄只要低 32 位
    pub fn from_bytes(bytes: &[u8; MSG_SIZE]) -> Message {
        let word = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        let half = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        Message {
            hwnd: word(0) as u32,
            message: half(8),
            wparam: word(16),
            lparam: word(24),
            time: half(32),
            pt: (half(36) as i32, half(40) as i32),
        }
    }
}

/// 取哪些：窗口和消息号范围（文档「PeekMessageW」的 hWnd、wMsgFilterMin、wMsgFilterMax）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    pub window: Window,
    pub first: u32,
    pub last: u32,
    /// 只要哪几种（PeekMessage 的 PM_QS_*，是 QS_ 位）；0 是都要
    pub kinds: u32,
}

/// 文档「PeekMessageW」的 hWnd 三种给法
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// NULL：这条线程所有窗口的，加上窗口是 0 的
    Any,
    /// -1：只要窗口是 0 的（线程消息）
    ThreadOnly,
    /// 这个窗口（完整句柄）和它的各级子窗口
    Only(u32),
}

impl Filter {
    /// 文档「PeekMessageW」「GetMessageW」的 hWnd 都按 IsChild 算。先筛消息号，
    /// 只有指定了窗口、消息又是给另一扇窗口的，才查父链。
    fn takes(&self, m: &Message, order: &impl PaintOrder) -> bool {
        self.numbers().contains(&m.message) && self.takes_window(m.hwnd, order)
    }

    fn takes_window(&self, target: u32, order: &impl PaintOrder) -> bool {
        self.takes_window_with(target, |hwnd, parent| order.within(hwnd, parent))
    }

    /// 文档「PeekMessageW」：两个界限都是零才表示所有消息号。
    fn numbers(&self) -> std::ops::RangeInclusive<u32> {
        if (self.first, self.last) == (0, 0) {
            0..=u32::MAX
        } else {
            self.first..=self.last
        }
    }

    fn takes_window_with(&self, target: u32, within: impl FnOnce(u32, u32) -> bool) -> bool {
        match self.window {
            Window::Any => true,
            Window::ThreadOnly => target == 0,
            Window::Only(hwnd) => target == hwnd || (target != 0 && within(target, hwnd)),
        }
    }

    /// 微软 PeekMessageW、GetMessageW 和 SetParent：只在这一次筛选里复用父链。
    /// 和 first_posted 不同，算期限要看完所有计时器，命中的子窗也要记。
    /// 窗口句柄相隔 2。低位只选格，仍核对完整句柄，撞格只会多查。
    fn window_search(self, order: &impl PaintOrder) -> impl FnMut(u32) -> bool + '_ {
        let mut recent = [0u32; 16];
        let mut inside = [false; 16];
        move |target| {
            self.takes_window_with(target, |hwnd, parent| {
                let at = (hwnd as usize >> 1) % recent.len();
                if recent[at] == hwnd {
                    return inside[at];
                }
                let found = order.within(hwnd, parent);
                recent[at] = hwnd;
                inside[at] = found;
                found
            })
        }
    }

    /// 换前台的事留着不做：只看发来的、只看投递的（PM_QS_SENDMESSAGE、PM_QS_POSTMESSAGE；真 Windows 2025：这样取，GetActiveWindow
    /// 还是原来的，`Window/out_front_late`）
    pub fn leaves_front(&self) -> bool {
        matches!(self.kinds, QS_SENDMESSAGE | QS_POSTMESSAGE)
    }

    /// 照这样取过一回，哪几种不再算新来的：要的那几种，没取到也是；消息号的范围里没有 WM_PAINT 的，要画的照旧
    /// （真 Windows 2025 的 `Window/seam_peek_*`）
    fn looks_at(&self) -> u32 {
        let kinds = if self.kinds == 0 { !0 } else { self.kinds };
        if self.numbers().contains(&WM_PAINT) {
            kinds
        } else {
            kinds & !QS_PAINT
        }
    }

    /// 这一种要不要：投递的看 QS_POSTMESSAGE，输入的看它自己那一位
    fn wants(&self, kind: u32) -> bool {
        self.kinds == 0 || self.kinds & kind != 0
    }
}

/// 系统时钟走一格多久（100 纳秒；文档「GetTickCount」：10 到 16 毫秒，真 Windows 平常 15.625 毫秒）
const CLOCK_TICK: u64 = 156_250;

/// PeekMessage 的标志里只要哪几种。文档「PeekMessageW」的 PM_QS_POSTMESSAGE 是投递的、热键、计时器三种，给了一种另两种也取得到
/// （timerorder.c 的 `kind_*`）
pub fn asked_kinds(flags: u32) -> u32 {
    const POSTED: u32 = QS_POSTMESSAGE | QS_HOTKEY | QS_TIMER;
    let kinds = flags >> 16;
    if kinds & POSTED != 0 {
        kinds | POSTED
    } else {
        kinds
    }
}

/// 按窗口筛消息、几个窗口都要画时先画哪个，问窗口表（[`crate::window::Windows`]）
pub trait PaintOrder {
    /// `pending`（不止一个）里现在轮到哪个
    fn first(&self, pending: &[u32]) -> Option<u32>;
    /// `hwnd` 在不在 `parent` 里面（文档「IsChild」：隔几层都算）
    fn within(&self, hwnd: u32, parent: u32) -> bool;
    /// 文档「WM_PAINT」：看到系统生成的消息就用掉一次内部重画，取不取都算。答是否只欠这一条。
    fn take_internal(&self, _hwnd: u32) -> bool {
        false
    }
    /// 刚看过的那一步给出的就是要画的：该用掉的已经用掉，取的这一步到这里就停，不去动别的窗口、别的消息
    fn painted(&self) -> bool {
        false
    }
}

/// 没有窗口表的：先要画的在前
impl PaintOrder for () {
    fn first(&self, pending: &[u32]) -> Option<u32> {
        pending.first().copied()
    }
    fn within(&self, _: u32, _: u32) -> bool {
        false
    }
}

/// 刚看过、轮到的是这一条，接着就取的：不用再排一遍
struct Seen<'a>(&'a Message);

impl PaintOrder for Seen<'_> {
    // 寄来的 WM_PAINT 排在前面，走不到要画的那一步
    fn painted(&self) -> bool {
        self.0.message == WM_PAINT
    }
    fn first(&self, _: &[u32]) -> Option<u32> {
        Some(self.0.hwnd)
    }
    // 写完 MSG 再来取，只认刚才那扇子窗，不能取走排在它前面的别家消息。
    fn within(&self, hwnd: u32, _: u32) -> bool {
        hwnd == self.0.hwnd
    }
}

/// 建队列时已经按着也看得到的键：鼠标键、0x20 以下的（回车、Esc、Tab、Shift……）、NumLock、ScrollLock、分左右的修饰键，还有 Home 和几个日文键。
/// 照真 Windows 2025 一个个问来的（two/newkeys.c；PrintScreen、Windows 键、睡眠、浏览器和放音乐的键没问，当看不到）
fn seen_at_once(vk: u8) -> bool {
    matches!(vk, 0..=0x1F | 0x24 | 0x90 | 0x91 | 0xA0..=0xA5 | 0xF0..=0xF6 | 0xFA | 0xFB)
}

// ADR 0324、PK/peeked：只给这两种投递标来源，程序投的一模一样也不算。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Posted {
    Ordinary,
    Closing,
    AfterPacket,
}

/// 微软「KeyboardProc」：HC_NOREMOVE 问的是这一条按键。回调可以再取消息，
/// 两次按键连 MSG 的时间都可能相同，不能靠内容或原下标认。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyId(u64);

/// 输入队列里的一条：消息、分左右的那个键、谁送的、编号、送的人附的话（文档「SendInput」的 dwExtraInfo）
type Input = (Message, u8, Origin, KeyId, u64);

/// 微软「GetQueueStatus」、Window/input_order：高字只看还在队里的，和新到的记号分开。
/// 按 input::kind 计数，查状态和等消息时不用在队列表锁里逐条数。
#[derive(Default, Debug)]
struct InputCounts {
    keys: usize,
    moves: usize,
    buttons: usize,
    raw: usize,
}

impl InputCounts {
    fn count(&mut self, kind: u32) -> Option<&mut usize> {
        match kind {
            QS_KEY => Some(&mut self.keys),
            QS_MOUSEMOVE => Some(&mut self.moves),
            QS_MOUSEBUTTON => Some(&mut self.buttons),
            QS_RAWINPUT => Some(&mut self.raw),
            _ => None,
        }
    }

    fn removed(&mut self, message: u32) {
        if let Some(n) = self.count(crate::input::kind(message)) {
            *n -= 1;
        }
    }

    fn kinds(&self) -> u32 {
        (u32::from(self.keys != 0) * QS_KEY)
            | (u32::from(self.moves != 0) * QS_MOUSEMOVE)
            | (u32::from(self.buttons != 0) * QS_MOUSEBUTTON)
            | (u32::from(self.raw != 0) * QS_RAWINPUT)
    }
}

/// 微软 GetKeyboardState、AttachThreadInput：连着的线程看到同一份键，
/// 一条队列还有按键没取走，另一条也不能从桌面提前补进来（two/fore.c mod5）。
#[derive(Default, Debug)]
struct KeyView {
    /// 这条线程看到的键（GetKeyState、GetKeyboardState）：取走按键、鼠标按键消息时更新
    keys: Keys,
    /// 照合用的那一份（[`Desk::held`]）对到哪了：此后别处按下、松开的才照它改，SetKeyboardState 改的不动（[`Queue::catch_up`]）
    known: KeyBits,
    /// 那时它变过几回
    caught_up: u64,
    /// 建队列时已经按着、翻着，这条线程还看不到的键（[`Queue::new`]）
    hidden: Vec<u8>,
    /// 按着不放又来过的，看到哪了（[`Desk::again`]）
    again: u64,
    pending: usize,
}

impl KeyView {
    fn new(desk: &Desk) -> Self {
        let mut view = Self { again: desk.again(), ..Self::default() };
        let changes = desk.key_changes();
        view.known = desk.held();
        // 看的当口正在变的，下回再对
        view.caught_up = changes.filter(|_| desk.key_changes() == changes).unwrap_or_default();
        for vk in view.known.unlike(KeyBits::default()) {
            if seen_at_once(vk) {
                view.keys.0[usize::from(vk)] = view.known.byte(vk);
            } else {
                view.hidden.push(vk);
            }
        }
        view
    }

    /// 别处（给别的线程、别的进程的）按下、松开的键，这条线程问以前补上：真 Windows 2025 上没有还没取的键盘鼠标输入时才补
    /// （two/fore.c 的 `mod5`；`Window/input_*`：没取走，看到的不变）
    #[inline]
    fn catch_up(&mut self, desk: &Desk) {
        if desk.keys_changed_since(self.caught_up) {
            self.catch_up_to(desk);
        }
    }

    #[cold]
    fn catch_up_to(&mut self, desk: &Desk) {
        let Some(changes) = desk.key_changes().filter(|_| self.pending == 0) else { return };
        let held = desk.held();
        // 看的当口又变了的，下回再说：那一下的消息可能正往这条队列里来
        if desk.key_changes() == Some(changes) {
            self.learn(held, desk.again(), None);
            self.caught_up = changes;
        }
    }

    /// 一次按键、鼠标键正要放进来，键已经变了（[`Desk::hold`]）：先把别处变了的补上，取到它的时候看到的才对（`mod1`：按着 Shift 换到
    /// 这条线程，再按 A）；它自己动的那个等取到才变
    fn catch_up_before(&mut self, desk: &Desk, message: u32, key: u8) {
        let Some((vk, _)) = crate::input::moves(message, key) else { return };
        if self.pending != 0 {
            return;
        }
        let mut held = desk.held();
        for vk in [vk, crate::input::generic(vk)] {
            held.copy(vk, &self.known);
        }
        self.learn(held, desk.again(), Some(vk));
    }

    /// 键变了、消息不来（按到了登记的快捷键，原始输入说了不要老消息）：前台那条线程看到的不变，以后也不当成别处变的补上（文档
    /// 「GetKeyState」：取到按键消息才变；真 Windows 的 `Window/hk_match`、`od_rawkey_nolegacy`）
    fn swallow(&mut self, desk: &Desk, vk: u8, down: bool) {
        self.known.set(vk, down);
        self.again = desk.again();
    }

    /// 合用的那一份现在是 `held`：和上回知道的不一样的，照它改；还看不到的又来过一次（`again`），看得到了。`own` 是正要放进来的，等取到才算
    fn learn(&mut self, held: KeyBits, again: u64, own: Option<u8>) {
        for vk in self.known.unlike(held) {
            self.keys.0[usize::from(vk)] = held.byte(vk);
            self.hidden.retain(|&hidden| hidden != vk);
        }
        self.known = held;
        if !self.hidden.is_empty() {
            again_since(self.again, again).filter(|&vk| Some(vk) != own).for_each(|vk| self.reveal(vk));
        }
        self.again = again;
    }

    /// 键 `vk` 从此看得到
    fn reveal(&mut self, vk: u8) {
        if let Some(at) = self.hidden.iter().position(|&hidden| hidden == vk) {
            self.hidden.swap_remove(at);
            self.keys.0[usize::from(vk)] = self.known.byte(vk);
        }
    }
}

/// 没有连别人的队列直接用自己的键表。合用的只在改键、查键时拿，
/// 不带着它取消息、翻译字符或调用程序。
#[derive(Default, Debug)]
struct Board {
    local: KeyView,
    shared: Option<Arc<Mutex<KeyView>>>,
}

impl Board {
    fn view(&mut self) -> BoardView<'_> {
        match &self.shared {
            Some(shared) => BoardView::Shared(shared.lock().unwrap_or_else(PoisonError::into_inner)),
            None => BoardView::Local(&mut self.local),
        }
    }
}

enum BoardView<'a> {
    Local(&'a mut KeyView),
    Shared(MutexGuard<'a, KeyView>),
}

impl std::ops::Deref for BoardView<'_> {
    type Target = KeyView;
    fn deref(&self) -> &KeyView {
        match self {
            Self::Local(view) => view,
            Self::Shared(view) => view,
        }
    }
}

impl std::ops::DerefMut for BoardView<'_> {
    fn deref_mut(&mut self) -> &mut KeyView {
        match self {
            Self::Local(view) => view,
            Self::Shared(view) => view,
        }
    }
}

/// 一条线程的队列
#[derive(Default, Debug)]
pub struct Queue {
    posted: VecDeque<(Message, Posted)>,
    /// Window/hk_match：WM_HOTKEY 同时算两种。记还在 posted 里的条数，查状态、等消息不用逐条找。
    hotkeys: usize,
    /// 最近一次取走这种命令时，取消息的时刻
    close_taken: u64,
    /// 按键、鼠标（[`Queue::post_input`]），带着分左右的那个键（真 Windows：SendInput 只给 VK_RSHIFT 时消息里扫描码是 0，
    /// 取走以后 GetKeyState 照样分得清左右，`Window/input_rshift_state`）
    input: VecDeque<Input>,
    input_counts: InputCounts,
    next_input: u64,
    /// 刚取到、刚看到的那条键鼠消息附的话（GetMessageExtraInfo）
    pub extra: u64,
    peeked_key: Option<KeyId>,
    // 文档「ImmGetVirtualKey」：输入法处理的键用 VK_PROCESSKEY。只看不取不动这份文字。
    ime: VecDeque<crate::imc::Stroke>,
    selected_ime: Option<crate::imc::Stroke>,
    pub composition: crate::imc::Composition,
    pub ime_window: u32,
    pub hide_composition: bool,
    /// 鼠标当指针给（[`crate::pointer`]）：这条线程自己开的、这一刻算上整个进程的
    pub points_here: bool,
    points: bool,
    pub pointer: crate::pointer::Pointer,
    /// 最近从输入队列取走的一条，排队时的样子
    read: Option<Input>,
    /// 当指针给出去了、程序还没表态的那条鼠标消息，和给的是哪一号
    offered: Option<(Input, u32)>,
    /// 程序交给了 DefWindowProc、排回来当鼠标消息再给一次的
    again: Option<KeyId>,
    /// 最后取到的那条是哪来的（GetCurrentInputMessageSource，[`Queue::source`]）
    source: (u32, u32),
    /// 取它的时候套着几层回调：发来的消息在更里面，不算它的（mouseptr.c 的 from）
    source_depth: u32,
    keyboard: Board,
    /// 最近取走的一条是真从键盘来的：哪种消息、哪个键（DefWindowProc 靠它认菜单键、F1，[`crate::defproc`]）
    typed: Option<(u32, u8)>,
    /// 这条线程最近看见（只看不取也算）的 VK_PACKET 送来的字，TranslateMessage 用（[`crate::keyboard::translate`]）
    packet: Option<u16>,
    /// PK/peeked：看过还没取走的按下，翻译出的字不能越过它。
    peeked_packet: Option<Message>,
    /// ADR 0338：线程选中的布局和正在等下一个键的重音。
    pub layout: Option<Arc<crate::layout::Table>>,
    pub dead: crate::layout::Dead,
    /// ToUnicodeEx 可指定已装入但尚未激活的布局，其状态只在这条队列里有用。
    pub other_dead: std::collections::BTreeMap<u16, crate::layout::Dead>,
    /// PostQuitMessage 记的退出码，取走以前一直在
    quit: Option<i32>,
    /// 上次 GetQueueStatus、PeekMessage、GetMessage 以后新来的种类（GetQueueStatus 答的低 16 位）
    changed: u32,
    /// 这条线程的计时器，先设的在前
    timers: Vec<Timer>,
    thread_timer_ids: ThreadTimerIds,
    /// ADR 0273：在这之前一定没有 WM_TIMER 到点。撤销、延后或取走只会让它偏早，
    /// 下次走到这时再核对。不能拿它定等待时长，也不据此排取信次序。
    timer_floor: u64,
    /// 最近一次 [`Queue::tick`] 给的此刻
    now: Now,
    /// 系统给的事，先来先做（[`Event`]）
    events: VecDeque<Event>,
    /// 等排着的都取完了要告诉的窗口（[`Queue::ask_notice`]）
    notices: VecDeque<u32>,
    /// Events/when：窗口事件能唤醒 QS_SENDMESSAGE，却不算优先处理的来信。
    /// 确认没有来信后，下一件不用再扫整队。撤销或删窗口可以多留一次检查。
    may_have_sent: bool,
    /// 留着的换前台已经取过一回了（[`Queue::pop_event`]）
    front_seen: bool,
    /// 正在做的别的线程发来的消息，后开始的在后（做的时候又取消息、又来一封）
    handling: Vec<Arc<Letter>>,
    /// 要画的窗口（看得见、更新区域不是空的）；先画哪个取的时候才问（[`PaintOrder`]）
    paint: Vec<u32>,
    /// 这条线程最近一次取消息（PeekMessage、GetMessage、MsgWaitForMultipleObjectsEx）的时刻，100 纳秒为单位
    seen: u64,
    /// 最近一次把输入都看了的时刻（[`Look::all`]）
    seen_all: u64,
    /// 正睡在 GetMessage、MsgWait 里等的是什么
    asleep: Option<Look>,
    /// 正睡着等别的线程的回信，发来的照样做
    waits_reply: bool,
    /// 最近一次能做来信的等待醒来的时刻
    served: u64,
    /// 最外面的消息循环，和现在是不是正睡在那儿
    outer: Option<Outer>,
    at_outer: bool,
    /// 这条线程的插入符（[`crate::caret`]）
    pub caret: crate::caret::Carets,
    /// 微软 GUITHREADINFO 的 hwndMoveSize。普通 SetCapture 不进移动或调整大小循环。
    pub move_size: u32,
    /// 这条线程盯着的鼠标（TrackMouseEvent，[`crate::hover`]）
    pub hover: crate::hover::Hover,
    /// WM_NCMOUSEMOVE 点亮的标题栏，离开时还原，不占程序的 TrackMouseEvent。
    pub hot_caption: Option<u32>,
    /// 光看不等、接连空手（[`crate::idle`]）
    pub spin: crate::idle::Spin,
}

impl Queue {
    /// TranslateMessage 和 WM_DEADCHAR。VK_PACKET 沿用 PK/ctrl 的规矩，不查布局、不吃重音。
    /// 一格一条消息，直接入队，代理对和合不成的两格不会隔开。答（处理过、要唤醒）。
    #[inline]
    pub fn translate(&mut self, message: &Message) -> (bool, bool) {
        use crate::keyboard::*;
        if let Some(layout) = &self.layout {
            if message.wparam != u64::from(crate::input::VK_PACKET) {
                let kind = match message.message {
                    WM_KEYDOWN => WM_CHAR,
                    WM_SYSKEYDOWN => WM_SYSCHAR,
                    WM_KEYUP | WM_SYSKEYUP => return (true, false),
                    _ => return (false, false),
                };
                let Ok(vk) = u8::try_from(message.wparam) else { return (true, false) };
                let (units, pending) = layout.type_key(vk, &self.keys().0, &mut self.dead);
                if units.is_empty() {
                    return (true, false);
                }
                // WM_DEADCHAR、WM_SYSDEADCHAR 分别紧跟 WM_CHAR、WM_SYSCHAR。
                let mut m = Message { message: kind + u32::from(pending), ..*message };
                self.changed |= QS_POSTMESSAGE;
                for &unit in units {
                    m.wparam = u64::from(unit);
                    self.posted.push_back((m, Posted::Ordinary));
                }
                return (true, true);
            }
        }
        let (answer, posted) = translate(message, &self.keys(), self.packet);
        if let Some(m) = posted {
            let why = if self.peeked_packet.as_ref() == Some(message) { Posted::AfterPacket } else { Posted::Ordinary };
            self.post_as(m, why);
        }
        (answer, posted.is_some())
    }

    /// 线程头一回用到队列时建（问按键也算）。`at` 是这一刻：从它算起多久没取消息。
    ///
    /// 这一刻已经按着、翻着的键，头一眼只看得到 [`seen_at_once`] 那些；别的（字母、数字、方向键）连翻转位都答 0，等它再按下、松开、按着不放
    /// 又来一次才看得到（真 Windows 2025 的 two/newkeys.c：线程早就开了的也从建队列算起）
    pub fn new(at: u64, desk: &Desk) -> Queue {
        Queue {
            seen: at,
            seen_all: at,
            keyboard: Board { local: KeyView::new(desk), shared: None },
            ..Queue::default()
        }
    }

    /// 文档「GetQueueStatus」：新投递的才记变化。只看过的 WM_TIMER 留在队里时不能再记一次。
    fn post_as(&mut self, message: Message, why: Posted) {
        self.changed |= QS_POSTMESSAGE;
        if message.message == crate::hotkey::WM_HOTKEY {
            self.hotkeys += 1;
            self.changed |= QS_HOTKEY;
        }
        self.posted.push_back((message, why));
    }

    /// 和逐条取走一样，只减去撤掉的热键。GetQueueStatus 的变化记号仍由查看消息的人清。
    fn retain_posted(&mut self, keep: impl Fn(&Message, Posted) -> bool) {
        self.posted.retain(|(m, why)| {
            let stays = keep(m, *why);
            if !stays && m.message == crate::hotkey::WM_HOTKEY {
                self.hotkeys -= 1;
            }
            stays
        });
    }

    /// 微软 PostMessageW、PostThreadMessageW：同一接收队列共用额度。查长度和放进去
    /// 都在队列锁内，满了不碰变化记号。PM_NOREMOVE 保留原条目，取走和销窗自然腾出位置。
    pub fn try_post(&mut self, message: Message, limit: usize) -> Result<(), u32> {
        if self.posted.len() >= limit {
            return Err(ERROR_NOT_ENOUGH_QUOTA);
        }
        self.post(message);
        Ok(())
    }

    /// 底座内部通知。程序调 PostMessage、PostThreadMessage 要走 try_post。
    pub fn post(&mut self, message: Message) {
        self.post_as(message, Posted::Ordinary);
    }

    /// ADR 0324：照 PostMessage 排队，卡住了能单撤这一回的。
    pub fn post_for_quit(&mut self, message: Message) {
        self.post_as(message, Posted::Closing);
    }

    /// ADR 0324：这一趟的关闭命令还有没取走的。
    fn close_pending(&self) -> bool {
        self.posted.iter().any(|(_, why)| *why == Posted::Closing)
    }

    /// 文档「GetMessage」「PeekMessage」：PM_NOREMOVE 还没取走；刚取走也可能还没派给窗口。
    /// 等它再睡下去等输入（包括对话框），或者消息循环又来取输入。
    pub fn after_close(&self, waited: u64) -> bool {
        // ADR 0324：一直在取、却只看不拿或只取一部分的，到点也收手。真卡住的由调用方先判。
        if waited >= crate::session::HUNG_AFTER && (self.close_pending() || self.seen > self.close_taken) {
            return true;
        }
        !self.close_pending() && (self.asleep.is_some_and(|look| look.some) || self.seen_all > self.close_taken)
    }

    pub fn cancel_close(&mut self) {
        self.retain_posted(|_, why| why != Posted::Closing);
    }

    /// 排着几条投递的
    pub fn posted_count(&self) -> usize {
        self.posted.len()
    }

    /// 窗口 `hwnd` 要不要画：要的话没有别的消息时生成 WM_PAINT（[`Queue::take_marked`]）。答是不是这回才添上的：
    /// 早就排着的，等消息的线程早叫过了
    pub fn set_paint(&mut self, hwnd: u32, need: bool) -> bool {
        let there = self.paint.iter().position(|&h| h == hwnd);
        match (need, there) {
            (true, None) => {
                self.paint.push(hwnd);
                self.changed |= QS_PAINT;
                return true;
            }
            (false, Some(at)) => {
                self.paint.remove(at);
            }
            _ => {}
        }
        false
    }

    /// 文档「PostQuitMessage」：记下退出码；再记一次用新的
    pub fn post_quit(&mut self, code: i32) {
        self.quit = Some(code);
        self.changed |= QS_POSTMESSAGE;
    }

    /// 还没取的按键消息（WM_KEYFIRST 到 WM_KEYLAST）改给 `focus`：按键归取的时候焦点在哪个窗口，不是按下的时候
    /// （真 Windows 的 `Window/accel_typeahead`，文档「Keyboard Input」的 type-ahead）。焦点是 0 的不改；鼠标、投递的不动
    pub fn retarget_keys(&mut self, focus: u32) {
        if focus == 0 {
            return;
        }
        // PK/peeked、TranslateMessage：只在同窗的按下还排着时让字符等它。
        // 按下改投后，旧窗的字符仍是原投递。别让过期的副本挡住它，导致
        // PM_REMOVE 第一次看见新窗的键，第二次却删了旧窗的字。
        if self.peeked_packet.is_some_and(|m| m.hwnd != focus) {
            self.peeked_packet = None;
        }
        for (m, key, ..) in self.input.iter_mut().filter(|(m, ..)| (0x0100..=0x0109).contains(&m.message)) {
            // 「Input Context」：组字不能跟着普通键改投给另一扇窗口。
            if *key != 0 || m.wparam != 0xe5 {
                m.hwnd = focus;
            }
        }
    }

    pub fn post_ime(&mut self, message: Message, input: crate::imc::Stroke) {
        if self.ime.len() < MOST_HAPPENED {
            self.ime.push_back(input);
            self.post_input(message, 0);
        }
    }

    pub fn take_ime(&mut self, hwnd: u32) -> Option<crate::imc::Stroke> {
        self.selected_ime.take().filter(|i| i.hwnd == hwnd)
    }

    pub fn clear_ime(&mut self, hwnd: u32) {
        self.events.retain(|e| !matches!(e, Event::Ime(i) if i.hwnd == hwnd));
        if self.selected_ime.as_ref().is_some_and(|i| i.hwnd == hwnd) {
            self.selected_ime = None;
        }
        if !self.ime.is_empty() {
            self.ime.retain(|i| i.hwnd != hwnd);
            self.retain_input(|m, k| !(m.hwnd == hwnd && m.wparam == 0xe5 && k == 0 && m.message == 0x100));
        }
    }

    /// 放一条按键、鼠标消息（[`crate::input`] 换好的）；`key` 是按键消息分左右的那个键，别的给 0。
    /// 和队尾那条还没取的合并（真 Windows 2022、2025）：同一个窗口、同样按着的鼠标移动只留最后一次的坐标（`Window/input_two_moves`），
    /// 同一个窗口的滚轮把转的量加起来（往前、往后各一格合成一条 0：`input_wheel`，同方向两格合成 240：`input_wheel_twice`）
    pub fn post_input(&mut self, message: Message, key: u8) {
        self.post_input_from(message, key, Origin::Hardware);
    }

    /// 同 [`Queue::post_input`]，谁送的
    pub fn post_input_from(&mut self, message: Message, key: u8, origin: Origin) {
        self.post_input_with(message, key, origin, 0);
    }

    /// 同 [`Queue::post_input`]，谁送的、附的什么话；合并了的算后来那次的（msgbuf.c 的 two moves）
    pub fn post_input_with(&mut self, message: Message, key: u8, origin: Origin, extra: u64) {
        use crate::input::{WM_MOUSEMOVE, WM_MOUSEWHEEL};
        let kind = crate::input::kind(message.message);
        self.changed |= kind;
        if self.points && kind == QS_MOUSEBUTTON {
            self.changed |= crate::pointer::QS_POINTER;
        }
        let again = self.again;
        if let Some((last, _, from, _, said)) = self.input.back_mut().filter(|(.., id, _)| again != Some(*id)) {
            let same = last.hwnd == message.hwnd && last.message == message.message;
            if same && message.message == WM_MOUSEMOVE && last.wparam == message.wparam {
                (*last, *from, *said) = (message, origin, extra);
                return;
            }
            if same && message.message == WM_MOUSEWHEEL && last.wparam & 0xFFFF == message.wparam & 0xFFFF {
                let delta = (last.wparam >> 16) as u16 as i16 as i32 + (message.wparam >> 16) as u16 as i16 as i32;
                let wparam = u64::from(delta.clamp(-32768, 32767) as i16 as u16) << 16 | message.wparam & 0xFFFF;
                (*last, *from, *said) = (Message { wparam, ..message }, origin, extra);
                return;
            }
        }
        self.input.push_back((message, key, origin, KeyId(self.next_input), extra));
        // Window/input_two_moves、input_wheel：合并也算新到，只有真的追加才多一条。
        if let Some(n) = self.input_counts.count(kind) {
            *n += 1;
        }
        if matches!(kind, QS_KEY | QS_MOUSEBUTTON) {
            self.keyboard.view().pending += 1;
        }
        self.next_input = self.next_input.wrapping_add(1);
    }

    /// Window/od_rawbuffer：一批拿走原始输入仍留下按键。销窗和清组字也只扣实际撤掉的。
    fn retain_input(&mut self, mut keep: impl FnMut(&Message, u8) -> bool) {
        let before = self.input_counts.keys + self.input_counts.buttons;
        self.input.retain(|(m, key, ..)| {
            let stays = keep(m, *key);
            if !stays {
                self.input_counts.removed(m.message);
            }
            stays
        });
        let after = self.input_counts.keys + self.input_counts.buttons;
        if after < before {
            self.keyboard.view().pending -= before - after;
        }
    }

    /// 别的进程可以一直投，限制每条线程等待建句柄的总字节数。
    pub fn queue_drop(&mut self, hwnd: u32, data: Vec<u8>) -> bool {
        if self.events.len() >= MOST_HAPPENED {
            return false;
        }
        let Some(data) = crate::clipboard::convert::closed_drop(data) else { return false };
        let waiting = self
            .events
            .iter()
            .filter_map(|event| match event {
                Event::DropFiles { data, .. } => Some(data.len()),
                _ => None,
            })
            .sum::<usize>();
        if waiting + data.len() > 4 * crate::remote::LARGEST as usize {
            return false;
        }
        self.push_event(Event::DropFiles { hwnd, data });
        true
    }

    /// 放一件系统给的事（[`Event`]）
    pub fn push_event(&mut self, event: Event) {
        // 拖动时窗口线程可能在等绘图。连续的位置只留末次，不越过其他消息。
        if let (Event::Screen(hwnd, Some(at)), Some(Event::Screen(last, Some(previous)))) =
            (&event, self.events.back_mut())
        {
            if hwnd == last {
                *previous = *at;
                // GetQueueStatus 可能已经清掉上一次的记号，MsgWait 仍要看见新位置。
                self.changed |= QS_SENDMESSAGE;
                return;
            }
        }
        if event.is_happened() && self.events.len() >= MOST_HAPPENED {
            return;
        }
        let sent = event.sent();
        self.may_have_sent |= sent;
        if sent || event.is_happened() {
            self.changed |= QS_SENDMESSAGE;
        }
        self.front_seen &= !event.is_front();
        self.events.push_back(event);
    }

    /// 开始做、做完一封别的线程发来的
    pub fn begin(&mut self, letter: Arc<Letter>) {
        self.handling.push(letter);
    }
    pub fn end(&mut self) {
        let Some(done) = self.handling.pop() else { return };
        if let Some(Act::DestroyChild { parent, non_client: false }) = done.act {
            // 第一遍里取过信，可能已经清了来信和唤醒记号。第二遍现在才可取。
            if (!self.may_have_sent || self.changed & QS_SENDMESSAGE == 0)
                && self.events.iter().any(|e| e.finishing_child() == Some((done.hwnd, parent)))
            {
                self.may_have_sent = true;
                self.changed |= QS_SENDMESSAGE;
            }
        }
    }

    /// 正在做的那一封（ReplyMessage、InSendMessageEx 说的就是它）
    pub fn current(&self) -> Option<&Arc<Letter>> {
        self.handling.last()
    }

    /// 还没轮到做的「前台换到别的线程去了」不用做了：前台又直接交了回来
    pub fn stay_active(&mut self) {
        self.events.retain(|event| !matches!(event, Event::Deactivate { .. }));
    }

    /// 这条线程要走了：没做的、做到一半的都没人答了
    pub fn close(&mut self) {
        let waiting =
            self.events.drain(..).filter_map(|e| if let Event::Sent(letter) = e { Some(letter) } else { None });
        for letter in waiting.chain(self.handling.drain(..)) {
            letter.lose();
        }
    }

    /// 微软「WM_DESTROY」「WM_NCDESTROY」、Window/destroy_tree：第一遍还要往下通知孩子。
    /// ADR 0355 超时后两遍可能同时排着。窗口过程里再取信，不能提前拆掉整棵子树。
    /// 第二遍留在原位，窗口消失和线程退出仍由 forget_window、close 收尾。
    fn waits_for_destroy(&self, event: &Event) -> bool {
        let Some((child, parent)) = event.finishing_child() else { return false };
        self.handling
            .iter()
            .any(|first| first.hwnd == child && first.act == Some(Act::DestroyChild { parent, non_client: false }))
    }

    /// 程序看得见的事（[`Event::sent`]）有没有
    fn has_sent(&self) -> bool {
        self.events.iter().any(|e| (e.sent() && !self.waits_for_destroy(e)) || e.is_happened())
    }

    /// 文档「PeekMessageW」「GetMessageW」：按父窗找第一条投递。只在这一遍记住查过父链、
    /// 不在里面的窗口。下次再找时可能已经 SetParent，不能把结果留在队列上。
    fn first_posted(&self, filter: &Filter, order: &impl PaintOrder) -> Option<usize> {
        if self.posted.is_empty() {
            return None;
        }
        // 界限只算一次。倒置的范围没有投递可取；低于下界的号减完回绕，一定大于跨度。
        let (first, last) = filter.numbers().into_inner();
        let span = last.checked_sub(first)?;
        let mut outside = [0u32; 16];
        self.posted.iter().position(|(m, _)| {
            if m.message.wrapping_sub(first) > span {
                return false;
            }
            filter.takes_window_with(m.hwnd, |hwnd, parent| {
                // 窗口表的句柄相隔 2。只用低位选格，仍比完整句柄，撞格只会多查。
                let slot = &mut outside[(hwnd as usize >> 1) % outside.len()];
                if *slot == hwnd {
                    return false;
                }
                if order.within(hwnd, parent) {
                    return true;
                }
                *slot = hwnd;
                false
            })
        })
    }

    /// 接下来该做的是第几件：别的线程发来的最先（[`Event::sent`]）；别的要等照 `filter` 没有投递的可取了。
    /// `filter` 是 None 时是在等别的线程答（SendMessage）：只做发来的，回调（SendMessageCallback）也要等到取消息时
    fn due(&self, filter: Option<&Filter>, order: &impl PaintOrder) -> Option<usize> {
        if self.events.is_empty() {
            return None;
        }
        let sent = |e: &Event| {
            e.sent()
                && (filter.is_some() || !matches!(e, Event::Replied { .. } | Event::Ime(_)))
                && !self.waits_for_destroy(e)
        };
        let first = if self.may_have_sent { self.events.iter().position(sent) } else { None };
        first.or_else(|| {
            let filter = filter?;
            let posted = filter.wants(QS_POSTMESSAGE) && self.first_posted(filter, order).is_some();
            let leaves = filter.leaves_front();
            let some = !filter.wants(QS_SENDMESSAGE);
            if posted {
                return None;
            }
            self.events.iter().position(|e| {
                // WM_INPUTLANGCHANGEREQUEST 还在队列里时，按键过滤器看不到它也不能当成拒绝。
                if let Event::LayoutReady(id) = e {
                    return !self.posted.iter().any(|(m, _)| m.message == 0x50 && m.lparam == *id);
                }
                // 可做的来信已在第一遍找完，不能从这里捡回等着收尾的那封。
                !e.sent() && !(leaves && e.is_front()) && !(some && e.is_happened())
            })
        })
    }

    /// 等来信或没有指定窗口，不用查父链。
    #[inline]
    pub fn pop_event(&mut self, filter: Option<&Filter>) -> Option<Event> {
        self.pop_event_in(filter, &())
    }

    /// 拿走接下来该做的（[`Queue::due`]）。取过一回还留着的换前台，不再叫醒 MsgWaitForMultipleObjects：不然只看发来的循环一直空转
    /// （真 Windows 2025 的 `Window/out_front_late`：取过以后就睡得着了）
    #[inline]
    pub fn pop_event_in(&mut self, filter: Option<&Filter>, order: &impl PaintOrder) -> Option<Event> {
        // 消息循环每一圈都来，平常没有事
        if self.events.is_empty() {
            return None;
        }
        let due = self.due(filter, order);
        if due.is_none() && filter.is_some() {
            self.front_seen = true;
        }
        let event = due.and_then(|at| self.events.remove(at));
        // 等回信时跳过 Replied 和 Ime，没找到不能作数。取消息时所有来信都在别的事之前，
        // 所以取到别的事（或什么也没取到）就知道队里没有可做的来信，直到 push_event 放进来或 end 放行。
        if filter.is_some() && !event.as_ref().is_some_and(Event::sent) {
            self.may_have_sent = false;
        }
        event
    }

    /// 拿走最早的一件换前台的事（激活、失去激活），不管前面还排着别的什么
    pub fn pop_activation(&mut self) -> Option<Event> {
        let at = self.events.iter().position(Event::is_front)?;
        self.events.remove(at)
    }

    /// 有没有要这条线程激活哪个窗口的事排着
    pub fn has_activation(&self) -> bool {
        self.events.iter().any(|event| matches!(event, Event::Activate { .. }))
    }

    /// 有没有该做的
    pub fn has_due(&self, filter: Option<&Filter>) -> bool {
        self.has_due_in(filter, &())
    }

    /// 同一轮 GetMessage，跟取消息时一样把子窗口的投递算在内。
    pub fn has_due_in(&self, filter: Option<&Filter>, order: &impl PaintOrder) -> bool {
        self.due(filter, order).is_some()
    }

    /// 最近取走的一条消息要是真从键盘来的，是哪种消息、哪个键
    pub fn typed(&self) -> Option<(u32, u8)> {
        self.typed
    }

    /// 微软 AttachThreadInput：输入合并或拆开时重置键状态。用桌面当前的键重新起步，
    /// 不沿用 SetKeyboardState 的私有改动。消息留在原队列，合计还没取的键和按钮。
    pub fn reset_keys(queues: &mut std::collections::HashMap<u64, Self>, threads: &[u64], desk: &Desk) {
        let mut view = KeyView::new(desk);
        view.pending =
            threads.iter().filter_map(|id| queues.get(id)).map(|q| q.input_counts.keys + q.input_counts.buttons).sum();
        if let [one] = threads {
            if let Some(q) = queues.get_mut(one) {
                q.keyboard = Board { local: view, shared: None };
            }
        } else {
            let shared = Arc::new(Mutex::new(view));
            for id in threads {
                if let Some(q) = queues.get_mut(id) {
                    q.keyboard.shared = Some(shared.clone());
                }
            }
        }
    }

    /// 取快照，翻译字符、写程序内存时不持键表锁。
    pub fn keys(&self) -> Keys {
        match &self.keyboard.shared {
            Some(shared) => shared.lock().unwrap_or_else(PoisonError::into_inner).keys.clone(),
            None => self.keyboard.local.keys.clone(),
        }
    }

    pub fn catch_up(&mut self, desk: &Desk) {
        self.keyboard.view().catch_up(desk);
    }

    pub fn catch_up_before(&mut self, desk: &Desk, message: u32, key: u8) {
        self.keyboard.view().catch_up_before(desk, message, key);
    }

    pub fn swallow(&mut self, desk: &Desk, vk: u8, down: bool) {
        self.keyboard.view().swallow(desk, vk, down);
    }

    #[cfg(test)]
    fn waits_for_input(&mut self) -> bool {
        self.keyboard.view().pending != 0
    }

    /// SetKeyboardState 换这条线程看到的键
    pub fn set_keys(&mut self, keys: Keys) {
        self.keyboard.view().keys = keys;
    }

    /// 这条线程最近看见的那个直接送来的字（TranslateMessage 用）
    pub fn packet(&self) -> Option<u16> {
        self.packet
    }

    /// 这条线程自己来取消息了、取到了：醒着
    pub fn looked(&mut self, at: u64, look: Look) {
        self.asleep = None;
        self.seen = self.seen.max(at);
        if look.all {
            self.seen_all = self.seen_all.max(at);
        }
    }

    /// 没有可取的，要睡下去等了
    pub fn sleep(&mut self, look: Look) {
        self.asleep = Some(look);
        self.at_outer = false;
    }

    /// 同 [`Queue::sleep`]，记下是在哪儿睡的：`stack` 是调用时程序的栈（越往外越大），`with` 是一起等的东西；等着线程、进程、文件的是在等
    /// 事情做完，给 None，不算消息循环。
    ///
    /// 菜单、对话框自己的消息循环在更里面，出来还回到外面那一处，不算换；一样往外的地方换了东西等，是离开原来的循环了，从头算。
    /// 同一个函数里叫 GetMessage、叫 MsgWaitForMultipleObjects，深浅差一点，1 KB 以内的当一样；外面那处一分钟没再睡过，它多半早就返回了
    ///
    /// 每睡一回都来：先比（`same` 答是不是还等着这几样），换了才向 `with` 要新的一份。`now` 是叫的人已经看过的时刻
    pub fn sleep_at(
        &mut self,
        look: Look,
        stack: u64,
        now: u64,
        same: impl Fn(&[Mark]) -> bool,
        with: impl FnOnce() -> Option<Vec<Mark>>,
    ) {
        const ALIKE: u64 = 1024;
        const STALE: u64 = 60 * 10_000_000;
        self.sleep(look);
        match &mut self.outer {
            Some(outer) if outer.stack == stack && same(&outer.with) => outer.seen = now,
            outer => {
                let Some(with) = with() else { return };
                if outer.as_ref().is_some_and(|outer| stack + ALIKE < outer.stack && now < outer.seen + STALE) {
                    return;
                }
                *outer = Some(Outer { stack, with, since: now, seen: now });
            }
        }
        self.at_outer = true;
    }

    /// 投递的都取完了，又回到了消息循环里睡着
    pub fn caught_up(&self) -> bool {
        self.asleep.is_some() && self.posted.is_empty()
    }

    /// 正睡在最外面的消息循环里、看得见输入，从 `before` 以前就一直是这个循环。带着自己的事件等消息的循环（Chromium 这样写）
    /// 和关了窗口在等存盘的，靠这个分开：后一种是换了地方、换了东西等
    pub fn keeps_looping(&self, before: u64) -> bool {
        self.at_outer
            && self.asleep.is_some_and(|look| look.some)
            && self.outer.as_ref().is_some_and(|outer| outer.since < before)
    }

    /// 睡着等的时候来了要做的事、等到了：看得见输入的，忙从这时候算起；看不见的照旧从睡以前算
    pub fn wake(&mut self, at: u64) {
        let Some(look) = self.asleep.take() else { return };
        if look.some {
            self.seen = self.seen.max(at);
        }
        if look.all {
            self.seen_all = self.seen_all.max(at);
        }
        if look.letters {
            self.served = self.served.max(at);
        }
    }

    /// 要睡下去等别的线程的回信了，等的时候发来的照样做
    pub fn wait_reply(&mut self) {
        self.waits_reply = true;
    }

    /// 等回信的醒了
    pub fn wake_reply(&mut self, at: u64) {
        self.waits_reply = false;
        self.served = self.served.max(at);
    }

    /// 最近一次取消息的时刻
    pub fn seen(&self) -> u64 {
        self.seen
    }

    /// 在问用户：结束会话的事（[`Event::EndSession`]）拿走了、又睡着等输入，是窗口过程开了对话框（文档「WM_QUERYENDSESSION」），等多久都不算
    /// 没响应。还没拿走的不算在问：只睡在 MsgWait 里、不取消息的线程永远不来拿
    pub fn asks_user(&self) -> bool {
        !self.left_unasked() && self.asleep.is_some_and(|look| look.some)
    }

    /// 结束会话的事放着，还没来拿：一直没取消息
    pub fn left_unasked(&self) -> bool {
        self.events.iter().any(|event| matches!(event, Event::EndSession { .. }))
    }

    /// 结束会话的事不用做了，放着没拿的撤掉。答有没有
    pub fn unask(&mut self) -> bool {
        let before = self.events.len();
        self.events.retain(|event| !matches!(event, Event::EndSession { .. }));
        self.events.len() < before
    }

    /// 睡着等消息，别的什么也不等：没有事在做。连着句柄一起等的不算（等另一条线程存完盘、一边等一边取消息，常这样写）
    pub fn only_waits(&self) -> bool {
        self.asleep.is_some_and(|look| look.some && !look.more)
    }

    /// 到 `now` 多久没取消息了，SendMessageTimeout 照这个看它有没有响应：正睡着等输入的是 0（`Window/thr_hung_idle`），
    /// 睡着只等投递的照样算（`thr_hung_waiting_posted`）
    pub fn quiet(&self, now: u64) -> u64 {
        if self.asleep.is_some_and(|look| look.some) {
            0
        } else {
            now.saturating_sub(self.seen)
        }
    }

    /// 同 [`Queue::quiet`]，底座自己的通知用的（ADR 0355）：只问来信有没有人做。等着别的线程回信的（文档「SendMessageW」）、
    /// 只等 QS_SENDMESSAGE 的，信一到就做，不算没响应
    pub fn silent(&self, now: u64) -> u64 {
        if self.waits_reply || self.asleep.is_some_and(|look| look.letters) {
            0
        } else {
            self.quiet(now).min(now.saturating_sub(self.served))
        }
    }

    /// 同 [`Queue::quiet`]，IsHungAppWindow 用的：输入要都看
    pub fn quiet_all(&self, now: u64) -> u64 {
        if self.asleep.is_some_and(|look| look.all) {
            0
        } else {
            now.saturating_sub(self.seen_all)
        }
    }

    /// 时间走到 `now`（取消息、问队列状态之前调）：有计时器刚到点，记成新来的 QS_TIMER
    pub fn tick(&mut self, now: Now) {
        let before = self.now.at;
        self.now = now;
        if self.timers.is_empty() || now.at < self.timer_floor || now.at <= before {
            return;
        }
        // GetQueueStatus：原来一个都没到、现在有了才记新。旧的还在就停，
        // 否则这一遍也找到了真正的最早时刻，后面空转的几圈不用再查。
        let mut first = u64::MAX;
        for timer in &self.timers {
            if timer.due <= before {
                return;
            }
            first = first.min(timer.due);
        }
        self.timer_floor = first;
        if first <= now.at {
            self.changed |= QS_TIMER;
        }
    }

    fn timer_due(&self) -> bool {
        self.now.at >= self.timer_floor && self.timers.iter().any(|t| t.due <= self.now.at)
    }

    /// 文档「SetTimer」：`hwnd`（完整句柄，线程计时器给 0）的 `id` 号，`elapse` 毫秒一次（夹到
    /// [`USER_TIMER_MINIMUM`]～[`USER_TIMER_MAXIMUM`]），从 [`Queue::tick`] 给的此刻算起。已经有同一个窗口、同一个号的，换成新的。
    /// 线程计时器的号和已有的都不一样（0 也算）时另给一个新号。答号
    pub fn set_timer(&mut self, hwnd: u32, id: u64, elapse: u32, callback: u64) -> u64 {
        let rate = u64::from(elapse.clamp(USER_TIMER_MINIMUM, USER_TIMER_MAXIMUM)) * 10_000;
        let mut timer = Timer { hwnd, id, rate, callback, due: self.now.at + rate };
        let empty = self.timers.is_empty();
        // SetTimer：只有给了在用的号才重设。窗口自己的 0 号也可以重设。
        let old =
            if hwnd == 0 && id == 0 { None } else { self.timers.iter_mut().find(|t| t.hwnd == hwnd && t.id == id) };
        if let Some(old) = old {
            *old = timer;
        } else {
            if hwnd == 0 {
                // SetTimer 失败答 0。先留出放计时器的地方，失败不占号、不改等待期限。
                if self.timers.try_reserve(1).is_err() {
                    return 0;
                }
                let Some(free) = self.thread_timer_ids.claim() else { return 0 };
                timer.id = free;
            }
            self.timers.push(timer);
        }
        // SetTimer：新建和重设都可能提前，包括另给号的线程计时器。
        if empty || timer.due < self.timer_floor {
            self.timer_floor = timer.due;
        }
        timer.id
    }

    /// 文档「KillTimer」：撤掉；没有这个计时器答 false。撤掉以后不再生成 WM_TIMER
    pub fn kill_timer(&mut self, hwnd: u32, id: u64) -> bool {
        let Some(index) = self.timers.iter().rposition(|t| t.hwnd == hwnd && t.id == id) else {
            return false;
        };
        self.timers.remove(index);
        if hwnd == 0 {
            self.thread_timer_ids.release(id);
        }
        true
    }

    /// 下一个计时器到点的时刻（GetMessage 最多等到这时候），插入符该闪、鼠标停够了的也算（[`Queue::chores_due`]）；都没有答 None
    pub fn next_due(&self) -> Option<u64> {
        self.timers.iter().map(|t| t.due).chain(self.chores_due()).min()
    }

    /// 微软 GetMessageW：只等本次能取的 WM_TIMER。到期但被滤掉的留下给下一次取。
    pub fn due_for_message(&self, filter: Filter, order: &impl PaintOrder) -> Option<u64> {
        if self.timers.is_empty() || !filter.wants(QS_TIMER) || !filter.numbers().contains(&WM_TIMER) {
            return self.chores_due();
        }
        if filter.window == Window::Any {
            return self.next_due();
        }
        // 算期限要看完所有计时器。多个号属于同一扇子窗时，查到的也复用。
        if let [timer] = self.timers.as_slice() {
            return self
                .chores_due()
                .into_iter()
                .chain(filter.takes_window(timer.hwnd, order).then_some(timer.due))
                .min();
        }
        let mut takes = filter.window_search(order);
        self.timers.iter().filter(|t| takes(t.hwnd)).map(|t| t.due).chain(self.chores_due()).min()
    }

    /// 微软 MsgWaitForMultipleObjectsEx：没要 QS_TIMER 或已经看过的不会再算新到。
    /// MWMO_INPUTAVAILABLE 和已经满足的输入在 wakes 里先判断。
    pub fn due_for_mask(&self, mask: u32) -> Option<u64> {
        if mask & QS_TIMER == 0 || self.timer_due() {
            self.chores_due()
        } else {
            self.next_due()
        }
    }

    /// 底座自己的事（插入符闪、鼠标停够了没有）最早什么时候要做；程序看不见，取消息、等消息时顺手做
    pub fn chores_due(&self) -> Option<u64> {
        self.caret.due().into_iter().chain(self.hover.due()).min()
    }

    /// 按编号要的 user32 2582 号（ScheduleDispatchNotification，twenty/dispatch.c）：窗口在投递的、输入的都取完以后，
    /// 抢在重画、计时器前面收一条 0x60。叫几回收几条；这时 GetQueueStatus 有 QS_SENDMESSAGE
    pub fn ask_notice(&mut self, hwnd: u32) {
        self.notices.push_back(hwnd);
        self.changed |= QS_SENDMESSAGE;
    }

    /// 轮到告诉的窗口。先问 [`Queue::take_queued`]，那边没有了才轮到它
    pub fn pop_notice(&mut self) -> Option<u32> {
        self.notices.pop_front()
    }

    /// 什么都没有、也没有事要做（消息循环空转的那一圈）：答 true，留下的痕迹和取空了一回一样——「新来的」清零，记下取过。
    /// 有任何一样都答 false、什么也不动，照平常的走
    pub fn idle(&mut self, at: u64, look: Look) -> bool {
        let nothing = self.posted.is_empty()
            && self.input.is_empty()
            && self.offered.is_none()
            && self.quit.is_none()
            && self.paint.is_empty()
            && self.timers.is_empty()
            && self.events.is_empty()
            && self.notices.is_empty()
            && self.chores_due().is_none();
        if nothing {
            self.changed &= QS_SENDMESSAGE;
            self.looked(at, look);
        }
        nothing
    }

    /// 照过滤条件取一条；`remove` 是 PM_REMOVE。先投递的，再 WM_QUIT，再输入的（`Window/queue_quit`、`tn_source_quit`）。没有可取的答 None。
    /// 看过的那几种「新来的」清零（文档「GetQueueStatus」，[`Filter::looks_at`]）
    pub fn take(&mut self, filter: Filter, remove: bool) -> Option<Message> {
        self.take_marked(filter, remove, &()).map(|(message, _)| message)
    }

    /// 最后取到的那条消息是哪种设备来的、谁送的（文档「INPUT_MESSAGE_SOURCE」）。只看不取的也算；投递的、WM_TIMER 是 (0, 0)；
    /// WM_PAINT、WM_QUIT 不改，还是上一条的（真 Windows 2025 的 `Window/tn_source_paint`、`tn_source_after`、`tn_source_peek`）
    /// `depth` 是此刻套着几层回调；和取的时候不一样的，正在做的是别人发来的消息，答 (0, 0)
    pub fn source(&self, depth: u32) -> (u32, u32) {
        if depth == self.source_depth {
            self.source
        } else {
            (0, 0)
        }
    }

    pub fn read_at(&mut self, depth: u32) {
        self.source_depth = depth;
    }

    /// 还没取走的 WM_INPUT 的句柄，先来的在前（GetRawInputBuffer）
    pub fn raw_input(&self) -> impl Iterator<Item = u64> + '_ {
        self.input.iter().filter(|(m, ..)| m.message == crate::raw_input::WM_INPUT).map(|(m, ..)| m.lparam)
    }

    /// 拿走头 `count` 条 WM_INPUT，别的消息不动
    pub fn drop_raw_input(&mut self, count: usize) {
        let mut left = count;
        self.retain_input(|m, _| {
            let take = left > 0 && m.message == crate::raw_input::WM_INPUT;
            left -= usize::from(take);
            !take
        });
    }

    fn remove_posted(&mut self, at: usize) -> Option<Message> {
        let (m, why) = self.posted.remove(at)?;
        self.typed = None;
        if m.message == crate::hotkey::WM_HOTKEY {
            self.hotkeys -= 1;
        }
        if why == Posted::Closing {
            self.close_taken = self.seen;
        }
        Some(m)
    }

    /// 微软「PeekMessageW」的 PM_REMOVE：写完 MSG，只取走刚看到的那条。两步之间不放队列锁。
    /// 真机 Window/timer_noremove_kill、timer_noremove_order：只看时新生成的 WM_TIMER
    /// 已排到投递队尾。原筛选排除了投递却看见 WM_TIMER，就只能是这一条。再筛会跳过它，
    /// 还可能把下一个到点的计时器取走。不能放宽筛选，前面可能另有程序自己投的 WM_TIMER。
    pub fn remove_seen(&mut self, filter: Filter, seen: &Message, input: bool) -> Option<(Message, bool)> {
        if input {
            // PK/peeked：字符可能正等另一扇子窗的键。只认刚看到的窗口再筛投递，
            // 会略过那个字符，误删其后的投递。两遍之间没放锁，输入里同窗同号
            // 的第一条就是刚才那条。VK_PACKET 写给程序时已去掉内部位，不能比 lParam。
            self.peeked_key = None;
            let at = self.input.iter().position(|(m, ..)| m.hwnd == seen.hwnd && m.message == seen.message)?;
            return self.read_input(at, true).map(|m| (m, true));
        }
        if seen.message == WM_TIMER && !filter.wants(QS_POSTMESSAGE) {
            let (last, _) = self.posted.back()?;
            if last != seen {
                return None;
            }
            return self.remove_posted(self.posted.len() - 1).map(|m| (m, false));
        }
        self.take_marked(filter, true, &Seen(seen))
    }

    /// 刚才只看的键、鼠标那一下。放开队列锁去问 WH_KEYBOARD、WH_MOUSE 以前留好，嵌套取消息会换掉它。
    pub fn peeked_key(&self) -> Option<KeyId> {
        self.peeked_key
    }

    /// 微软「KeyboardProc」和 Window/hook_keyboard_block：只丢掉钩子拦的这一下。
    /// 回调里取过了或窗口已经销毁就没有了。照常更新键状态，不把组字留给下一键。
    pub fn discard_key(&mut self, id: KeyId) {
        let Some(at) = self.input.iter().position(|(_, _, _, key, _)| *key == id) else { return };
        if self.read_input(at, true).is_some_and(|m| m.message == 0x100 && m.wparam == 0xe5) {
            self.selected_ime = None;
        }
    }

    /// 鼠标当指针给开着没有（`everywhere` 是整个进程的）。每次取消息以前都说一遍
    pub fn set_points(&mut self, everywhere: bool) {
        self.points = everywhere || self.points_here;
    }

    /// 这一条要不要当指针给：客户区的鼠标消息，不是系统补的，也不是排回来的那条
    fn turns(&self, &(ref m, _, origin, id, _): &Input) -> bool {
        self.points
            && origin != Origin::System
            && self.again != Some(id)
            && crate::input::kind(m.message) & (QS_MOUSEMOVE | QS_MOUSEBUTTON) != 0
    }

    /// 刚取走的这一条当指针给吗、是不是排回来的那条（取走了就不再记着）
    pub fn take_turn(&mut self) -> (bool, bool) {
        let Some(read) = self.read else { return (false, false) };
        let turns = self.turns(&read);
        let again = self.again.take_if(|id| *id == read.3).is_some();
        (turns, again)
    }

    /// 只看不取时给程序看的样子：第一条同一个窗口、同一号的要当指针给，答换好的；`pt` 是给程序看的屏幕坐标
    pub fn peek_turned(&self, seen: &Message, pt: (i32, i32)) -> Option<Message> {
        let read = self.input.iter().find(|(m, ..)| m.hwnd == seen.hwnd && m.message == seen.message)?;
        self.turns(read).then(|| self.pointer.clone().turn(&Message { pt, ..*seen }, false, 0))
    }

    /// 刚取走的那条当指针给出去了，给的是 `message`
    pub fn offer(&mut self, message: u32) {
        self.offered = self.read.map(|read| (read, message));
    }

    /// DefWindowProc 收到指针消息 `message`：正是给出去的那条，就把原来的鼠标消息排回队头
    /// （mouseptr.c 的 pass）。按下的交了，到松开为止那几条都不带 PRIMARY
    pub fn hand_back(&mut self, message: u32) -> bool {
        let Some((read, _)) = self.offered.take_if(|(_, given)| *given == message) else { return false };
        let kind = crate::input::kind(read.0.message);
        self.pointer.handed_back(message);
        self.again = Some(read.3);
        self.changed |= kind;
        if let Some(n) = self.input_counts.count(kind) {
            *n += 1;
        }
        if kind == QS_MOUSEBUTTON {
            self.keyboard.view().pending += 1;
        }
        self.input.push_front(read);
        true
    }

    /// 当指针给出去、程序自己收下了的那条：答原来的鼠标消息，它到此为止
    pub fn kept(&mut self) -> Option<Message> {
        self.offered.take().map(|((m, ..), _)| m)
    }

    fn read_input(&mut self, at: usize, remove: bool) -> Option<Message> {
        let read = if remove { self.input.remove(at)? } else { *self.input.get(at)? };
        let (mut taken, key, origin, id, extra) = read;
        self.extra = extra;
        if remove {
            self.read = Some(read);
        }
        if remove {
            self.input_counts.removed(taken.message);
        } else if matches!(taken.message, 0x100..=0x109 | 0x200..=0x20e) {
            self.peeked_key = Some(id);
        }
        if key == VK_PACKET {
            let (packet, lparam) = crate::input::packet_of(taken.lparam);
            self.packet = packet.or(self.packet);
            taken.lparam = lparam;
            self.peeked_packet =
                (!remove && packet.is_some() && matches!(taken.message, 0x100 | 0x104)).then_some(taken);
        }
        self.source = crate::input::source(taken.message, origin);
        if !remove {
            return Some(taken);
        }
        // 只有 post_ime 的键是 0。SendInput 送的 VK_PROCESSKEY 不拿走别人的字。
        if taken.message == 0x100 && taken.wparam == 0xe5 {
            self.selected_ime = if key == 0 {
                self.ime.iter().position(|i| i.hwnd == taken.hwnd).and_then(|i| self.ime.remove(i))
            } else {
                None
            };
        }
        if matches!(crate::input::kind(taken.message), QS_KEY | QS_MOUSEBUTTON) {
            let mut view = self.keyboard.view();
            view.pending -= 1;
            if let Some((vk, _)) = crate::input::moves(taken.message, key) {
                view.reveal(vk);
            }
            if let Some((vk, down)) = crate::input::take(&mut view.keys, taken.message, key) {
                view.known.set(vk, down);
            }
        }
        self.typed =
            (crate::input::kind(taken.message) == crate::input::QS_KEY).then_some((taken.message, taken.wparam as u8));
        Some(taken)
    }

    /// 和 [`Queue::take`] 一样，再答是不是从输入队列里取的（键盘鼠标；程序自己投递的鼠标消息不算，取的时候不做命中测试，ADR 0276）。
    /// 几个窗口都要画的，先画哪个问 `order`
    pub fn take_marked(&mut self, filter: Filter, remove: bool, order: &impl PaintOrder) -> Option<(Message, bool)> {
        self.take_queued(filter, remove, order).or_else(|| self.take_made(filter, remove, order))
    }

    /// [`Queue::take_marked`] 的前一半：真排着的，投递的、WM_QUIT、输入的
    pub fn take_queued(&mut self, filter: Filter, remove: bool, order: &impl PaintOrder) -> Option<(Message, bool)> {
        self.peeked_key = None;
        // 别的线程发来的还没做的，记号留着：取消息的人看过没有、放了锁再来取，中间刚到的这一封要是抹掉了，接着的
        // MsgWaitForMultipleObjects 不会醒，发的人一直等
        let looked = filter.looks_at();
        self.changed &= QS_SENDMESSAGE | !looked;
        // 真 Windows 的 PK/peeked。只在两条都符合过滤条件时让按下先走；
        // 只要字符的照常取，取走按下以后字符仍排在松开前面。
        let wants_post = filter.wants(QS_POSTMESSAGE);
        let posted = if wants_post { self.first_posted(&filter, order) } else { None };
        let before_char = self.peeked_packet.is_some_and(|key| {
            filter.wants(QS_KEY)
                && filter.takes(&key, order)
                && posted
                    .and_then(|at| self.posted.get(at))
                    .is_some_and(|(m, why)| *why == Posted::AfterPacket && m.hwnd == key.hwnd)
        });
        if wants_post && !before_char {
            if let Some(at) = posted {
                self.source = (0, 0);
                if !remove {
                    return Some((self.posted.get(at)?.0, false));
                }
                return self.remove_posted(at).map(|m| (m, false));
            }
            if let Some(code) = self.quit {
                if remove {
                    self.quit = None;
                }
                let quit =
                    Message { hwnd: 0, message: WM_QUIT, wparam: code as u32 as u64, lparam: 0, time: 0, pt: (0, 0) };
                return Some((quit, false));
            }
        }
        // Window/input_order_filtered：只排除整队都没有的种类。不限种类时仍照原序看所有消息。
        if !self.input.is_empty() && filter.wants(self.input_kinds()) {
            let mut takes = filter.window_search(order);
            let (first, last) = filter.numbers().into_inner();
            // 要当指针给的，两种号、两种 QS_ 位都要得到（mouseptr.c 的 peek）
            let as_pointer = first <= *crate::pointer::MESSAGES.end() && *crate::pointer::MESSAGES.start() <= last;
            if let Some(at) = self.input.iter().position(|input| {
                let (m, ..) = input;
                let turns = self.points && self.turns(input);
                let more = if turns { crate::pointer::QS_POINTER } else { 0 };
                (first <= m.message && m.message <= last || turns && as_pointer)
                    && filter.wants(crate::input::kind(m.message) | more)
                    && takes(m.hwnd)
            }) {
                return self.read_input(at, remove).map(|m| (m, true));
            }
        }
        None
    }

    /// [`Queue::take_marked`] 的后一半：取的时候才现做的，重画、计时器
    pub fn take_made(&mut self, filter: Filter, remove: bool, order: &impl PaintOrder) -> Option<(Message, bool)> {
        let looked = filter.looks_at();
        // Window/seam_peek_*：没有看重画的就不用锁窗口表排先后。WM_TIMER 的新来标记
        // 仍照原来的种类清，消息号只决定要不要查计时器。
        if looked & QS_PAINT != 0 {
            let now = self.now;
            let paint =
                |hwnd: u32| Message { hwnd, message: WM_PAINT, wparam: 0, lparam: 0, time: now.tick, pt: now.pt };
            // 有更新区的取走了也不从要画的里去掉：画完才去掉（`Window/paint_queue`）。只看轮到的那一个：只要一个窗口的，轮到的不是它、也不在它
            // 里面，就当没有（真 Windows 2025 的 `Window/last_filter_*`）
            if order.painted() {
                return None;
            }
            let next = match self.paint[..] {
                [] => None,
                [only] => Some(only),
                _ => order.first(&self.paint),
            };
            if let Some(hwnd) = next.filter(|&h| filter.takes_window(h, order)) {
                // 真 Windows 只看不取也用掉内部重画（taskpaint.c 的 `*/2`：头一回看得到，第二回就没有了）
                if order.take_internal(hwnd) {
                    self.set_paint(hwnd, false);
                }
                return Some((paint(hwnd), false));
            }
        }
        if !self.timers.is_empty()
            && self.now.at >= self.timer_floor
            && filter.wants(QS_TIMER)
            && filter.numbers().contains(&WM_TIMER)
        {
            let now = self.now;
            let mut takes = filter.window_search(order);
            // 先到点的先给；系统时钟同一格里到点的先给后设的，给过的排到最后（timerorder.c 的 same、due、turns_two）
            let due = self.timers.iter().enumerate().rev().filter(|(_, t)| t.due <= now.at && takes(t.hwnd));
            let (index, _) = due.min_by_key(|(_, t)| t.due / CLOCK_TICK)?;
            self.timers[..=index].rotate_right(1);
            let timer = &mut self.timers[0];
            // 从到点的那一刻接着算，不从取走算起（timerorder.c 的 anchor、after）
            timer.due += ((now.at - timer.due) / timer.rate + 1) * timer.rate;
            let message = timer.message(now);
            self.source = (0, 0);
            if !remove {
                self.posted.push_back((message, Posted::Ordinary));
            }
            return Some((message, false));
        }
        None
    }

    /// 文档「GetQueueStatus」「MsgWaitForMultipleObjectsEx」：高字和 MWMO_INPUTAVAILABLE 都看现在还在的。
    /// 已经撤掉的即使留着变化记号也不算。底座自己的唤醒另在 wakes 里判断。
    fn pending_kinds(&self) -> u32 {
        let posted = if self.quit.is_some() || !self.posted.is_empty() { QS_POSTMESSAGE } else { 0 };
        let hotkey = if self.hotkeys != 0 { QS_HOTKEY } else { 0 };
        let paint = if self.paint.is_empty() { 0 } else { QS_PAINT };
        let known = posted | hotkey | paint;
        // 空队列和只有投递的不用查输入计数。
        if self.timers.is_empty() && self.events.is_empty() && self.input.is_empty() && self.notices.is_empty() {
            return known;
        }
        let timer = if self.timer_due() { QS_TIMER } else { 0 };
        let sent = if self.has_sent() || !self.notices.is_empty() { QS_SENDMESSAGE } else { 0 };
        known | timer | sent | self.input_kinds()
    }

    /// 输入队列里有哪几种；鼠标当指针给的加上 QS_POINTER
    fn input_kinds(&self) -> u32 {
        let kinds = self.input_counts.kinds();
        if self.points && kinds & (QS_MOUSEMOVE | QS_MOUSEBUTTON) != 0 {
            kinds | crate::pointer::QS_POINTER
        } else {
            kinds
        }
    }

    /// 文档「GetQueueStatus」：高 16 位是队列里现在有的种类，低 16 位是上次问过以后新来、还在的；只答 `flags` 里的，
    /// 答过的那几种「新来的」清零
    pub fn status(&mut self, flags: u32) -> u32 {
        let pending = self.pending_kinds();
        // 投递的一条占两位（文档「GetQueueStatus」的 QS_ALLPOSTMESSAGE）；真 Windows：twenty/dispatch.c
        let both = |kinds: u32| if kinds & QS_POSTMESSAGE != 0 { kinds | QS_ALLPOSTMESSAGE } else { kinds };
        let now = both(pending) & flags;
        let changed = both(self.changed & pending) & flags;
        self.changed &= !flags;
        now << 16 | changed
    }

    /// MsgWaitForMultipleObjectsEx 该不该醒（文档「MsgWaitForMultipleObjectsEx」）：`mask` 里的种类上次问过队列以后新来过
    /// （GetMessage、PeekMessage、GetQueueStatus 算问过）；`available`（MWMO_INPUTAVAILABLE）时队列里有就醒，不管问没问过。
    /// QS_ALLPOSTMESSAGE 当投递的算。只看不清，问过的记号照旧
    pub fn wakes(&self, mask: u32, available: bool) -> bool {
        let mask = if mask & QS_ALLPOSTMESSAGE != 0 { mask | QS_POSTMESSAGE } else { mask };
        let now = self.pending_kinds() & mask;
        // 系统自己的事不记「新来过」：程序看不见它们，等 QS_SENDMESSAGE 的照样叫醒去做
        let own = self.events.iter().any(|e| !e.sent() && !(self.front_seen && !available && e.is_front()));
        (self.changed & now) != 0 || (available && now != 0) || (mask & QS_SENDMESSAGE != 0 && own)
    }

    /// 把一个窗口的投递消息、计时器都扔掉（窗口销毁时，文档「DestroyWindow」：它的消息不再取得到，计时器跟着撤掉）。
    /// 别的线程发给它、还没做的没人答了；有这样的答 true（要叫醒等着的）
    pub fn forget_window(&mut self, hwnd: u32) -> bool {
        let mut lost = false;
        self.pointer.forget(hwnd);
        self.events.retain(|event| match event {
            Event::Sent(letter) => {
                let gone = letter.forget_window(hwnd);
                lost |= gone;
                !gone
            }
            Event::Place(pos) => pos.hwnd != u64::from(hwnd),
            // 要激活的没了还留着，前面那件「前台换到别的线程去了」就当真做了，把还激活着的窗口摘掉（`Window/thr_front_late_kept*`）
            Event::DropFiles { hwnd: h, .. }
            | Event::Activate { hwnd: h, .. }
            | Event::Show { hwnd: h, .. }
            | Event::ForceMinimize(h)
            | Event::Screen(h, _)
            | Event::Room(h)
            | Event::Reframe { hwnd: h, .. } => *h != hwnd,
            _ => true,
        });
        self.notices.retain(|&h| h != hwnd);
        self.clear_ime(hwnd);
        // DestroyWindow：线程退出、父窗口连带销毁时可能没有换焦点通知。
        if self.composition.owner.is_some_and(|(window, _)| window == hwnd) {
            self.composition = Default::default();
        }
        if self.ime_window == hwnd {
            self.ime_window = 0;
        }
        self.retain_posted(|m, _| m.hwnd != hwnd);
        self.peeked_packet = self.peeked_packet.filter(|m| m.hwnd != hwnd);
        self.retain_input(|m, _| m.hwnd != hwnd);
        self.timers.retain(|t| t.hwnd != hwnd);
        if hwnd == 0 {
            self.thread_timer_ids = ThreadTimerIds::default();
        }
        self.paint.retain(|&h| h != hwnd);
        if self.move_size == hwnd {
            self.move_size = 0;
        }
        self.caret.forget_window(hwnd);
        self.hover.forget_window(hwnd);
        lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u32 = 0x0001_0010;
    const LOW: u32 = 0x8370;
    const MID: u32 = 0x8371;
    const HIGH: u32 = 0x8372;

    fn message(hwnd: u32, message: u32) -> Message {
        Message { hwnd, message, wparam: 0x42, lparam: 0x19, time: 7, pt: (3, -4) }
    }

    fn only(first: u32, last: u32) -> Filter {
        Filter { window: Window::Only(W), first, last, kinds: 0 }
    }

    /// 微软 GetKeyboardState、Window/input_*。按下和松开分在两条队列，
    /// 在第一条只看、取走、再在另一条取走，三步都要看见同一份 Shift。
    #[test]
    fn attached_keys_follow_removal_across_queues() -> Result<(), &'static str> {
        use crate::input::{VK_LSHIFT, VK_SHIFT};
        use crate::keyboard::{WM_KEYDOWN, WM_KEYUP};
        let desk = Desk::default();
        let mut queues = std::collections::HashMap::from([(1, Queue::default()), (2, Queue::default())]);
        Queue::reset_keys(&mut queues, &[1, 2], &desk);
        let mut one = queues.remove(&1).ok_or("第一条队列")?;
        let mut two = queues.remove(&2).ok_or("第二条队列")?;
        let post = |q: &mut Queue, what| {
            let _changing = desk.changing_keys();
            desk.hold(VK_LSHIFT, what == WM_KEYDOWN, false);
            q.catch_up_before(&desk, what, VK_LSHIFT);
            q.post_input(message(W, what), VK_LSHIFT);
        };
        let check = |q: &mut Queue, down| {
            q.catch_up(&desk);
            let keys = q.keys();
            assert_eq!([keys.down(VK_LSHIFT), keys.down(VK_SHIFT)], [down; 2]);
        };
        post(&mut one, WM_KEYDOWN);
        check(&mut two, false);
        assert!(one.take(only(0, 0), false).is_some());
        check(&mut two, false);
        post(&mut two, WM_KEYUP);
        assert!(one.take(only(0, 0), true).is_some());
        check(&mut two, true);
        check(&mut one, true);
        assert!(two.take(only(0, 0), true).is_some());
        check(&mut one, false);
        assert_eq!(one.keys().state(VK_SHIFT) & 1, 1);
        Ok(())
    }

    /// twenty/dispatch.c：告诉一声的在投递的后面、计时器和重画前面；在的时候看得到 QS_SENDMESSAGE，投递的占两位；
    /// 叫几回来几条，窗口没了就不来
    #[test]
    fn a_dispatch_notice_waits_for_the_posted_ones() {
        const ALL: u32 = QS_POSTMESSAGE | QS_ALLPOSTMESSAGE | QS_SENDMESSAGE;
        let mut q = Queue::default();
        q.ask_notice(W);
        q.ask_notice(W);
        assert_eq!(q.status(ALL), QS_SENDMESSAGE << 16 | QS_SENDMESSAGE);
        q.post(message(W, LOW));
        let posted = QS_POSTMESSAGE | QS_ALLPOSTMESSAGE;
        assert_eq!(q.status(ALL), (posted | QS_SENDMESSAGE) << 16 | posted);
        // 没问 QS_ALLPOSTMESSAGE 就看不到那一位
        assert_eq!(q.status(QS_POSTMESSAGE), QS_POSTMESSAGE << 16);
        assert!(!q.idle(0, Look { some: false, all: false, more: false, letters: false }));
        assert!(q.take_queued(only(0, 0), true, &()).is_some());
        assert!(q.take_queued(only(0, 0), true, &()).is_none());
        assert_eq!([q.pop_notice(), q.pop_notice(), q.pop_notice()], [Some(W), Some(W), None]);
        assert_eq!(q.status(ALL), 0);
        q.ask_notice(W);
        q.ask_notice(W + 1);
        q.forget_window(W);
        assert_eq!([q.pop_notice(), q.pop_notice()], [Some(W + 1), None]);
    }

    /// Window/input_wheel、destroy_queue、two/fore.c mod5。合并的滚轮只等一条，
    /// 销窗只扣自己的，余下那条还在时别从桌面提前补键。
    #[test]
    fn attached_keys_count_pending_buttons_until_removed() -> Result<(), &'static str> {
        use crate::input::{VK_LBUTTON, WM_LBUTTONDOWN, WM_MOUSEWHEEL};
        let desk = Desk::default();
        let mut one = Queue::default();
        one.post_input(message(W, WM_MOUSEWHEEL), 0);
        one.post_input(message(W, WM_MOUSEWHEEL), 0);
        let mut queues = std::collections::HashMap::from([(1, one), (2, Queue::default())]);
        Queue::reset_keys(&mut queues, &[1, 2], &desk);
        let mut one = queues.remove(&1).ok_or("第一条队列")?;
        let mut two = queues.remove(&2).ok_or("第二条队列")?;
        {
            let _changing = desk.changing_keys();
            desk.hold(VK_LBUTTON, true, false);
            two.post_input(message(W, WM_LBUTTONDOWN), 0);
            desk.hold(b'X', true, false);
        }
        one.forget_window(W);
        one.catch_up(&desk);
        assert!(!one.keys().down(b'X'));
        assert!(two.take(only(0, 0), true).is_some());
        assert!(one.keys().down(VK_LBUTTON));
        one.catch_up(&desk);
        assert!(one.keys().down(b'X'));
        Ok(())
    }

    /// 微软 PostMessageW、PeekMessageW、GetQueueStatus，Window/peek_keep、queue_quit。
    /// 用小额度走满队列，核对拒收后没有新热键，也不会挤掉原消息和退出码。
    #[test]
    fn full_queue_rejects_without_waking_and_reuses_removed_slots() -> Result<(), u32> {
        let mut q = Queue::default();
        let all = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let both = QS_POSTMESSAGE | QS_HOTKEY;
        let first = message(W, LOW);
        let mid = message(0, MID);
        let last = message(W + 1, HIGH);
        let hot = message(W, crate::hotkey::WM_HOTKEY);
        for m in [first, mid, last] {
            q.try_post(m, 3)?;
        }
        assert_eq!(q.take(all, false), Some(first));
        q.status(both);
        assert_eq!(q.try_post(hot, 3), Err(ERROR_NOT_ENOUGH_QUOTA));
        assert_eq!(q.status(both), QS_POSTMESSAGE << 16);
        assert!(!q.wakes(both, false));
        assert_eq!(q.take(only(LOW, LOW), true), Some(first));
        q.try_post(hot, 3)?;
        assert!(q.wakes(QS_HOTKEY, false));
        q.post_quit(37);
        q.forget_window(W);
        assert!(!q.wakes(QS_HOTKEY, true));
        q.try_post(first, 3)?;
        assert_eq!(q.try_post(hot, 3), Err(ERROR_NOT_ENOUGH_QUOTA));
        for m in [mid, last, first] {
            assert_eq!(q.take(all, true), Some(m));
        }
        assert_eq!(q.take(all, true).map(|m| (m.message, m.wparam)), Some((WM_QUIT, 37)));
        assert_eq!(q.take(all, true), None);
        Ok(())
    }

    /// 微软「PeekMessageW」「IsChild」：同一遍按父窗找，消息号合适才问父链。
    /// 两扇不相干的窗交替投递，各问一次就够。下一遍要重新问，不能沿用换父窗前的答案。
    #[test]
    fn posted_filter_checks_repeated_windows_once_per_search() {
        use std::cell::Cell;

        #[derive(Default)]
        struct Tree {
            checks: Cell<usize>,
            child: Cell<u32>,
        }
        impl PaintOrder for Tree {
            fn first(&self, _: &[u32]) -> Option<u32> {
                None
            }
            fn within(&self, hwnd: u32, parent: u32) -> bool {
                self.checks.set(self.checks.get() + 1);
                parent == W && hwnd == self.child.get()
            }
        }

        let tree = Tree::default();
        let mut q = Queue::default();
        let branch = only(MID, MID);
        let (a, b, c) = (W + 2, W + 4, W + 6);
        q.post(message(0, MID));
        q.post(message(c, LOW));
        for _ in 0..32 {
            q.post(message(a, MID));
            q.post(message(b, MID));
        }
        q.push_event(Event::Reframe { hwnd: W, quiet: true });
        assert!(q.has_due_in(Some(&branch), &tree));
        assert_eq!(tree.checks.replace(0), 2);
        assert_eq!(q.take_marked(branch, false, &tree), None);
        assert_eq!(tree.checks.replace(0), 2);
        tree.child.set(b);
        assert!(!q.has_due_in(Some(&branch), &tree));
        assert_eq!(q.take_marked(branch, false, &tree), Some((message(b, MID), false)));
        assert_eq!(q.remove_seen(branch, &message(b, MID), false), Some((message(b, MID), false)));
        assert_eq!(q.posted_count(), 65);

        // 低位相同、代数不同，不能把新窗口也跳过去。它前面还有一条消息号不合适的。
        let reused = a + 0x10000;
        tree.child.set(reused);
        q.post(message(reused, LOW));
        q.post(message(reused, HIGH));
        assert_eq!(q.take_marked(only(MID, HIGH), true, &tree), Some((message(reused, HIGH), false)));
    }

    /// 微软 PeekMessageW、GetMessageW、SetParent：输入和计时器也按当次父链找。
    /// 同一窗的记录只查一次。换父窗后，已积压的输入和计时器要立刻跟过去。
    #[test]
    fn repeated_input_and_timers_check_each_branch_once() {
        use std::cell::Cell;
        struct Tree(Cell<u32>, Cell<u32>);
        impl PaintOrder for Tree {
            fn first(&self, _: &[u32]) -> Option<u32> {
                None
            }
            fn within(&self, hwnd: u32, parent: u32) -> bool {
                self.0.set(self.0.get() + 1);
                parent == W && hwnd == self.1.get()
            }
        }
        let mut q = Queue::default();
        let tree = Tree(Cell::new(0), Cell::new(0));
        let (a, b) = (W + 2, W + 4);
        for id in 1..=64 {
            let hwnd = if id % 2 == 0 { b } else { a };
            q.set_timer(hwnd, id, 80 - id as u32, id);
            q.post_input(message(hwnd, 0x100), 0x42);
        }
        let timer = only(WM_TIMER, WM_TIMER);
        let key = only(0x100, 0x100);
        q.tick(Now { at: 800_000, ..Now::default() });
        assert_eq!(q.due_for_message(timer, &tree), None);
        assert_eq!(tree.0.replace(0), 2);
        for f in [key, timer] {
            assert_eq!(q.take_marked(f, true, &tree), None);
            assert_eq!(tree.0.replace(0), 2);
        }
        tree.1.set(b);
        assert_eq!(q.due_for_message(timer, &tree), Some(160_000));
        assert_eq!(tree.0.replace(0), 2);
        assert_eq!(q.take_marked(timer, true, &tree).map(|(m, _)| m.wparam), Some(64));
        assert_eq!(q.take_marked(key, true, &tree).map(|(m, _)| m.hwnd), Some(b));
        tree.1.set(a);
        assert_eq!(q.take_marked(timer, true, &tree).map(|(m, _)| m.wparam), Some(63));
        assert_eq!(q.take_marked(key, true, &tree).map(|(m, _)| m.hwnd), Some(a));
    }

    #[test]
    fn posted_filter_finds_first_match_after_wrap() {
        let mut q = Queue::default();
        q.post(message(W, LOW));
        while q.posted_count() < q.posted.capacity() {
            q.post(message(W + 2, MID));
        }
        assert_eq!(q.take(only(LOW, LOW), true), Some(message(W, LOW)));
        q.post(message(W, MID));
        assert!(!q.posted.as_slices().1.is_empty());
        assert_eq!(q.take(only(MID, MID), false), Some(message(W, MID)));
        assert_eq!(q.take(only(MID, MID), true), Some(message(W, MID)));
        assert_eq!(q.take(only(MID, MID), false), None);
    }

    /// KeyboardProc、Window/queue_quit：钩子投一条看起来一模一样的消息，再要求退出。
    /// 拦的只有输入。投递、退出码和另一条相同的输入仍按原来的先后取到。
    #[test]
    fn blocked_key_leaves_posts_quit_and_repeat() -> Result<(), &'static str> {
        let mut q = Queue::default();
        let down = message(W, crate::keyboard::WM_KEYDOWN);
        let all = only(0, 0);
        q.post_input(down, 0x42);
        q.post_input(down, 0x42);
        assert_eq!(q.take(all, false), Some(down));
        let id = q.peeked_key().ok_or("没有记住按键")?;
        q.post(down);
        q.post_quit(37);
        q.discard_key(id);
        assert!(q.keys().down(0x42));
        assert!(q.wakes(QS_POSTMESSAGE, false));
        assert_eq!(q.take_marked(all, true, &()), Some((down, false)));
        assert_eq!(q.peeked_key(), None);
        assert_eq!(q.take(all, true).map(|m| (m.message, m.wparam)), Some((WM_QUIT, 37)));
        assert_eq!(q.take_marked(all, true, &()), Some((down, true)));
        assert_eq!(q.take(all, true), None);
        Ok(())
    }

    /// KeyboardProc、PeekMessageW：内层取走、换焦点或销毁窗口，外层都不能再按原下标丢键。
    #[test]
    fn blocked_key_survives_nested_peek_and_retarget() -> Result<(), &'static str> {
        let mut q = Queue::default();
        let down = message(W, crate::keyboard::WM_KEYDOWN);
        let all = Filter { window: Window::Any, ..only(0, 0) };
        let peek = |q: &mut Queue| {
            assert_eq!(q.take(all, false), Some(down));
            q.peeked_key().ok_or("没有记住按键")
        };
        q.post_input(down, 0x42);
        q.post_input(down, 0x42);
        let first = peek(&mut q)?;
        assert_eq!(peek(&mut q)?, first);
        assert_eq!(q.take(all, true), Some(down));
        let second = peek(&mut q)?;
        assert_ne!(first, second);
        q.discard_key(first);
        assert_eq!(peek(&mut q)?, second);
        q.retarget_keys(W + 2);
        q.discard_key(second);
        assert!(!q.waits_for_input());
        assert_eq!(q.take(all, true), None);
        q.post_input(down, 0x42);
        let gone = peek(&mut q)?;
        q.forget_window(W);
        q.post_input(down, 0x42);
        q.discard_key(gone);
        assert_eq!(q.take(all, true), Some(down));
        Ok(())
    }

    /// KeyboardProc、ImmGetVirtualKey：拦下组字键，不向外留下对应文字，也不吞掉下一份。
    #[test]
    fn blocked_ime_key_discards_only_its_text() -> Result<(), &'static str> {
        use crate::imc::{Change, Stroke};
        let mut q = Queue::default();
        let key = Message { wparam: 0xe5, ..message(W, 0x100) };
        let edit = |unit| Stroke { hwnd: W, himc: 3, changes: vec![Change::Commit(vec![unit])] };
        q.post_ime(key, edit(0x4f60));
        q.post_ime(key, edit(0x597d));
        assert_eq!(q.take(only(0, 0), false), Some(key));
        q.discard_key(q.peeked_key().ok_or("没有记住按键")?);
        assert_eq!(q.take_ime(W), None);
        assert_eq!(q.take(only(0, 0), true), Some(key));
        assert_eq!(q.take_ime(W), Some(edit(0x597d)));
        Ok(())
    }

    #[test]
    fn ime_is_bound_to_the_removed_key() {
        use crate::imc::{Change, Stroke};
        let mut q = Queue::default();
        let key = Message { wparam: 0xe5, ..message(W, 0x100) };
        let edit =
            Stroke { hwnd: W, himc: 3, changes: vec![Change::Commit(vec![0x4f60]), Change::Mark(vec![0x3042], 1)] };
        let filter = only(0, 0);
        q.post_input(key, 0xe5);
        q.post_ime(key, edit.clone());
        assert_eq!(q.take(filter, true), Some(key));
        assert_eq!(q.take_ime(W), None);
        q.retarget_keys(W + 2);
        assert_eq!(q.take(filter, false), Some(key));
        assert_eq!(q.take_ime(W), None);
        assert_eq!(q.take(filter, true), Some(key));
        assert_eq!(q.take_ime(W), Some(edit.clone()));
        q.post_ime(key, edit);
        q.clear_ime(W);
        assert!(!q.waits_for_input());
        assert_eq!(q.take(filter, true), None);
    }

    fn letter(hwnd: u32) -> Arc<Letter> {
        Arc::new(Letter::new(hwnd, MID, 0, 0, &[], false, crate::letter::How::Wait, 7))
    }

    fn destroy_child(hwnd: u32, parent: u32, non_client: bool) -> Arc<Letter> {
        Arc::new(Letter::asking(hwnd, Act::DestroyChild { parent, non_client }, 7))
    }

    /// 微软「WM_DESTROY」「WM_NCDESTROY」、Window/destroy_tree。父线程不等了，孩子在第一遍里取信，
    /// 第二遍不能抢在孙子的 WM_DESTROY 之前。两封都已排好、第二封刚来，两种都要顾到。
    #[test]
    fn child_destroy_keeps_both_passes_in_order() {
        let all = only(0, 0);
        for early in [true, false] {
            let mut q = Queue::default();
            let first = destroy_child(W, 1, false);
            let last = Event::Sent(destroy_child(W, 1, true));
            q.push_event(Event::Sent(first.clone()));
            if early {
                q.push_event(last.clone());
            }
            assert_eq!(q.pop_event(None), Some(Event::Sent(first.clone())));
            q.begin(first);
            // 窗口过程自己还有一层，不能只看栈顶。
            q.begin(letter(W));
            if !early {
                q.push_event(last.clone());
            }
            for other in [letter(W), destroy_child(W + 1, 1, true), destroy_child(W, 2, true)] {
                q.push_event(Event::Sent(other.clone()));
                assert_eq!(q.pop_event(None), Some(Event::Sent(other)));
            }
            assert!(!q.has_due(None));
            q.push_event(Event::Reframe { hwnd: W + 1, quiet: true });
            assert_eq!(q.pop_event(Some(&all)), Some(Event::Reframe { hwnd: W + 1, quiet: true }));
            assert_eq!(q.pop_event(Some(&all)), None);
            assert!(!q.wakes(QS_SENDMESSAGE, true));
            assert_eq!(q.status(QS_SENDMESSAGE), 0);
            q.end();
            assert!(!q.has_due(Some(&all)));
            q.end();
            assert!(q.wakes(QS_SENDMESSAGE, false));
            assert!(q.has_due(None));
            assert_eq!(q.pop_event(None), Some(last));
            assert_eq!(q.pop_event(Some(&all)), None);
        }
    }

    /// ADR 0355、Window/destroy_queue：取信时窗口已销毁或线程退出，留着的第二遍也得撤掉。
    #[test]
    fn child_destroy_drops_pending_second_pass() {
        for exit in [false, true] {
            let mut q = Queue::default();
            let last = destroy_child(W, 1, true);
            q.begin(destroy_child(W, 1, false));
            q.push_event(Event::Sent(last.clone()));
            assert_eq!(q.pop_event(None), None);
            if exit {
                q.close();
            } else {
                assert!(q.forget_window(W));
                q.end();
            }
            assert_eq!(last.outcome(), crate::letter::Outcome::Lost);
            assert!(!q.has_due(Some(&only(0, 0))));
        }
    }

    #[test]
    fn file_drop_waits_for_its_window_and_has_a_limit() {
        let mut q = Queue::default();
        let mut data = crate::clipboard::convert::to_drop(&["C:/a".into()]);
        assert!(!q.queue_drop(W, data[..19].to_vec()));
        assert!(q.queue_drop(W, data.clone()));
        assert_eq!(q.pop_event(Some(&only(0x233, 0x233))), Some(Event::DropFiles { hwnd: W, data: data.clone() }));
        data.resize(crate::remote::LARGEST as usize, 0);
        for _ in 0..4 {
            assert!(q.queue_drop(W, data.clone()));
        }
        assert!(!q.queue_drop(W, data));
        q.forget_window(W);
        assert_eq!(q.pop_event(None), None);
    }

    /// 前台直接交了回来（真 Windows 的 `Window/thr_front_left_owned`）：还没轮到做的「失去激活」不做了，别的事照旧
    #[test]
    fn staying_active_drops_the_pending_deactivation() {
        let mut q = Queue::default();
        q.push_event(Event::Activate { hwnd: W, from: 0 });
        q.push_event(Event::Deactivate { to: 9 });
        q.stay_active();
        assert_eq!(q.pop_event(Some(&only(0, 0))), Some(Event::Activate { hwnd: W, from: 0 }));
        assert_eq!(q.pop_event(Some(&only(0, 0))), None);
    }

    /// 别的线程发来的（真 Windows 的 `Window/xsend_late`、`xsend_wait`）：GetQueueStatus、MsgWait 看得见 QS_SENDMESSAGE，
    /// 换前台这些系统自己的看不见、但照样叫醒
    /// 换前台的事能越过前面排着的先拿走，别的不动（`Window/focus_window` 偶尔答错就是差这个）
    #[test]
    fn activation_can_be_caught_up() {
        let mut q = Queue::default();
        assert_eq!(q.pop_activation(), None);
        q.push_event(Event::Sent(letter(W)));
        q.push_event(Event::Deactivate { to: 9 });
        assert!(!q.has_activation(), "失去激活的不算");
        q.push_event(Event::Activate { hwnd: W, from: 9 });
        assert!(q.has_activation());
        assert_eq!(q.pop_activation(), Some(Event::Deactivate { to: 9 }));
        assert_eq!(q.pop_activation(), Some(Event::Activate { hwnd: W, from: 9 }));
        assert_eq!(q.pop_activation(), None);
        assert!(matches!(q.pop_event(None), Some(Event::Sent(_))), "发来的消息还在");
        // 要激活的窗口没了，这件事跟着没了，别的窗口的留着
        q.push_event(Event::Activate { hwnd: W, from: 9 });
        q.forget_window(W + 2);
        assert!(q.has_activation());
        q.forget_window(W);
        assert!(!q.has_activation());
    }

    /// ADR 0324：只看不取、刚取走都还不能说不关。卡住的只撤我们自己放的那一条。
    #[test]
    fn quit_waits_for_input_after_removal() {
        let mut q = Queue::default();
        let m = message(W, crate::window::WM_SYSCOMMAND);
        let all = only(0, 0);
        q.post_for_quit(m);
        assert!(q.wakes(QS_POSTMESSAGE, false));
        q.looked(1, Look::ALL);
        assert_eq!(q.take(all, false), Some(m));
        assert!(!q.wakes(QS_POSTMESSAGE, false));
        assert!(q.wakes(QS_POSTMESSAGE, true));
        assert!(!q.after_close(0));
        assert!(q.after_close(crate::session::HUNG_AFTER));
        assert_eq!(q.take(all, true), Some(m));
        assert!(!q.wakes(QS_POSTMESSAGE, true));
        assert!(!q.after_close(0));
        q.looked(2, Look::ALL);
        assert!(q.after_close(0));
        q.post(m);
        q.post_for_quit(m);
        assert!(!q.after_close(0));
        q.cancel_close();
        assert_eq!(q.posted_count(), 1);
    }

    // 文档「GetQueueStatus」「MsgWaitForMultipleObjectsEx」：查过上一次位置后，
    // 又来了新位置，即使两次合成一条，也要让等新消息的线程醒来。
    #[test]
    fn coalesced_move_counts_as_new_input() {
        let mut q = Queue::default();
        let area = crate::metrics::Rect { left: 10, top: 20, right: 300, bottom: 400 };
        q.push_event(Event::Screen(W, Some(area)));
        q.status(QS_SENDMESSAGE);
        assert!(!q.wakes(QS_SENDMESSAGE, false));
        let latest = Event::Screen(W, Some(crate::metrics::Rect { left: 20, right: 500, ..area }));
        q.push_event(latest.clone());
        assert!(q.wakes(QS_SENDMESSAGE, false));
        assert_eq!(q.pop_event(None), Some(latest));
        assert_eq!(q.pop_event(None), None);
    }

    #[test]
    fn sent_messages_show_in_status() {
        let mut q = Queue::default();
        q.push_event(Event::Deactivate { to: 9 });
        assert_eq!(q.status(QS_SENDMESSAGE), 0);
        assert!(q.wakes(QS_SENDMESSAGE, false) && !q.wakes(QS_POSTMESSAGE, true));
        assert_eq!(q.pop_event(None), None);
        assert_eq!(q.pop_event(Some(&only(0, 0))), Some(Event::Deactivate { to: 9 }));
        q.push_event(Event::Sent(letter(W)));
        assert!(q.wakes(QS_SENDMESSAGE, false) && !q.wakes(QS_POSTMESSAGE, true));
        assert_eq!(q.status(QS_SENDMESSAGE), QS_SENDMESSAGE << 16 | QS_SENDMESSAGE);
        assert_eq!(q.status(QS_SENDMESSAGE), QS_SENDMESSAGE << 16);
        assert!(!q.wakes(QS_SENDMESSAGE, false) && q.wakes(QS_SENDMESSAGE, true));
    }

    /// 空转的那一圈和取空了一回留下的痕迹一样；有任何一样东西都不算空转
    #[test]
    fn an_idle_look_is_the_same_as_an_empty_take() {
        let now = |at| Now { at, ..Now::default() };
        let mut q = Queue::default();
        q.post(message(W, 0x400));
        assert!(!q.idle(5, Look::ALL) && q.seen() == 0, "有东西的不动");
        q.changed |= QS_SENDMESSAGE;
        q.forget_window(W);
        assert!(q.idle(7, Look::ALL));
        assert_eq!((q.changed, q.seen()), (QS_SENDMESSAGE, 7), "投递的记号清了，发来的留着");
        let busy: [fn(&mut Queue); 10] = [
            |q| q.post(message(0, 0x400)),
            |q| q.post(message(0, crate::hotkey::WM_HOTKEY)),
            |q| q.post_input_from(message(W, crate::raw_input::WM_INPUT), 0, Origin::Injected),
            |q| {
                _ = q.caret.create(W, 1, 8, crate::caret::Look::Solid);
                _ = q.caret.show(None, 0, 500);
            },
            |q| q.quit = Some(0),
            |q| {
                q.set_paint(W, true);
            },
            |q| q.post_input(message(W, 0x200), 0),
            |q| q.push_event(Event::Reframe { hwnd: W, quiet: true }),
            |q| _ = q.set_timer(W, 1, 1000, 0),
            |q| _ = q.hover.start(W, crate::hover::TME_HOVER, 400, Some((W, true)), (0, 0), 0),
        ];
        for fill in busy {
            let mut q = Queue::default();
            fill(&mut q);
            q.tick(now(1));
            assert!(!q.idle(9, Look::ALL) && q.seen() == 0);
        }
    }

    /// 只取发来的、只取投递的不换前台；这样取过一回，MsgWait 就不再为它醒，又来一件才醒（真 Windows 2025 的 `Window/out_front_late`）
    #[test]
    fn a_partial_look_leaves_the_front_change() {
        let mut q = Queue::default();
        let front = Event::Deactivate { to: 9 };
        let look = |kinds| Filter { kinds, ..only(0, 0) };
        q.push_event(front.clone());
        for kinds in [QS_SENDMESSAGE, QS_POSTMESSAGE] {
            assert!(q.wakes(QS_SENDMESSAGE, true));
            assert_eq!(q.pop_event(Some(&look(kinds))), None);
            assert!(!q.wakes(QS_SENDMESSAGE, false) && !q.has_due(Some(&look(kinds))));
        }
        q.push_event(front.clone());
        assert!(q.wakes(QS_SENDMESSAGE, false));
        // 别的系统的事照做
        q.push_event(Event::EndSession { step: 0, ending: None, flags: 0 });
        assert!(q.pop_event(Some(&look(QS_SENDMESSAGE))).is_some());
        assert_eq!(q.pop_event(Some(&look(0))), Some(front));
    }

    /// 只看几种的，别的种类照样算新来的（真 Windows 2025 的 `Window/seam_peek_*`：投递了一条、又有要画的，看一眼再问 GetQueueStatus）
    #[test]
    fn a_look_only_clears_what_it_looked_at() {
        const QS_ALLINPUT: u32 = 0x04FF;
        let all = QS_POSTMESSAGE | QS_PAINT;
        for (kinds, first, last, got, left) in [
            (QS_SENDMESSAGE, 0, 0, None, all),
            (QS_POSTMESSAGE, 0, 0, Some(0x8001), QS_PAINT),
            (QS_POSTMESSAGE, 0x7FF0, 0x7FF1, None, QS_PAINT),
            (QS_PAINT, 0, 0, Some(WM_PAINT), QS_POSTMESSAGE),
            (QS_PAINT, 0x7FF0, 0x7FF1, None, all),
            (0, 0, 0, Some(0x8001), 0),
            (0, 0x7FF0, 0x7FF1, None, QS_PAINT),
        ] {
            let mut q = Queue::default();
            q.post(message(W, 0x8001));
            q.set_paint(W, true);
            let filter = Filter { window: Window::Any, first, last, kinds };
            assert_eq!(q.take(filter, false).map(|m| m.message), got, "{filter:?}");
            assert_eq!(q.wakes(QS_ALLINPUT, false), left != 0, "{filter:?}");
            assert_eq!(q.status(all), all << 16 | left, "{filter:?}");
        }
    }

    /// 真 Windows 2025 的 Window/input_order：先问过按键，再投递，状态是 0x90008。
    /// 文档「MsgWaitForMultipleObjectsEx」：MWMO_INPUTAVAILABLE 仍能等到看过的按键。
    #[test]
    fn waiting_distinguishes_seen_input_from_a_new_post() {
        use crate::keyboard::WM_KEYDOWN;
        let mut q = Queue::default();
        q.post_input(message(W, WM_KEYDOWN), 0x41);
        assert_eq!(q.status(QS_KEY), QS_KEY << 16 | QS_KEY);
        q.post(message(W, MID));
        assert!(!q.wakes(QS_KEY, false));
        assert!(q.wakes(QS_KEY, true));
        assert!(q.wakes(QS_POSTMESSAGE, false));
        assert_eq!(q.status(QS_KEY | QS_POSTMESSAGE), 0x0009_0008);
        assert!(!q.wakes(QS_KEY | QS_POSTMESSAGE, false));
        assert_eq!(q.take(only(0, 0), true), Some(message(W, MID)));
        assert!(!q.wakes(QS_POSTMESSAGE, true));
        assert!(q.wakes(QS_KEY, true));
        assert_eq!(q.take(only(0, 0), true).map(|m| m.message), Some(WM_KEYDOWN));
        assert!(!q.wakes(QS_KEY, true));
    }

    /// 真机 Window/hk_match 的 0x88：快捷键既是热键也是投递。按 GetQueueStatus 分开查两位，
    /// 再按 PeekMessage、DestroyWindow 分别取走和撤掉，最后一条热键没了才不再唤醒。
    #[test]
    fn hotkeys_among_posts_survive_only_until_removed() {
        use crate::hotkey::WM_HOTKEY;
        let mut q = Queue::default();
        let both = QS_POSTMESSAGE | QS_HOTKEY;
        let hot = only(WM_HOTKEY, WM_HOTKEY);
        for i in 0..64 {
            q.post(message(W, MID + i));
        }
        q.post(message(W, WM_HOTKEY));
        q.post(message(W + 1, WM_HOTKEY));
        q.post(message(W + 1, WM_HOTKEY));
        q.post_for_quit(message(W, 0x112));
        q.cancel_close();
        assert_eq!(q.status(QS_POSTMESSAGE), QS_POSTMESSAGE << 16 | QS_POSTMESSAGE);
        assert!(q.wakes(QS_HOTKEY, false));
        assert_eq!(q.status(both), both << 16 | QS_HOTKEY);
        assert_eq!(q.take(hot, false), Some(message(W, WM_HOTKEY)));
        q.forget_window(W + 1);
        assert!(!q.wakes(QS_HOTKEY, false) && q.wakes(QS_HOTKEY, true));
        assert_eq!(q.status(both), both << 16);
        assert_eq!(q.take(hot, true), Some(message(W, WM_HOTKEY)));
        assert!(!q.wakes(QS_HOTKEY, true));
        assert_eq!(q.status(both), QS_POSTMESSAGE << 16);
        for i in 0..64 {
            assert_eq!(q.take(only(0, 0), true), Some(message(W, MID + i)));
        }
        assert_eq!(q.status(both), 0);
    }

    /// 文档「DestroyWindow」「GetQueueStatus」「MsgWaitForMultipleObjectsEx」：撤掉窗口的消息后，
    /// 留下的变化记号不能独自叫醒等待者。另一个窗口的按键仍是新来的。
    #[test]
    fn removed_work_does_not_wake_a_waiter() {
        use crate::input::{WM_LBUTTONDOWN, WM_MOUSEMOVE};
        use crate::raw_input::WM_INPUT;
        let mut q = Queue::default();
        q.set_timer(W, 1, 10, 0);
        q.tick(Now { at: 100_000, ..Now::default() });
        q.post(message(W, crate::hotkey::WM_HOTKEY));
        q.set_paint(W, true);
        for id in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_INPUT] {
            q.post_input(message(W, id), 0);
        }
        q.post_input(message(W + 1, crate::keyboard::WM_KEYDOWN), 0x41);
        let mut gone = 0;
        for kind in [QS_TIMER, QS_POSTMESSAGE, QS_HOTKEY, QS_PAINT, QS_MOUSEMOVE, QS_MOUSEBUTTON, QS_RAWINPUT] {
            assert!(q.wakes(kind, false), "{kind:x}");
            gone |= kind;
        }
        q.forget_window(W);
        assert!(!q.wakes(gone, false));
        assert!(!q.wakes(gone, true));
        assert_eq!(q.status(gone), 0);
        assert!(q.wakes(QS_KEY, false));
        assert_eq!(q.status(gone | QS_KEY), QS_KEY << 16 | QS_KEY);
    }

    /// 取消息的人看过没有该做的、放了锁，再回来取，中间刚来了一封：这一趟取空了也不能把记号抹掉，不然接着的
    /// MsgWaitForMultipleObjects 不醒，发的人一直等
    #[test]
    fn taking_nothing_does_not_hide_a_letter() {
        for event in [Event::Sent(letter(W)), Event::EndSession { step: 0, ending: Some(false), flags: 0 }] {
            let mut q = Queue::default();
            q.push_event(event);
            assert_eq!(q.take(only(0, 0), true), None);
            assert!(q.wakes(QS_SENDMESSAGE, false));
        }
    }

    /// 多久没取消息（真 Windows 2025，tools/ask-windows 一样样问的；`Window/thr_hung_*`）：睡在 GetMessage 里不算，醒来开始算；
    /// 睡在只等投递的 MsgWait 里照样算。IsHungAppWindow 要键盘、鼠标都看、不挑窗口，SendMessageTimeout 看得见一样就行
    #[test]
    fn waiting_for_input_is_not_quiet() {
        const SECOND: u64 = 10_000_000;
        let posted_only = Look::of_mask(QS_POSTMESSAGE | QS_SENDMESSAGE);
        let mut q = Queue::new(SECOND, &Desk::default());
        assert_eq!((q.quiet(4 * SECOND), q.quiet_all(4 * SECOND)), (3 * SECOND, 3 * SECOND));
        q.looked(2 * SECOND, Look::ALL);
        q.sleep(Look::ALL);
        assert_eq!((q.quiet(9 * SECOND), q.quiet_all(9 * SECOND)), (0, 0));
        q.wake(9 * SECOND);
        assert_eq!((q.quiet(10 * SECOND), q.quiet_all(10 * SECOND)), (SECOND, SECOND));
        q.looked(11 * SECOND, posted_only);
        q.sleep(posted_only);
        assert_eq!((q.quiet(20 * SECOND), q.quiet_all(20 * SECOND)), (9 * SECOND, 11 * SECOND));
        q.wake(20 * SECOND);
        assert_eq!(q.quiet(20 * SECOND), 9 * SECOND);
        // 只等按键的：SendMessageTimeout 当它有响应，IsHungAppWindow 不当
        q.sleep(Look::of_mask(QS_KEY));
        assert_eq!((q.quiet(20 * SECOND), q.quiet_all(20 * SECOND)), (0, 11 * SECOND));
        let look = |window, first, last, kinds| {
            let look = Look::of_filter(&Filter { window, first, last, kinds });
            (look.some, look.all)
        };
        assert_eq!(look(Window::Any, 0, 0, 0), (true, true));
        assert_eq!(look(Window::Only(W), 0, 0, 0), (true, false));
        assert_eq!(look(Window::Any, 0x100, 0x109, 0), (true, false));
        assert_eq!(look(Window::Any, 0x200, 0x20E, 0), (true, false));
        assert_eq!(look(Window::Any, 0x100, 0x20E, 0), (true, true));
        assert_eq!(look(Window::Any, 1, 0xFFFF, 0), (true, true));
        assert_eq!(look(Window::Any, 0x8005, 0x8005, 0), (false, false));
        assert_eq!(look(Window::Any, 0, 0, QS_POSTMESSAGE), (false, false));
        assert_eq!(look(Window::Any, 0, 0, 0x0407), (true, true));
    }

    #[test]
    fn a_dialog_during_end_session_asks_the_user() {
        let mut q = Queue::new(0, &Desk::default());
        q.push_event(Event::EndSession { step: 0, ending: None, flags: 0 });
        q.sleep(Look::ALL);
        assert!(!q.asks_user());
        assert!(q.pop_event(Some(&Filter { window: Window::Any, first: 0, last: 0, kinds: 0 })).is_some());
        assert!(q.asks_user());
        q.looked(1, Look::ALL);
        assert!(!q.asks_user());
    }

    /// 停环境时看它有没有事在做（ADR 0320）：睡着只等消息的没有；醒着的、连着句柄一起等的、只等投递来的都可能在存盘、在等存盘的
    #[test]
    fn waiting_for_messages_only_is_doing_nothing() {
        let mut q = Queue::new(0, &Desk::default());
        assert!(!q.only_waits());
        for (look, only) in [
            (Look::ALL, true),
            (Look::of_mask(0x04FF), true),
            (Look::of_mask(0x04FF).and(0), true),
            (Look::of_mask(0x04FF).and(1), false),
            (Look::of_mask(QS_POSTMESSAGE), false),
        ] {
            q.sleep(look);
            assert_eq!(q.only_waits(), only, "{look:?}");
            q.wake(1);
            assert!(!q.only_waits());
        }
        // 结束会话的事放着没来拿
        assert!(!q.left_unasked());
        q.push_event(Event::EndSession { step: 0, ending: None, flags: 0 });
        assert!(q.left_unasked());
        assert!(q.pop_event(Some(&Filter { window: Window::Any, first: 0, last: 0, kinds: 0 })).is_some());
        assert!(!q.left_unasked() && !q.unask(), "拿走了的撤不掉");
        q.push_event(Event::EndSession { step: 0, ending: None, flags: 0 });
        assert!(q.unask() && !q.left_unasked());
    }

    /// 带着自己的事件等消息的主循环，和离开它去等存盘的（ADR 0320）
    #[test]
    fn its_own_message_loop_from_before() {
        let mark =
            |thing: &Arc<u32>| -> Mark { Arc::downgrade(&(thing.clone() as Arc<dyn std::any::Any + Send + Sync>)) };
        let (wake, saved) = (Arc::new(1), Arc::new(2));
        let look = Look::ALL.and(1);
        let (loop_at, menu_at) = (0x10000, 0x8000);
        // 每睡一回过 10；窗口是 15 的时候关的
        let (mut at, closed) = (0, 15);
        let mut sleeps = |q: &mut Queue, look: Look, stack: u64, with: Option<Vec<Mark>>| {
            at += 10;
            let alike = |(a, b): (&Mark, &Mark)| std::ptr::addr_eq(a.as_ptr(), b.as_ptr());
            let same = |was: &[Mark]| {
                with.as_ref().is_some_and(|with| was.len() == with.len() && was.iter().zip(with).all(alike))
            };
            q.sleep_at(look, stack, at, same, || with.clone());
            at
        };
        let mut q = Queue::new(0, &Desk::default());
        sleeps(&mut q, look, loop_at, Some(vec![mark(&wake)]));
        assert!(q.keeps_looping(closed));
        // 菜单在更里面：睡在里面时不算，出来还是原来那个循环
        sleeps(&mut q, Look::ALL, menu_at, Some(vec![]));
        assert!(!q.keeps_looping(closed));
        sleeps(&mut q, look, loop_at, Some(vec![mark(&wake)]));
        assert!(q.keeps_looping(closed) && !q.only_waits());
        q.wake(1);
        assert!(!q.keeps_looping(closed), "醒着的不算");
        // 等线程、进程的，更里面等别的的，只看投递的，都不算
        sleeps(&mut q, look, loop_at, None);
        assert!(!q.keeps_looping(closed));
        sleeps(&mut q, look, menu_at, Some(vec![mark(&saved)]));
        assert!(!q.keeps_looping(closed));
        sleeps(&mut q, Look::of_mask(QS_POSTMESSAGE).and(1), loop_at, Some(vec![mark(&wake)]));
        assert!(!q.keeps_looping(closed));
        // 原处换了东西等：从头算，换回来也是。差不多深的也算原处
        for (stack, thing) in [(loop_at, &saved), (loop_at, &wake), (loop_at - 0x200, &wake), (loop_at + 0x200, &wake)]
        {
            let now = sleeps(&mut q, look, stack, Some(vec![mark(thing)]));
            assert!(!q.keeps_looping(now) && q.keeps_looping(now + 1), "{stack:x}");
        }
        q.sleep(look);
        assert!(!q.keeps_looping(u64::MAX));
    }

    /// 给自己投的还没取完，或者取走了正在做：还没回到消息循环里（ADR 0320）
    #[test]
    fn caught_up_after_posting_to_itself() {
        let mut q = Queue::new(0, &Desk::default());
        assert!(!q.caught_up());
        q.sleep(Look::ALL);
        assert!(q.caught_up());
        q.post(message(W, LOW));
        assert!(!q.caught_up());
        q.looked(1, Look::ALL);
        assert!(q.take(only(0, 0), true).is_some() && !q.caught_up());
        q.sleep(Look::ALL.and(1));
        assert!(q.caught_up());
    }

    /// 窗口没了、线程没了：没做的、做到一半的都没人答了，发的人不能一直等
    #[test]
    fn letters_are_lost_with_the_window_or_thread() {
        use crate::letter::Outcome;
        let mut q = Queue::default();
        let (gone, kept, handling) = (letter(W), letter(W + 1), letter(W + 1));
        for l in [&gone, &kept] {
            q.push_event(Event::Sent(l.clone()));
        }
        q.push_event(Event::Show { hwnd: W, command: 5 });
        q.push_event(Event::ForceMinimize(W));
        q.push_event(Event::Place(WindowPos { hwnd: W.into(), after: 0, x: 0, y: 0, cx: 0, cy: 0, flags: 0 }));
        q.push_event(Event::Reframe { hwnd: W, quiet: true });
        assert!(q.forget_window(W) && !q.forget_window(W));
        assert_eq!(q.events.len(), 1);
        assert_eq!((gone.outcome(), kept.outcome()), (Outcome::Lost, Outcome::Pending));
        assert!(handling.start());
        q.begin(handling.clone());
        assert_eq!(q.current(), Some(&handling));
        q.close();
        assert_eq!((kept.outcome(), handling.outcome()), (Outcome::Lost, Outcome::Lost));
        assert!(!q.has_due(Some(&only(0, 0))) && q.current().is_none());
    }

    fn name_change(child: i32) -> Event {
        let what = crate::win_event::Happened {
            event: crate::win_event::EVENT_OBJECT_NAMECHANGE,
            hwnd: W,
            object: 0,
            child,
            process: 1,
            thread: 1,
            time: 0,
        };
        Event::Happened { hook: 3, what }
    }

    /// 窗口事件（真 Windows 2025 的 `Events/when`）：等 QS_SENDMESSAGE 的叫得醒，等答的时候、投递的没取完、只看按键的时候不做；
    /// 不取消息的线程不会一直攒
    #[test]
    fn window_events_wait_for_an_empty_look() {
        let mut q = Queue::default();
        let happened = || name_change(0);
        q.push_event(happened());
        q.post(message(W, MID));
        let any = only(0, 0);
        assert!(q.wakes(QS_SENDMESSAGE, false));
        assert_eq!(q.status(QS_SENDMESSAGE), QS_SENDMESSAGE << 16 | QS_SENDMESSAGE);
        // 问过了、还没送的，照样叫醒（`when` 的 wait=0）
        assert!(q.wakes(QS_SENDMESSAGE, false) && !q.wakes(QS_PAINT, false));
        assert!(!q.has_due(None) && !q.has_due(Some(&any)));
        assert!(q.take(any, true).is_some());
        assert!(!q.has_due(Some(&Filter { kinds: QS_PAINT, ..any })));
        assert_eq!(q.pop_event(Some(&any)), Some(happened()));
        for _ in 0..MOST_HAPPENED + 5 {
            q.push_event(happened());
        }
        assert_eq!(q.events.len(), MOST_HAPPENED);
    }

    /// Events/when、threads 和文档「SendMessageCallbackW」：送窗口事件期间来了信要让路。
    /// 等回信时跳过的回调和输入法，回到取消息时仍在投递和窗口事件之前。
    #[test]
    fn sent_during_window_events_still_goes_first() {
        let mut q = Queue::default();
        let all = only(0, 0);
        for i in 1..=128 {
            q.push_event(name_change(i));
        }
        assert_eq!(q.pop_event(Some(&all)), Some(name_change(1)));
        let reply = Event::Replied { callback: 2, hwnd: W, message: MID, data: 0, result: 0 };
        let ime = Event::Ime(crate::imc::Stroke { hwnd: W, himc: 3, changes: Vec::new() });
        let sent = Event::Sent(letter(W));
        q.push_event(reply.clone());
        q.push_event(ime.clone());
        q.push_event(sent.clone());
        q.post(message(W, MID));
        assert!(q.has_due(None));
        assert_eq!(q.pop_event(None), Some(sent));
        assert_eq!(q.pop_event(None), None);
        assert!(q.has_due(Some(&all)));
        assert_eq!(q.pop_event(Some(&all)), Some(reply));
        assert_eq!(q.pop_event(Some(&all)), Some(ime));
        assert_eq!(q.pop_event(Some(&all)), None);
        assert_eq!(q.take(all, true), Some(message(W, MID)));
        for i in 2..=128 {
            assert_eq!(q.pop_event(Some(&all)), Some(name_change(i)));
        }
        assert!(!q.has_due(Some(&all)));
    }

    /// 真 Windows 2025：发来的先做，投递的取完了才轮到不等的挪窗口、换前台；过滤条件里没有投递的可取也轮到
    #[test]
    fn events_wait_for_posted_messages() {
        let mut q = Queue::default();
        let (show, sent) = (Event::Show { hwnd: W, command: 5 }, Event::Sent(letter(W)));
        let replied = Event::Replied { callback: 1, hwnd: W, message: MID, data: 0, result: 0 };
        for e in [&show, &replied, &sent] {
            q.push_event(e.clone());
        }
        q.post(message(W, MID));
        let any = only(0, 0);
        assert_eq!(q.pop_event(None), Some(sent));
        assert_eq!(q.pop_event(None), None);
        assert_eq!(q.pop_event(Some(&any)), Some(replied));
        assert!(!q.has_due(Some(&any)) && q.has_due(Some(&only(LOW, LOW))));
        assert!(q.has_due(Some(&Filter { kinds: QS_PAINT, ..any })));
        q.take(any, true);
        assert_eq!(q.pop_event(Some(&any)), Some(show));
    }

    /// WM_INPUTLANGCHANGEREQUEST 由窗口过程接受或拒绝。只看按键、只看不取，都还没有问到窗口。
    #[test]
    fn layout_waits_until_the_request_is_taken() {
        let mut q = Queue::default();
        let request = message(W, 0x50);
        q.post(request);
        q.push_event(Event::LayoutReady(request.lparam));
        let all = only(0, 0);
        assert_eq!(q.pop_event(None), None);
        assert_eq!(q.take(all, false), Some(request));
        assert_eq!(q.pop_event(Some(&only(0x100, 0x109))), None);
        assert_eq!(q.pop_event(Some(&all)), None);
        assert_eq!(q.take(all, true), Some(request));
        assert_eq!(q.pop_event(Some(&all)), Some(Event::LayoutReady(request.lparam)));
    }

    /// 插入符该闪、鼠标停够了也叫醒 GetMessage；窗口没了都不算了
    #[test]
    fn chores_wake_the_wait() {
        let mut q = Queue::default();
        assert_eq!((q.next_due(), q.chores_due()), (None, None));
        q.set_timer(W, 1, 100, 0);
        q.caret.create(W, 1, 1, crate::caret::Look::Solid);
        q.caret.show(None, 0, 50).unwrap();
        assert_eq!(q.next_due(), Some(500_000));
        q.hover.start(W, crate::hover::TME_HOVER, 20, Some((W, true)), (0, 0), 0);
        assert_eq!((q.next_due(), q.chores_due()), (Some(200_000), Some(200_000)));
        q.forget_window(W);
        assert_eq!(q.next_due(), None);
    }

    #[test]
    fn no_remove_keeps_it() {
        let mut q = Queue::default();
        q.post(message(W, MID));
        assert_eq!(q.take(only(MID, MID), false), Some(message(W, MID)));
        assert_eq!(q.take(only(MID, MID), false), Some(message(W, MID)));
        assert_eq!(q.take(only(MID, MID), true), Some(message(W, MID)));
        assert_eq!(q.take(only(MID, MID), false), None);
    }

    #[test]
    fn posted_range_agrees_with_individual_messages_at_both_ends() {
        let edges = [0, 1, WM_PAINT, MID, u32::MAX - 1, u32::MAX];
        for number in edges {
            let m = message(W, number);
            let mut q = Queue::default();
            q.post(m);
            for first in edges {
                for last in edges {
                    let filter = only(first, last);
                    let expected = (first == 0 && last == 0) || (first..=last).contains(&number);
                    assert_eq!(filter.takes(&m, &()), expected);
                    assert_eq!(q.take(filter, false), expected.then_some(m));
                }
            }
        }
    }

    #[test]
    fn range_skips_without_dropping() {
        let mut q = Queue::default();
        for m in [LOW, HIGH, MID] {
            q.post(message(W, m));
        }
        assert_eq!(q.take(only(MID, HIGH), true).map(|m| m.message), Some(HIGH));
        assert_eq!(q.take(only(MID, HIGH), true).map(|m| m.message), Some(MID));
        assert_eq!(q.take(only(MID, HIGH), true), None);
        assert_eq!(q.take(only(LOW, HIGH), true).map(|m| m.message), Some(LOW));
        assert_eq!(q.take(only(0, 0), false), None);
    }

    #[test]
    fn window_filters() {
        let mut q = Queue::default();
        q.post(message(0, LOW));
        q.post(message(W, MID));
        q.post(message(W + 1, HIGH));
        let any = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let thread = Filter { window: Window::ThreadOnly, ..any };
        assert_eq!(q.take(only(0, 0), false).map(|m| m.message), Some(MID));
        assert_eq!(q.take(thread, false).map(|m| m.message), Some(LOW));
        assert_eq!(q.take(any, false).map(|m| m.message), Some(LOW));
    }

    #[test]
    fn quit_comes_last_and_ignores_the_range() {
        let mut q = Queue::default();
        q.post_quit(37);
        q.post(message(W, LOW));
        let any = |first, last| Filter { window: Window::Any, first, last, kinds: 0 };
        // 投递的还有就先给投递的
        assert_eq!(q.take(any(0, 0), true).map(|m| m.message), Some(LOW));
        let quit = Message { hwnd: 0, message: WM_QUIT, wparam: 37, lparam: 0, time: 0, pt: (0, 0) };
        assert_eq!(q.take(any(MID, HIGH), false), Some(quit));
        assert_eq!(q.take(any(MID, HIGH), false), Some(quit));
        assert_eq!(q.take(any(MID, HIGH), true), Some(quit));
        assert_eq!(q.take(any(WM_QUIT, WM_QUIT), false), None);
    }

    #[test]
    fn negative_exit_codes_are_sign_kept_in_the_low_half() {
        let mut q = Queue::default();
        q.post_quit(-1);
        let any = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        assert_eq!(q.take(any, true).map(|m| m.wparam), Some(0xffff_ffff));
    }

    #[test]
    fn status_reports_now_and_new() {
        let mut q = Queue::default();
        assert_eq!(q.status(QS_POSTMESSAGE), 0);
        q.post(message(W, LOW));
        assert_eq!(q.status(QS_POSTMESSAGE), QS_POSTMESSAGE << 16 | QS_POSTMESSAGE);
        // 问过一次，「新来的」没了，「现在有」还在
        assert_eq!(q.status(QS_POSTMESSAGE), QS_POSTMESSAGE << 16);
        // 没问的种类不答
        assert_eq!(q.status(0x0010), 0);
        q.post(message(W, MID));
        let _ = q.take(only(LOW, LOW), false);
        assert_eq!(q.status(QS_POSTMESSAGE), QS_POSTMESSAGE << 16);
        q.forget_window(W);
        assert_eq!(q.status(QS_POSTMESSAGE), 0);
    }

    #[test]
    fn msg_layout() {
        let m =
            Message { hwnd: W, message: MID, wparam: 0x1122_3344_5566_7788, lparam: 0x99, time: 0xabcd, pt: (-5, 600) };
        let b = m.to_bytes();
        assert_eq!(u64::from_le_bytes(b[0..8].try_into().unwrap()), u64::from(W));
        assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()), MID);
        assert_eq!(u64::from_le_bytes(b[16..24].try_into().unwrap()), 0x1122_3344_5566_7788);
        assert_eq!(u64::from_le_bytes(b[24..32].try_into().unwrap()), 0x99);
        assert_eq!(u32::from_le_bytes(b[32..36].try_into().unwrap()), 0xabcd);
        assert_eq!(i32::from_le_bytes(b[36..40].try_into().unwrap()), -5);
        assert_eq!(i32::from_le_bytes(b[40..44].try_into().unwrap()), 600);
        assert_eq!(&b[44..48], &[0u8; 4]);
        assert_eq!(Message::from_bytes(&b), m);
    }

    /// `Window/od_source`、`od_rawbuffer`、`hk_match`：取走的那条是哪来的；一批拿走原始输入，按键留着；WM_HOTKEY 算两种
    #[test]
    fn raw_input_can_be_taken_in_a_batch_and_messages_know_their_source() {
        use crate::input::{QS_KEY, QS_RAWINPUT};
        use crate::keyboard::WM_KEYDOWN;
        use crate::raw_input::WM_INPUT;
        let any = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let mut q = Queue::default();
        assert_eq!(q.source(0), (0, 0));
        for (handle, up) in [(4, false), (8, true)] {
            q.post_input_from(Message { lparam: handle, ..message(W, WM_INPUT) }, 0, Origin::Injected);
            q.post_input_from(message(W, if up { WM_KEYDOWN + 1 } else { WM_KEYDOWN }), 0x41, Origin::Injected);
        }
        assert_eq!(q.status(QS_KEY | QS_RAWINPUT) >> 16, QS_KEY | QS_RAWINPUT, "等输入的醒得过来");
        assert_eq!(q.raw_input().collect::<Vec<_>>(), [4, 8]);
        q.drop_raw_input(1);
        assert_eq!(q.raw_input().collect::<Vec<_>>(), [8]);
        assert!(q.waits_for_input());
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_KEYDOWN));
        assert_eq!(q.source(0), (1, 2), "键盘，程序送的");
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_INPUT));
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_KEYDOWN + 1));
        q.post_input(message(W, crate::input::WM_MOUSEMOVE), 0);
        assert!(!q.waits_for_input());
        q.take(any, true);
        assert_eq!(q.source(0), (2, 1), "鼠标，真的");
        q.post(message(W, crate::hotkey::WM_HOTKEY));
        assert_eq!(q.status(u32::MAX) >> 16, QS_POSTMESSAGE | QS_ALLPOSTMESSAGE | QS_HOTKEY);
        q.take(any, true);
        assert_eq!(q.source(0), (0, 0), "投递的不是输入");
    }

    /// 按键以后取到的（真 Windows 2025 的 `Window/tn_source_paint`、`tn_source_after`、`tn_source_peek`）：WM_TIMER、投递的不是输入，
    /// 只看了看的也算；WM_PAINT、WM_QUIT 不改，还是按键的。WM_QUIT 在按键前面（`tn_source_quit`）；系统补的鼠标移动是 (0, 4)，
    /// 合并了的算后来那次的
    #[test]
    fn messages_made_on_the_way_are_not_input() {
        use crate::input::WM_MOUSEMOVE;
        use crate::keyboard::WM_KEYDOWN;
        let any = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let mut q = Queue::default();
        let after_a_key = |q: &mut Queue, want: u32, looked: (u32, u32), make: &dyn Fn(&mut Queue)| {
            for look in [true, false] {
                q.post(message(W, MID));
                assert_eq!(q.take(any, true).map(|m| m.message), Some(MID));
                assert_eq!((q.source(0), q.typed()), ((0, 0), None), "上一轮的按键不算刚取走的了");
                q.post_input_from(message(W, WM_KEYDOWN), 0x41, Origin::Injected);
                assert_eq!(q.take(any, false).map(|m| m.message), Some(WM_KEYDOWN));
                assert_eq!(q.source(0), (1, 2), "只看了看按键");
                q.take(any, true);
                make(q);
                assert_eq!(q.take(any, !look).map(|m| m.message), Some(want));
                assert_eq!(q.source(0), looked, "{want:x} 只看 {look}");
                if look {
                    q.take(any, true);
                }
            }
        };
        after_a_key(&mut q, WM_PAINT, (1, 2), &|q| {
            q.set_paint(W, true);
        });
        q.set_paint(W, false);
        after_a_key(&mut q, WM_QUIT, (1, 2), &|q| q.post_quit(3));
        after_a_key(&mut q, MID, (0, 0), &|q| {
            q.post(message(W, MID));
        });
        q.set_timer(W, 7, 10, 0);
        let at = std::cell::Cell::new(0);
        after_a_key(&mut q, WM_TIMER, (0, 0), &|q| {
            at.set(at.get() + 1_000_000_000);
            q.tick(Now { at: at.get(), ..Now::default() });
        });
        q.kill_timer(W, 7);
        q.post_input_from(message(W, WM_KEYDOWN), 0x42, Origin::Injected);
        q.post_quit(3);
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_QUIT));
        assert_eq!(q.source(0), (0, 0), "按键还没取");
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_KEYDOWN));

        q.post_input_from(message(W, WM_MOUSEMOVE), 0, Origin::Injected);
        q.post_input_from(message(W, WM_MOUSEMOVE), 0, Origin::System);
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_MOUSEMOVE));
        assert_eq!(q.source(0), (0, 4));
        assert_eq!(q.take(any, true), None);
    }

    /// 连着的鼠标移动、滚轮合并（真 Windows 的 `input_two_moves`、`input_wheel`、`input_wheel_twice`）；中间隔着别的、别的窗口的不合
    #[test]
    fn moves_and_wheels_merge_with_the_last_one() {
        use crate::input::{WM_MOUSEMOVE, WM_MOUSEWHEEL};
        let any = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let at = |kind, wparam, lparam| Message { wparam, lparam, ..message(W, kind) };
        let mut q = Queue::default();
        q.post_input(at(WM_MOUSEMOVE, 0, 0x0014_000A), 0);
        q.post_input(at(WM_MOUSEMOVE, 0, 0x0019_0014), 0);
        q.post_input(at(WM_MOUSEWHEEL, 120 << 16, 0), 0);
        q.post_input(at(WM_MOUSEWHEEL, 0xFF88 << 16, 0), 0);
        q.post_input(at(WM_MOUSEWHEEL, 120 << 16, 0), 0);
        q.post_input(at(WM_MOUSEWHEEL, 120 << 16, 0), 0);
        q.post_input(Message { hwnd: W + 2, ..at(WM_MOUSEWHEEL, 120 << 16, 0) }, 0);
        let got: Vec<(u32, u64, u64)> =
            std::iter::from_fn(|| q.take(any, true)).map(|m| (m.message, m.wparam, m.lparam)).collect();
        assert_eq!(got, [(WM_MOUSEMOVE, 0, 0x0019_0014), (WM_MOUSEWHEEL, 240 << 16, 0), (WM_MOUSEWHEEL, 120 << 16, 0)]);
    }

    /// 输入另排一队（ADR 0271）：投递的先取；PM_QS_* 只要哪几种；GetQueueStatus 认得输入的几种；取走按键时这条线程看到的键才变
    #[test]
    fn input_comes_after_posted_and_updates_the_threads_keys() {
        use crate::input::{QS_KEY, QS_MOUSEBUTTON, WM_LBUTTONDOWN};
        use crate::keyboard::WM_KEYDOWN;
        let any = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let mut q = Queue::default();
        q.post_input(
            Message { message: WM_KEYDOWN, wparam: 0x41, lparam: 0x001E_0001, ..message(W, WM_KEYDOWN) },
            0x41,
        );
        q.post(message(W, MID));
        assert_eq!(q.status(QS_KEY | QS_POSTMESSAGE), (QS_KEY | QS_POSTMESSAGE) << 16 | QS_KEY | QS_POSTMESSAGE);
        // 只要输入的：投递的那条不动
        let keys_only = Filter { kinds: QS_KEY, ..any };
        assert_eq!(q.take(keys_only, false).map(|m| m.message), Some(WM_KEYDOWN));
        assert!(!q.keys().down(0x41), "没取走，线程看到的键不变");
        assert_eq!(q.take(any, true).map(|m| m.message), Some(MID));
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_KEYDOWN));
        assert!(q.keys().down(0x41));
        assert_eq!(q.keys().state(0x41) & 1, 1);
        // 只要投递的：输入的不给
        q.post_input(message(W, WM_LBUTTONDOWN), 0);
        let posted_only = Filter { kinds: QS_POSTMESSAGE, ..any };
        assert_eq!(q.take(posted_only, true), None);
        assert_eq!(q.status(QS_MOUSEBUTTON) >> 16, QS_MOUSEBUTTON);
        // 退出在投递的后面、输入的前面（`Window/tn_source_quit`）
        q.post(message(W, MID));
        q.post_quit(3);
        assert_eq!(q.take(any, true).map(|m| m.message), Some(MID));
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_QUIT));
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_LBUTTONDOWN));
    }

    /// 计时器（ADR 0273）：到点前没有；到点不取也只有一条，取走以后从取走那一刻重新算；PM_NOREMOVE 留着；投递的先取；
    /// 只要输入的、范围外的取不到；同一个号再设换成新的；线程计时器另给号、再设同一个号还是它；撤掉、窗口销毁以后没有
    #[test]
    fn paint_comes_after_posted_before_timers_and_stays_until_painted() {
        const MS: u64 = 10_000;
        let any = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let mut q = Queue::default();
        q.tick(Now { at: 1000 * MS, tick: 1000, pt: (1, 2) });
        q.set_timer(W, 7, 10, 0);
        q.tick(Now { at: 1100 * MS, tick: 1100, pt: (1, 2) });
        assert_eq!(q.status(QS_PAINT), 0);
        assert!(q.set_paint(W, true));
        assert!(!q.set_paint(W, true), "早排着了，不用再叫一回");
        assert_eq!(q.status(QS_PAINT), QS_PAINT << 16 | QS_PAINT);
        q.post(message(W, MID));
        let paint = Message { hwnd: W, message: WM_PAINT, wparam: 0, lparam: 0, time: 1100, pt: (1, 2) };
        assert_eq!(q.take(any, true), Some(message(W, MID)), "投递的先");
        assert_eq!(q.take(any, true), Some(paint));
        assert_eq!(q.take(any, true), Some(paint), "取走了还在");
        assert_eq!(q.take(only(WM_PAINT, WM_PAINT), true), Some(paint));
        assert_eq!(q.take(Filter { kinds: QS_TIMER, ..any }, true).map(|m| m.message), Some(WM_TIMER));
        q.set_paint(W, false);
        assert_eq!(q.status(QS_PAINT), 0);
        assert_eq!(q.take(only(WM_PAINT, WM_PAINT), true), None);
        q.set_paint(W, true);
        q.forget_window(W);
        assert_eq!(q.take(only(WM_PAINT, WM_PAINT), true), None, "窗口没了不画");
    }

    /// Window/seam_peek_all_none、last_filter_*：范围外的重画仍算新，范围内先排先后再看窗口。
    /// GetMessageW 只等符合范围的计时器，鼠标停留仍须按时处理。
    #[test]
    fn range_skips_paint_order_and_leaves_timers_due() {
        use std::cell::Cell;
        struct Order(Cell<usize>);
        impl PaintOrder for Order {
            fn first(&self, pending: &[u32]) -> Option<u32> {
                self.0.set(self.0.get() + 1);
                pending.last().copied()
            }
            fn within(&self, _: u32, _: u32) -> bool {
                false
            }
        }

        let order = Order(Cell::new(0));
        let mut q = Queue::default();
        q.set_paint(W, true);
        q.set_paint(W + 2, true);
        q.set_timer(W, 7, 10, 0x1234);
        q.hover.start(W, crate::hover::TME_HOVER, 20, Some((W, true)), (0, 0), 0);
        q.tick(Now { at: 100_000, ..Now::default() });
        for filter in [only(0, WM_PAINT - 1), only(WM_PAINT + 1, WM_TIMER - 1), only(WM_TIMER + 1, u32::MAX)] {
            assert_eq!(q.take_marked(filter, false, &order), None);
            assert_eq!(q.due_for_message(filter, &order), Some(200_000));
            assert!(q.wakes(QS_PAINT, false));
        }
        let timer = only(WM_TIMER, WM_TIMER);
        assert_eq!(q.due_for_message(timer, &order), Some(100_000));
        assert_eq!(q.take_marked(timer, true, &order).map(|(m, _)| (m.wparam, m.lparam)), Some((7, 0x1234)));
        assert_eq!(order.0.get(), 0);
        assert_eq!(q.take_marked(only(0, WM_PAINT), true, &order), None);
        assert_eq!(order.0.get(), 1);
        let both = Filter { window: Window::Any, ..only(WM_PAINT, WM_TIMER) };
        assert_eq!(q.take_marked(both, false, &order).map(|(m, _)| m.hwnd), Some(W + 2));
        assert_eq!(order.0.get(), 2);
    }

    /// GetMessage 的范围、窗口和 MsgWait 的掩码都能排除到点的 WM_TIMER。
    #[test]
    fn idle_filtered_timer() {
        let mut q = Queue::default();
        q.set_timer(W + 1, 1, 10, 0);
        q.set_timer(W, 2, 50, 0);
        q.tick(Now { at: 200_000, tick: 20, pt: (0, 0) });
        assert_eq!(q.due_for_message(only(WM_TIMER, WM_TIMER), &()), Some(500_000));
        assert_eq!(q.due_for_message(only(MID, MID), &()), None);
        assert_eq!(q.due_for_mask(QS_KEY), None);
        assert!(q.wakes(QS_TIMER, false));
        q.status(QS_TIMER);
        assert!(!q.wakes(QS_TIMER, false));
        assert_eq!(q.due_for_mask(QS_TIMER), None);
        assert!(q.wakes(QS_TIMER, true));
    }

    /// 据 GetQueueStatus、MsgWaitForMultipleObjectsEx 和 Window/timer_reset、timer_noremove_kill。
    /// 最早一项可改期、撤掉、随窗消失。跨过旧时刻不该醒，确实到点时只记一次新消息。
    #[test]
    fn timer_changes_follow_the_remaining_deadlines() {
        let mut q = Queue::default();
        let at = |ms| Now { at: ms * 10_000u64, ..Now::default() };
        let all = Filter { window: Window::Any, ..only(0, 0) };
        let later = W + 1;
        q.set_timer(later, 1, 100, 0);
        q.set_timer(W, 2, 10, 0);
        q.set_timer(W, 2, 90, 0);
        q.tick(at(10));
        assert_eq!(q.status(QS_TIMER), 0);
        assert_eq!(q.due_for_mask(QS_TIMER), Some(at(90).at));
        let id = q.set_timer(0, 0, 10, 0);
        assert!(q.kill_timer(0, id));
        q.tick(at(20));
        assert!(!q.wakes(QS_TIMER, true));
        q.forget_window(W);
        q.tick(at(90));
        assert_eq!(q.take(all, true), None);
        assert_eq!(q.due_for_message(all, &()), Some(at(100).at));
        q.tick(at(100));
        assert_eq!(q.status(QS_TIMER), QS_TIMER << 16 | QS_TIMER);
        q.tick(at(101));
        assert!(!q.wakes(QS_TIMER, false));
        assert!(q.wakes(QS_TIMER, true));
        assert_eq!(q.take(all, false).map(|m| m.wparam), Some(1));
        assert!(q.kill_timer(later, 1));
        assert_eq!(q.status(QS_TIMER), 0);
        assert_eq!(q.take(all, true).map(|m| m.wparam), Some(1));
        assert_eq!(q.next_due(), None);
    }

    /// timerorder.c：都到点了的先给先到点的。还有到点的时不重复记新消息。
    #[test]
    fn earlier_deadline_comes_first_among_due_timers() {
        let mut q = Queue::default();
        let at = |ms| Now { at: ms * 10_000u64, ..Now::default() };
        let all = Filter { window: Window::Any, ..only(0, 0) };
        q.set_timer(W, 1, 40, 0);
        let id = q.set_timer(0, 0, 80, 0);
        q.tick(at(5));
        q.set_timer(0, id, 10, 0);
        q.tick(at(15));
        assert_eq!(q.status(QS_TIMER), QS_TIMER << 16 | QS_TIMER);
        q.tick(at(40));
        assert_eq!(q.status(QS_TIMER), QS_TIMER << 16);
        assert_eq!(q.take(all, true).map(|m| m.wparam), Some(id));
        assert_eq!(q.take(all, true).map(|m| m.wparam), Some(1));
        // 每 10 毫秒一回、头一回 15 毫秒到的，40 毫秒才取：下一回是 45，不是 50（timerorder.c 的 anchor）
        q.tick(at(44));
        assert_eq!(q.take(all, true), None);
        q.tick(at(45));
        assert!(q.wakes(QS_TIMER, false));
        assert_eq!(q.take(all, true).map(|m| m.wparam), Some(id));
    }

    /// timerorder.c 的 same、again_same、turns、turns_two：一起到点的先给后设的，重设不换位置；每回都又到点的轮着来。
    /// PM_QS_* 投递的、热键、计时器给一种就三种都要（`kind_*`）
    #[test]
    fn due_timers_take_turns() {
        let mut q = Queue::default();
        let at = |ms| Now { at: ms * 10_000u64, ..Now::default() };
        let all = Filter { window: Window::Any, ..only(0, 0) };
        for id in [1, 2, 3, 1] {
            q.set_timer(W, id, 50, 0);
        }
        let got = (1..=9).map(|i| {
            q.tick(at(i * 120));
            q.take(all, true).map_or(0, |m| m.wparam)
        });
        assert!(got.eq([3, 2, 1, 3, 2, 1, 3, 2, 1]));
        let got = (10..=13).flat_map(|i| {
            q.tick(at(i * 120));
            [(); 2].map(|()| q.take(all, true).map_or(0, |m| m.wparam))
        });
        assert!(got.eq([3, 2, 1, 3, 2, 1, 3, 2]));
        let posted = QS_POSTMESSAGE | QS_HOTKEY | QS_TIMER;
        let cases = [(QS_TIMER, posted), (QS_HOTKEY, posted), (QS_POSTMESSAGE | QS_PAINT, posted | QS_PAINT)];
        for (kinds, want) in cases.into_iter().chain([(0, 0), (QS_SENDMESSAGE, QS_SENDMESSAGE)]) {
            assert_eq!(asked_kinds(kinds << 16 | 1), want, "{kinds:x}");
        }
    }

    /// SetTimer、KillTimer 和 ADR 0273：窗口号不占线程号，撤掉的号从大往小重用。
    #[test]
    fn thread_timer_ids_reuse_holes_across_words() {
        let mut q = Queue::default();
        let top = 0x7fff;
        q.set_timer(W, top, 10, 1);
        for i in 0..130 {
            assert_eq!(q.set_timer(0, 0, 10, 2), top - i);
        }
        assert!(q.kill_timer(W, top));
        assert!(!q.kill_timer(W, top));
        for i in [64, 127, 0, 63] {
            assert!(q.kill_timer(0, top - i));
            assert!(!q.kill_timer(0, top - i));
        }
        // 指定在用的号原地换。指定空号仍分配最大的空号。
        assert_eq!(q.set_timer(0, top - 1, 10, 3), top - 1);
        assert_eq!(q.set_timer(0, top - 127, 10, 4), top);
        for i in [63, 64, 127, 130] {
            assert_eq!(q.set_timer(0, 0, 10, 4), top - i);
        }
        // Window/timer_no_window：wParam 是答的号。重设仍在原位，后新建的先给。
        q.tick(Now { at: 100_000, tick: 10, pt: (0, 0) });
        let filter = Filter { window: Window::ThreadOnly, first: WM_TIMER, last: WM_TIMER, kinds: 0 };
        let got = std::iter::from_fn(|| q.take(filter, true)).map(|m| (m.wparam, m.lparam));
        let kept = (1..130).filter(|i| !matches!(i, 63 | 64 | 127)).map(|i| (top - i, if i == 1 { 3 } else { 2 }));
        let mut want: Vec<_> = kept.chain([0, 63, 64, 127, 130].map(|i| (top - i, 4))).collect();
        want.reverse();
        assert!(got.eq(want));
    }

    /// SetTimer、Window/timer_no_window、timer_proc：连续新建不能把上一只
    /// 当作重设。用光 ADR 0273 的号码以后，窗口号和线程号仍各算各的。
    #[test]
    fn thread_timer_ids_keep_callbacks_past_the_first_range() {
        let mut q = Queue::default();
        let filter = Filter { window: Window::ThreadOnly, first: WM_TIMER, last: WM_TIMER, kinds: 0 };
        for id in (1..=0x7fff).rev() {
            assert_eq!(q.set_timer(0, 0, 500, 0), id);
        }
        q.set_timer(W, 0x8000, 10, 1);
        let a = q.set_timer(0, 0, 10, 2);
        let b = q.set_timer(0, 0, 10, 3);
        assert_eq!((a, b), (0x8000, 0x8001));
        assert_eq!(q.set_timer(0, a, 10, 4), a);
        q.forget_window(W);
        q.tick(Now { at: 100_000, tick: 10, pt: (0, 0) });
        for pair in [(b, 3), (a, 4)] {
            assert_eq!(q.take(filter, true).map(|m| (m.wparam, m.lparam)), Some(pair));
        }
        assert_eq!(q.take(filter, true), None);
        assert!(q.kill_timer(0, a));
        assert!(!q.kill_timer(0, a));
        assert!(q.kill_timer(0, 1));
        assert_eq!(q.set_timer(0, a, 10, 5), 1);
        assert_eq!(q.set_timer(0, 0, 10, 6), a);
        assert_eq!(q.set_timer(0, 0, 10, 7), b + 1);
    }

    /// Window/timer_noremove_kill：只看过的 WM_TIMER 已经独立，撤掉再用
    /// 同一个号也不换掉旧消息的回调。丢掉同号的窗口计时器不能释放线程号。
    #[test]
    fn thread_timer_reuse_keeps_posted_callback() {
        let mut q = Queue::default();
        let filter = Filter { window: Window::ThreadOnly, first: WM_TIMER, last: WM_TIMER, kinds: 0 };
        let id = q.set_timer(0, 0, 10, 10);
        q.tick(Now { at: 100_000, tick: 10, pt: (0, 0) });
        let old = q.take(filter, false);
        assert_eq!(old.map(|m| (m.wparam, m.lparam)), Some((id, 10)));
        assert!(q.kill_timer(0, id));
        assert_eq!(q.set_timer(0, 0, 20, 20), id);
        q.set_timer(W, id, 10, 30);
        assert!(q.kill_timer(W, id));
        assert!(!q.kill_timer(0, id + (1 << 32)));
        assert_ne!(q.set_timer(0, 0, 500, 40), id);
        q.tick(Now { at: 300_000, tick: 30, pt: (0, 0) });
        assert_eq!(q.take(filter, true), old);
        assert_eq!(q.take(filter, true).map(|m| (m.wparam, m.lparam)), Some((id, 20)));
        assert_eq!(q.take(filter, true), None);
    }

    /// 微软「PeekMessageW」「KillTimer」和 Window/timer_noremove_order。前面有程序
    /// 投的同号同内容消息，中间隔一条。只取新生成的，不能靠从头找相同的 MSG。
    #[test]
    fn removing_a_generated_timer_keeps_identical_posts_in_order() {
        let all = only(0, 0);
        let timers = Filter { kinds: QS_TIMER, ..all };
        let mut q = Queue::default();
        let copy = message(W, WM_TIMER);
        let middle = message(W, MID);
        q.post(copy);
        q.post(middle);
        q.set_timer(W, copy.wparam, 10, copy.lparam);
        q.tick(Now { at: 100_000, tick: copy.time, pt: copy.pt });
        assert_eq!(q.take(timers, false), Some(copy));
        assert_eq!(q.posted_count(), 3);
        assert_eq!(q.remove_seen(timers, &copy, false), Some((copy, false)));
        assert!(q.kill_timer(W, copy.wparam));
        assert_eq!(q.take(all, true), Some(copy));
        assert_eq!(q.take(all, true), Some(middle));
        assert_eq!(q.take(all, true), None);
    }

    #[test]
    fn timers_come_when_due_and_only_once() {
        const MS: u64 = 10_000;
        let any = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let at = |ms: u64| Now { at: ms * MS, tick: ms as u32, pt: (5, 6) };
        let mut q = Queue::default();
        q.tick(at(1000));
        assert_eq!(q.set_timer(W, 7, 30, 0), 7);
        assert_eq!(q.take(any, true), None);
        assert_eq!(q.next_due(), Some(1030 * MS));
        q.tick(at(1029));
        assert_eq!(q.take(any, true), None);
        assert_eq!(q.status(QS_TIMER), 0);
        q.tick(at(1200));
        assert_eq!(q.status(QS_TIMER), QS_TIMER << 16 | QS_TIMER);
        assert_eq!(q.status(QS_TIMER), QS_TIMER << 16);
        let timer = Message { hwnd: W, message: WM_TIMER, wparam: 7, lparam: 0, time: 1200, pt: (5, 6) };
        q.post(message(W, MID));
        assert_eq!(q.take(any, true), Some(message(W, MID)));
        assert_eq!(q.take(any, true), Some(timer));
        assert_eq!(q.take(any, true), None);
        // 1030 到点、1200 才取：从到点那刻接着数，错过的不补
        assert_eq!(q.next_due(), Some(1210 * MS));

        // PM_NOREMOVE 看到的变成投递的：再看还是它，后投的排在它后面，撤掉计时器以后还取得到；计时器一样往后数
        q.tick(at(1250));
        assert_eq!(q.take(any, false), Some(Message { time: 1250, ..timer }));
        assert_eq!(q.next_due(), Some(1270 * MS));
        q.post(message(W, MID));
        assert!(q.kill_timer(W, 7));
        assert_eq!(q.take(any, true), Some(Message { time: 1250, ..timer }));
        assert_eq!(q.take(any, true), Some(message(W, MID)));
        assert_eq!(q.take(any, true), None);
        assert_eq!(q.set_timer(W, 7, 30, 0), 7);
        q.tick(at(1281));

        q.tick(at(1300));
        assert_eq!(q.take(Filter { kinds: crate::input::QS_KEY, ..any }, true), None);
        assert_eq!(q.take(Filter { first: MID, last: MID, ..any }, true), None);
        assert_eq!(q.take(Filter { window: Window::ThreadOnly, ..any }, true), None);
        assert_eq!(q.set_timer(W, 7, 1000, 0), 7);
        assert_eq!(q.take(any, true), None);
        assert_eq!(q.next_due(), Some(2300 * MS));

        let id = q.set_timer(0, 0, 5, 0x1234);
        assert_ne!(id, 0);
        assert_eq!(q.next_due(), Some(1310 * MS));
        assert_eq!(q.set_timer(0, id, 20, 0x1234), id);
        assert_ne!(q.set_timer(0, 0, 50, 0), id);
        q.tick(at(1320));
        let thread_only = Filter { window: Window::ThreadOnly, ..any };
        assert_eq!(q.take(thread_only, true).map(|m| (m.hwnd, m.wparam, m.lparam)), Some((0, id, 0x1234)));
        assert!(q.kill_timer(0, id));
        assert!(!q.kill_timer(0, id));
        q.forget_window(W);
        assert_eq!(q.next_due(), Some(1350 * MS));
    }

    /// MsgWaitForMultipleObjectsEx：问过以后新来的才醒；MWMO_INPUTAVAILABLE 有就醒；计时器到点算新来的
    #[test]
    fn waking_needs_something_new_unless_available() {
        let mut q = Queue::default();
        assert!(!q.wakes(0x04FF, true));
        q.post(message(W, MID));
        assert!(q.wakes(QS_POSTMESSAGE, false));
        assert!(q.wakes(0x0100, false));
        assert!(!q.wakes(QS_TIMER, true));
        q.status(QS_POSTMESSAGE);
        assert!(!q.wakes(QS_POSTMESSAGE, false));
        assert!(q.wakes(QS_POSTMESSAGE, true));
        q.tick(Now { at: 0, tick: 0, pt: (0, 0) });
        q.set_timer(W, 1, 10, 0);
        q.tick(Now { at: 100_000, tick: 10, pt: (0, 0) });
        assert!(q.wakes(QS_TIMER, false));
    }

    /// 真 Windows 的 `Window/accel_typeahead`：按键进了队列、还没取的时候焦点换了，取的时候给新的焦点；鼠标消息不跟着焦点走
    #[test]
    fn keys_go_to_whoever_has_the_focus_when_they_are_taken() {
        use crate::input::WM_LBUTTONDOWN;
        use crate::keyboard::{WM_CHAR, WM_KEYDOWN};
        const OTHER: u32 = 0x0001_0020;
        let any = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        let mut q = Queue::default();
        q.post_input(message(W, WM_KEYDOWN), 0x41);
        q.post_input(message(W, WM_LBUTTONDOWN), 0);
        q.retarget_keys(OTHER);
        // 按窗口过滤看的也是新的焦点
        assert_eq!(q.take(only(WM_KEYDOWN, WM_KEYDOWN), false), None);
        assert_eq!(q.take(any, true).map(|m| (m.hwnd, m.message)), Some((OTHER, WM_KEYDOWN)));
        assert_eq!(q.take(any, true).map(|m| (m.hwnd, m.message)), Some((W, WM_LBUTTONDOWN)));
        // 程序自己投的字符消息不改；焦点是 0 时不改
        q.post(message(W, WM_CHAR));
        q.post_input(message(W, WM_KEYDOWN), 0x41);
        q.retarget_keys(OTHER);
        q.retarget_keys(0);
        assert_eq!(q.take(any, true).map(|m| (m.hwnd, m.message)), Some((W, WM_CHAR)));
        assert_eq!(q.take(any, true).map(|m| (m.hwnd, m.message)), Some((OTHER, WM_KEYDOWN)));
    }

    /// 按着 Shift 时前台走了，在别处松开（two/fore.c 的 `mod1`）：没有还没取的输入就看得到；还有的等取完（`mod5`）；SetKeyboardState 改的，
    /// 别处没动那个键就不改回去
    #[test]
    fn keys_let_go_elsewhere_show_once_the_queue_is_empty() {
        use crate::input::{VK_LSHIFT, VK_SHIFT};
        use crate::keyboard::WM_KEYDOWN;
        let (desk, any) = (Desk::default(), only(0, 0));
        let press = |vk, down, to: Option<&mut Queue>| {
            let _changing = desk.changing_keys();
            desk.hold(vk, down, false);
            if let Some(q) = to {
                let what = if down { WM_KEYDOWN } else { WM_KEYDOWN + 1 };
                q.catch_up_before(&desk, what, vk);
                q.post_input(message(W, what), vk);
            }
        };
        let (mut here, mut there) = (Queue::default(), Queue::default());
        press(VK_LSHIFT, true, Some(&mut here));
        [&mut here, &mut there].into_iter().for_each(|q| q.catch_up(&desk));
        assert_eq!([here.keys().down(VK_SHIFT), there.keys().down(VK_SHIFT)], [false, true]);
        press(VK_LSHIFT, false, Some(&mut there));
        [&mut here, &mut there].into_iter().for_each(|q| q.catch_up(&desk));
        assert_eq!([here.keys().down(VK_SHIFT), there.keys().down(VK_SHIFT)], [false, true]);
        assert!(here.take(any, true).is_some() && here.keys().down(VK_SHIFT));
        [&mut here, &mut there].into_iter().for_each(|q| q.catch_up(&desk));
        assert_eq!([here.keys().down(VK_SHIFT), there.keys().down(VK_SHIFT)], [false, true]);
        assert!(there.take(any, true).is_some() && !there.keys().down(VK_SHIFT));
        // 没人问过，跟着就来了按键：取到它时 Shift 按着，它自己取到才算
        press(VK_LSHIFT, true, None);
        press(b'B', true, Some(&mut there));
        press(b'B', false, Some(&mut there));
        assert!(there.keys().down(VK_SHIFT) && !there.keys().down(b'B'));
        assert!(there.take(any, true).is_some() && there.keys().down(VK_SHIFT) && there.keys().down(b'B'));
        press(VK_LSHIFT, false, None);
        there.catch_up(&desk);
        assert!(there.keys().down(VK_SHIFT), "还有没取的");
        assert!(there.take(any, true).is_some());
        there.catch_up(&desk);
        assert_eq!(there.keys(), desk.held().keys());
        let mut set = Keys::default();
        set.set(b'Q', true);
        here.set_keys(set);
        press(b'A', true, None);
        here.catch_up(&desk);
        assert!(here.keys().down(b'Q') && here.keys().down(b'A'));
        // 键先变了、消息还没进来：先不看
        let changing = desk.changing_keys();
        desk.hold(b'A', false, false);
        here.catch_up(&desk);
        assert!(here.keys().down(b'A'));
        drop(changing);
        here.catch_up(&desk);
        assert!(!here.keys().down(b'A'));
        // 按过两回、翻转位回到了原样，都取到了，再在别处松开：一样看得到
        for down in [true, false, true] {
            press(b'C', down, Some(&mut here));
        }
        while here.take(any, true).is_some() {}
        assert!(here.keys().down(b'C'));
        press(b'C', false, None);
        here.catch_up(&desk);
        assert_eq!(here.keys().state(b'C'), 0);
        // 按到了快捷键，没有消息：这边一直没看到按下，别处的看得到；松开的消息照常来
        let changing = desk.changing_keys();
        desk.hold(b'G', true, false);
        here.swallow(&desk, b'G', true);
        drop(changing);
        [&mut here, &mut there].into_iter().for_each(|q| q.catch_up(&desk));
        assert_eq!([here.keys().down(b'G'), there.keys().down(b'G')], [false, true]);
        press(b'G', false, Some(&mut here));
        assert!(here.take(any, true).is_some());
        here.catch_up(&desk);
        assert!(!here.keys().down(b'G') && !here.waits_for_input());
        // 别处按下 D，跟着这边来了 E：D 按着，E 取到才算
        press(b'D', true, None);
        press(b'E', true, Some(&mut here));
        assert!(here.keys().down(b'D') && !here.keys().down(b'E'));
    }

    /// 建队列时已经按着的：Shift、回车看得到，N 看不到，连翻转位也是 0；N 又来一次、别处松开、自己取到才看得到（真 Windows 2025 的
    /// two/newkeys.c）
    #[test]
    fn a_new_queue_does_not_see_a_letter_already_held() {
        use crate::input::{VK_LSHIFT, VK_SHIFT};
        use crate::keyboard::WM_KEYDOWN;
        let (desk, any) = (Desk::default(), only(0, 0));
        let hold = |vk, down| {
            let _changing = desk.changing_keys();
            desk.hold(vk, down, false);
        };
        [VK_LSHIFT, 0x0D, b'N', b'O'].into_iter().for_each(|vk| hold(vk, true));
        let see = |q: &mut Queue, vks: [u8; 5]| {
            q.catch_up(&desk);
            vks.map(|vk| q.keys().state(vk) & 0x81)
        };
        let vks = [VK_SHIFT, 0x0D, b'N', b'O', b'P'];
        let (mut one, mut two) = (Queue::new(0, &desk), Queue::new(0, &desk));
        assert_eq!(see(&mut one, vks), [0x81, 0x81, 0, 0, 0]);
        // 别的键按下的看得到，N 还是看不到
        hold(b'P', true);
        assert_eq!(see(&mut one, vks), [0x81, 0x81, 0, 0, 0x81]);
        // N 又来一次，后面还来了别的
        hold(b'N', true);
        hold(b'P', true);
        assert_eq!(see(&mut one, vks), [0x81, 0x81, 0x81, 0, 0x81]);
        // 比 N 又来那一次还晚建的看不到
        let mut late = Queue::new(0, &desk);
        assert_eq!(see(&mut late, vks), [0x81, 0x81, 0, 0, 0]);
        hold(b'N', false);
        assert_eq!(see(&mut late, vks), [0x81, 0x81, 1, 0, 0]);
        // 又来的那一次是给这条线程的：取到才算，翻转位不跟着翻
        hold(b'O', true);
        two.catch_up_before(&desk, WM_KEYDOWN, b'O');
        two.post_input(message(W, WM_KEYDOWN), b'O');
        assert_eq!(see(&mut two, vks), [0x81, 0x81, 1, 0, 0x81]);
        assert!(two.take(any, true).is_some());
        assert_eq!(see(&mut two, vks), [0x81, 0x81, 1, 0x81, 0x81]);
        // 没按着、翻着的也看不到
        let mut turned = Queue::new(0, &desk);
        assert_eq!(see(&mut turned, vks), [0x81, 0x81, 0, 0, 0]);
        // 又来的那一次成了快捷键，没有消息：照旧看不到；下一次成了别人的消息才看得到
        hold(b'O', true);
        turned.swallow(&desk, b'O', true);
        assert_eq!(see(&mut turned, vks)[3], 0);
        hold(b'O', true);
        assert_eq!(see(&mut turned, vks)[3], 0x81);
        // 按着、没翻着的，取到自己的那一次：翻转位照合用的，不从 0 翻起
        [false, true].into_iter().for_each(|down| hold(b'O', down));
        let mut even = Queue::new(0, &desk);
        hold(b'O', true);
        even.catch_up_before(&desk, WM_KEYDOWN, b'O');
        even.post_input(message(W, WM_KEYDOWN), b'O');
        assert_eq!(see(&mut even, vks)[3], 0);
        assert!(even.take(any, true).is_some());
        assert_eq!(see(&mut even, vks)[3], 0x80);
    }

    struct Branch;
    impl PaintOrder for Branch {
        fn first(&self, _: &[u32]) -> Option<u32> {
            None
        }
        fn within(&self, hwnd: u32, parent: u32) -> bool {
            parent == W && hwnd == W + 2
        }
    }

    /// 微软 PeekMessageW 的 PM_REMOVE、PK/peeked：子窗的字符正等按键时，
    /// 父窗有更早的鼠标输入。第二遍不能因只认父窗而改取排在字符后面的投递。
    #[test]
    fn removing_mouse_before_child_packet_keeps_the_post_after_it() -> Result<(), &'static str> {
        use crate::input::{Key, Keyboard, WM_MOUSEMOVE};
        let mut q = Queue::default();
        let mouse = message(W, WM_MOUSEMOVE);
        q.post_input(mouse, 0);
        let (kind, wparam, lparam) = Keyboard::default().key(Key::packet(0x4e2d, false));
        q.post_input(Message { wparam, lparam, ..message(W + 2, kind) }, VK_PACKET);
        let (down, _) = q.take_marked(only(0x100, 0x109), false, &Branch).ok_or("未见按键")?;
        assert_eq!(q.translate(&down), (true, true));
        q.post(message(W, MID));
        let all = only(0, 0);
        let seen = q.take_marked(all, false, &Branch).ok_or("未见鼠标")?;
        assert_eq!(seen, (mouse, true));
        assert_eq!(q.remove_seen(all, &seen.0, seen.1), Some(seen));
        assert_eq!(q.take_marked(all, true, &Branch), Some((down, true)));
        assert_eq!(q.take_marked(all, true, &Branch).map(|(m, _)| m.message), Some(0x102));
        assert_eq!(q.take_marked(all, true, &Branch), Some((message(W, MID), false)));
        assert_eq!(q.take_marked(all, true, &Branch), None);
        Ok(())
    }

    /// 微软 PeekMessageW 的 PM_REMOVE、TranslateMessage 和 Window/accel_typeahead。
    /// 焦点从父窗移到子窗。无论哪条先到，写进 MSG 的和移走的必须是同一条。
    #[test]
    fn moving_focus_after_packet_translation_keeps_both_messages() -> Result<(), &'static str> {
        use crate::input::{Key, Keyboard};
        let mut q = Queue::default();
        let (kind, wparam, lparam) = Keyboard::default().key(Key::packet(0x4e2d, false));
        q.post_input(Message { wparam, lparam, ..message(W, kind) }, VK_PACKET);
        let keys = only(0x100, 0x109);
        let (down, _) = q.take_marked(keys, false, &Branch).ok_or("未见按键")?;
        assert_eq!(q.translate(&down), (true, true));
        q.retarget_keys(W + 2);
        let mut got = Vec::new();
        for _ in 0..2 {
            let seen = q.take_marked(keys, false, &Branch).ok_or("漏了按键或字符")?;
            assert_eq!(q.remove_seen(keys, &seen.0, seen.1), Some(seen));
            got.push((seen.0.message, seen.0.hwnd, seen.0.wparam));
        }
        got.sort_unstable();
        assert_eq!(got, [(0x100, W + 2, 0xe7), (0x102, W, 0x4e2d)]);
        assert_eq!(q.take_marked(keys, false, &Branch), None);
        Ok(())
    }

    // 真 Windows chromium/packet.c 的 PK/peeked：先看不取，再翻译，字符紧跟按下。
    #[test]
    fn answers_peeked_packet() {
        use crate::input::{Key, Keyboard};
        let mut q = Queue::default();
        let mut board = Keyboard::default();
        for up in [false, true] {
            let (kind, wparam, lparam) = board.key(Key::packet(0x4e2d, up));
            q.post_input(Message { wparam, lparam, ..message(W, kind) }, VK_PACKET);
        }
        let keys = only(0x100, 0x109);
        let down = q.take(keys, false).unwrap();
        assert_eq!(q.translate(&down), (true, true));
        // 文档「TranslateMessage」「GetQueueStatus」：翻译出的字符是新投递的，和原按键分别记。
        assert!(q.wakes(QS_POSTMESSAGE, false));
        assert_eq!(q.status(QS_POSTMESSAGE), QS_POSTMESSAGE << 16 | QS_POSTMESSAGE);
        let got: Vec<_> = std::iter::from_fn(|| q.take(keys, true)).map(|m| (m.message, m.wparam, m.lparam)).collect();
        assert_eq!(got, [(0x100, 0xe7, 1), (0x102, 0x4e2d, 1), (0x101, 0xe7, 0xc0000001)]);
    }

    /// 直接送的字跟着消息排队，各是各的，程序看到的 lParam 里没有（真 Windows 2025 的 `PK/three`）；只看不取也算看见（`PK/peeked`），
    /// 松开的、投来的 VK_PACKET 不换掉它（`PK/after_up`、`PK/posted_after_untranslated`）
    #[test]
    fn a_packet_is_seen_with_its_message() {
        use crate::input::{Key, Keyboard};
        use crate::keyboard::WM_KEYDOWN;
        let any = only(0, 0);
        let (mut q, mut board) = (Queue::default(), Keyboard::default());
        for c in [0x4F60, 0x597D] {
            for up in [false, true] {
                let (kind, wparam, lparam) = board.key(Key::packet(c, up));
                q.post_input(Message { wparam, lparam, ..message(W, kind) }, VK_PACKET);
            }
        }
        assert_eq!(q.packet(), None);
        for c in [0x4F60, 0x597D] {
            for remove in [false, true] {
                assert_eq!(q.take(any, remove).map(|m| m.lparam), Some(1));
                assert_eq!(q.packet(), Some(c));
            }
            assert_eq!(q.take(any, true).map(|m| m.lparam), Some(0xC000_0001));
        }
        q.post(Message { wparam: VK_PACKET.into(), ..message(W, WM_KEYDOWN) });
        q.take(any, true);
        assert_eq!(q.packet(), Some(0x597D));
    }
}
