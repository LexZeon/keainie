// SPDX-License-Identifier: LGPL-2.1-or-later
//! 每条线程的消息队列里投递的那一半（ADR 0240）：PostMessage 放进来，PeekMessage、GetMessage 照过滤条件取。
//! 依据是文档「PostMessageW」「PeekMessageW」「GetMessageW」「PostQuitMessage」「GetQueueStatus」，
//! 和真 Windows 2022、2025 答的窗口题 `Window/peek_keep`、`Window/range_*`、`Window/queue_quit`。
//!
//! - 投递的照先来后到取；给了消息号范围的，只取范围里的，范围外的留着不动（`range_peek`：先投低、高、中，取中到高先得高）；
//!   范围两头都是 0 是全要。
//! - 给了窗口的只取这个窗口的；不给（0）取这条线程所有的，连窗口是 0 的线程消息；给 -1 只取窗口是 0 的。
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
use std::sync::Arc;

use crate::desk::{again_since, Desk};
use crate::input::{KeyBits, Keys, Origin, QS_KEY, QS_MOUSEBUTTON, QS_MOUSEMOVE, VK_PACKET};
use crate::letter::Letter;
use crate::window::WindowPos;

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

fn posted_kind(m: &Message) -> u32 {
    QS_POSTMESSAGE | if m.message == crate::hotkey::WM_HOTKEY { QS_HOTKEY } else { 0 }
}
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

/// 系统给这条线程的事（文档「About Messages and Message Queues」里的 system internal events）：别的线程换了前台，
/// 这条线程要在自己身上激活、失去激活（发 WM_ACTIVATEAPP、WM_ACTIVATE 这些，窗口过程要在自己的线程上调）。
/// 取消息时先做（PeekMessage、GetMessage），不交给程序（ADR 0273）
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// 文档「RegisterDragDrop」：在登记窗口的线程取消息时问拖放目标。只排编号，过时的不用做。
    Drag(u64),
    /// 文档「WM_DROPFILES」：跨进程和访达一样，到收件线程才建全局内存句柄。
    DropFiles { hwnd: u32, data: Vec<u8> },
    /// 激活这条线程的顶层窗口 `hwnd`；原来的前台窗口是 `from` 那条线程的（WM_ACTIVATEAPP 的 lParam，不知道是 0）
    Activate { hwnd: u32, from: u64 },
    /// 前台换到 `to` 那条线程去了：这条线程失去激活
    Deactivate { to: u64 },
    /// 结束会话（ADR 0279，[`crate::session`]）：`ending` 是 None 时问这条线程的顶层窗口 WM_QUERYENDSESSION，
    /// 是 Some 时给问过的窗口发 WM_ENDSESSION(结束不结束)；`flags` 是 lParam，`step` 是哪一步的（过时的不做）
    EndSession { step: u64, ending: Option<bool>, flags: u32 },
    /// 别的线程发给这条线程的窗口的消息（[`crate::letter`]）
    Sent(Arc<Letter>),
    /// 这条线程用 SendMessageCallback 发出去的有答了：调回调
    Replied { callback: u64, hwnd: u32, message: u32, data: u64, result: i64 },
    /// 别的线程要摆这条线程的窗口、不等（SetWindowPos 的 SWP_ASYNCWINDOWPOS）
    Place(WindowPos),
    /// 别的线程要显示、隐藏这条线程的窗口、不等（ShowWindowAsync）
    Show { hwnd: u32, command: u32 },
    /// 这条线程的顶层窗口去掉了标题栏，照新样式重算边框（SetWindowLong 说完就回去了，过后才算）
    Reframe(u32),
    /// 这条线程装的窗口事件钩子 `hook` 要听的一件事（[`crate::win_event`]）
    Happened { hook: u32, what: crate::win_event::Happened },
}

/// 一条线程攒着没送的窗口事件最多几件：不取消息的线程别让它一直攒（文档「PostMessage」：投递的消息一条线程最多攒 10000 条）
const MOST_HAPPENED: usize = 10_000;

impl Event {
    /// 是别的线程发来的（文档「About Messages and Message Queues」的 nonqueued messages）：最先做，GetQueueStatus 看得见
    /// QS_SENDMESSAGE。换前台、不等的挪窗口和显示不是：投递的取完了才做，GetQueueStatus 看不见，但 MsgWaitForMultipleObjects
    /// 等 QS_SENDMESSAGE 的一样叫醒（真 Windows 2025，tools/ask-windows 问的；`Window/xsend_late`）
    fn sent(&self) -> bool {
        matches!(
            self,
            Event::Drag(_)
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
}

impl Look {
    /// 什么都看
    pub const ALL: Look = Look { some: true, all: true, more: false };

    /// MsgWaitForMultipleObjectsEx 等的种类
    pub fn of_mask(mask: u32) -> Look {
        const KEY_AND_MOUSE: u32 = QS_KEY | QS_MOUSEMOVE | QS_MOUSEBUTTON;
        /// 文档「GetQueueStatus」
        const QS_RAWINPUT: u32 = 0x0400;
        let (some, all) = (mask & (KEY_AND_MOUSE | QS_RAWINPUT) != 0, mask & KEY_AND_MOUSE == KEY_AND_MOUSE);
        Look { some, all, more: false }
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
        Look { all: look.all && filter.window == Window::Any, ..look }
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
    /// 只要这个窗口的（完整句柄）
    Only(u32),
}

impl Filter {
    fn takes(&self, m: &Message) -> bool {
        let window = match self.window {
            Window::Any => true,
            Window::ThreadOnly => m.hwnd == 0,
            Window::Only(hwnd) => m.hwnd == hwnd,
        };
        let range = (self.first == 0 && self.last == 0) || (self.first..=self.last).contains(&m.message);
        window && range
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
        let paint = (self.first == 0 && self.last == 0) || (self.first..=self.last).contains(&WM_PAINT);
        if paint {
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

/// 几个窗口都要画时先画哪个，问窗口表（[`crate::window::Windows`]）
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
pub struct Seen<'a>(pub &'a Message);

impl PaintOrder for Seen<'_> {
    // 寄来的 WM_PAINT 排在前面，走不到要画的那一步
    fn painted(&self) -> bool {
        self.0.message == WM_PAINT
    }
    fn first(&self, _: &[u32]) -> Option<u32> {
        Some(self.0.hwnd)
    }
    fn within(&self, _: u32, _: u32) -> bool {
        true
    }
}

/// 建队列时已经按着也看得到的键：鼠标键、0x20 以下的（回车、Esc、Tab、Shift……）、NumLock、ScrollLock、分左右的修饰键，还有 Home 和几个日文键。
/// 照真 Windows 2025 一个个问来的（two/newkeys.c；PrintScreen、Windows 键、睡眠、浏览器和放音乐的键没问，当看不到）
fn seen_at_once(vk: u8) -> bool {
    matches!(vk, 0..=0x1F | 0x24 | 0x90 | 0x91 | 0xA0..=0xA5 | 0xF0..=0xF6 | 0xFA | 0xFB)
}

/// 一条线程的队列
#[derive(Default, Debug)]
pub struct Queue {
    /// 第二项只标 ADR 0324 这一趟投的关闭命令，程序自己投的一模一样也不算
    posted: VecDeque<(Message, bool)>,
    /// 最近一次取走这种命令时，取消息的时刻
    close_taken: u64,
    /// 按键、鼠标（[`Queue::post_input`]），带着分左右的那个键（真 Windows：SendInput 只给 VK_RSHIFT 时消息里扫描码是 0，
    /// 取走以后 GetKeyState 照样分得清左右，`Window/input_rshift_state`）
    input: VecDeque<(Message, u8, Origin)>,
    /// 最后取到的那条是哪来的（GetCurrentInputMessageSource，[`Queue::source`]）
    source: (u32, u32),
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
    /// 最近取走的一条是真从键盘来的：哪种消息、哪个键（DefWindowProc 靠它认菜单键、F1，[`crate::defproc`]）
    typed: Option<(u32, u8)>,
    /// 这条线程最近看见（只看不取也算）的 VK_PACKET 送来的字，TranslateMessage 用（[`crate::keyboard::translate`]）
    packet: Option<u16>,
    /// PostQuitMessage 记的退出码，取走以前一直在
    quit: Option<i32>,
    /// 上次 GetQueueStatus、PeekMessage、GetMessage 以后新来的种类（GetQueueStatus 答的低 16 位）
    changed: u32,
    /// 这条线程的计时器，先设的在前
    timers: Vec<Timer>,
    /// 最近一次 [`Queue::tick`] 给的此刻
    now: Now,
    /// 系统给的事，先来先做（[`Event`]）
    events: VecDeque<Event>,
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
    /// 最外面的消息循环，和现在是不是正睡在那儿
    outer: Option<Outer>,
    at_outer: bool,
    /// 这条线程的插入符（[`crate::caret`]）
    pub caret: crate::caret::Carets,
    /// 这条线程盯着的鼠标（TrackMouseEvent，[`crate::hover`]）
    pub hover: crate::hover::Hover,
    /// 光看不等、接连空手（[`crate::idle`]）
    pub spin: crate::idle::Spin,
}

impl Queue {
    /// 线程头一回用到队列时建（问按键也算）。`at` 是这一刻：从它算起多久没取消息。
    ///
    /// 这一刻已经按着、翻着的键，头一眼只看得到 [`seen_at_once`] 那些；别的（字母、数字、方向键）连翻转位都答 0，等它再按下、松开、按着不放
    /// 又来一次才看得到（真 Windows 2025 的 two/newkeys.c：线程早就开了的也从建队列算起）
    pub fn new(at: u64, desk: &Desk) -> Queue {
        let mut queue = Queue { seen: at, seen_all: at, again: desk.again(), ..Queue::default() };
        let changes = desk.key_changes();
        queue.known = desk.held();
        // 看的当口正在变的，下回再对
        queue.caught_up = changes.filter(|_| desk.key_changes() == changes).unwrap_or_default();
        for vk in queue.known.unlike(KeyBits::default()) {
            if seen_at_once(vk) {
                queue.keys.0[usize::from(vk)] = queue.known.byte(vk);
            } else {
                queue.hidden.push(vk);
            }
        }
        queue
    }

    pub fn post(&mut self, message: Message) {
        self.changed |= posted_kind(&message);
        self.posted.push_back((message, false));
    }

    /// ADR 0324：照 PostMessage 排队，卡住了能单撤这一回的。
    pub fn post_for_quit(&mut self, message: Message) {
        self.changed |= posted_kind(&message);
        self.posted.push_back((message, true));
    }

    /// ADR 0324：这一趟的关闭命令还有没取走的。
    fn close_pending(&self) -> bool {
        self.posted.iter().any(|(_, closing)| *closing)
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
        self.posted.retain(|(_, closing)| !closing);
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
        for (m, ..) in self.input.iter_mut().filter(|(m, ..)| (0x0100..=0x0109).contains(&m.message)) {
            m.hwnd = focus;
        }
    }

    /// 放一条按键、鼠标消息（[`crate::input`] 换好的）；`key` 是按键消息分左右的那个键，别的给 0。
    /// 和队尾那条还没取的合并（真 Windows 2022、2025）：同一个窗口、同样按着的鼠标移动只留最后一次的坐标（`Window/input_two_moves`），
    /// 同一个窗口的滚轮把转的量加起来（往前、往后各一格合成一条 0：`input_wheel`，同方向两格合成 240：`input_wheel_twice`）
    pub fn post_input(&mut self, message: Message, key: u8) {
        self.post_input_from(message, key, Origin::Hardware);
    }

    /// 同 [`Queue::post_input`]，谁送的；合并了的算后来那次的
    pub fn post_input_from(&mut self, message: Message, key: u8, origin: Origin) {
        use crate::input::{WM_MOUSEMOVE, WM_MOUSEWHEEL};
        self.changed |= crate::input::kind(message.message);
        if let Some((last, _, from)) = self.input.back_mut() {
            let same = last.hwnd == message.hwnd && last.message == message.message;
            if same && message.message == WM_MOUSEMOVE && last.wparam == message.wparam {
                (*last, *from) = (message, origin);
                return;
            }
            if same && message.message == WM_MOUSEWHEEL && last.wparam & 0xFFFF == message.wparam & 0xFFFF {
                let delta = (last.wparam >> 16) as u16 as i16 as i32 + (message.wparam >> 16) as u16 as i16 as i32;
                let wparam = u64::from(delta.clamp(-32768, 32767) as i16 as u16) << 16 | message.wparam & 0xFFFF;
                (*last, *from) = (Message { wparam, ..message }, origin);
                return;
            }
        }
        self.input.push_back((message, key, origin));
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
        if event.is_happened() && self.events.len() >= MOST_HAPPENED {
            return;
        }
        if event.sent() || event.is_happened() {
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
        self.handling.pop();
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

    /// 程序看得见的事（[`Event::sent`]）有没有
    fn has_sent(&self) -> bool {
        self.events.iter().any(|e| e.sent() || e.is_happened())
    }

    /// 接下来该做的是第几件：别的线程发来的最先（[`Event::sent`]）；别的要等照 `filter` 没有投递的可取了。
    /// `filter` 是 None 时是在等别的线程答（SendMessage）：只做发来的，回调（SendMessageCallback）也要等到取消息时
    fn due(&self, filter: Option<&Filter>) -> Option<usize> {
        if self.events.is_empty() {
            return None;
        }
        let sent = |e: &Event| e.sent() && (filter.is_some() || !matches!(e, Event::Replied { .. }));
        self.events.iter().position(sent).or_else(|| {
            let filter = filter?;
            let posted = filter.wants(QS_POSTMESSAGE) && self.posted.iter().any(|(m, _)| filter.takes(m));
            let leaves = filter.leaves_front();
            let some = !filter.wants(QS_SENDMESSAGE);
            self.events.iter().position(|e| !(leaves && e.is_front()) && !(some && e.is_happened())).filter(|_| !posted)
        })
    }

    /// 拿走接下来该做的（[`Queue::due`]）。取过一回还留着的换前台，不再叫醒 MsgWaitForMultipleObjects：不然只看发来的循环一直空转
    /// （真 Windows 2025 的 `Window/out_front_late`：取过以后就睡得着了）
    #[inline]
    pub fn pop_event(&mut self, filter: Option<&Filter>) -> Option<Event> {
        // 消息循环每一圈都来，平常没有事
        if self.events.is_empty() {
            return None;
        }
        let due = self.due(filter);
        if due.is_none() && filter.is_some() {
            self.front_seen = true;
        }
        self.events.remove(due?)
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
        self.due(filter).is_some()
    }

    /// 这条线程看到的键
    /// 最近取走的一条消息要是真从键盘来的，是哪种消息、哪个键
    pub fn typed(&self) -> Option<(u32, u8)> {
        self.typed
    }

    pub fn keys(&self) -> &Keys {
        &self.keys
    }

    /// 别处（给别的线程、别的进程的）按下、松开的键，这条线程问以前补上：真 Windows 2025 上没有还没取的键盘鼠标输入时才补
    /// （two/fore.c 的 `mod5`；`Window/input_*`：没取走，看到的不变）
    #[inline]
    pub fn catch_up(&mut self, desk: &Desk) {
        if desk.keys_changed_since(self.caught_up) {
            self.catch_up_to(desk);
        }
    }

    #[cold]
    fn catch_up_to(&mut self, desk: &Desk) {
        let Some(changes) = desk.key_changes().filter(|_| !self.waits_for_input()) else { return };
        let held = desk.held();
        // 看的当口又变了的，下回再说：那一下的消息可能正往这条队列里来
        if desk.key_changes() == Some(changes) {
            self.learn(held, desk.again(), None);
            self.caught_up = changes;
        }
    }

    /// 一次按键、鼠标键正要放进来，键已经变了（[`Desk::hold`]）：先把别处变了的补上，取到它的时候看到的才对（`mod1`：按着 Shift 换到
    /// 这条线程，再按 A）；它自己动的那个等取到才变
    pub fn catch_up_before(&mut self, desk: &Desk, message: u32, key: u8) {
        let Some((vk, _)) = crate::input::moves(message, key) else { return };
        if self.waits_for_input() {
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
    pub fn swallow(&mut self, desk: &Desk, vk: u8, down: bool) {
        self.known.set(vk, down);
        self.again = desk.again();
    }

    /// 有没有还没取的按键、鼠标键
    fn waits_for_input(&self) -> bool {
        self.input.iter().any(|(m, ..)| crate::input::kind(m.message) & (QS_KEY | QS_MOUSEBUTTON) != 0)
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

    /// SetKeyboardState 换这条线程看到的键
    pub fn set_keys(&mut self, keys: Keys) {
        self.keys = keys;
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
        let before = self.timer_due();
        self.now = now;
        if !before && self.timer_due() {
            self.changed |= QS_TIMER;
        }
    }

    fn timer_due(&self) -> bool {
        self.timers.iter().any(|t| t.due <= self.now.at)
    }

    /// 文档「SetTimer」：`hwnd`（完整句柄，线程计时器给 0）的 `id` 号，`elapse` 毫秒一次（夹到
    /// [`USER_TIMER_MINIMUM`]～[`USER_TIMER_MAXIMUM`]），从 [`Queue::tick`] 给的此刻算起。已经有同一个窗口、同一个号的，换成新的。
    /// 线程计时器的号和已有的都不一样（0 也算）时另给一个新号。答号
    pub fn set_timer(&mut self, hwnd: u32, id: u64, elapse: u32, callback: u64) -> u64 {
        let rate = u64::from(elapse.clamp(USER_TIMER_MINIMUM, USER_TIMER_MAXIMUM)) * 10_000;
        let id =
            if hwnd == 0 && !self.timers.iter().any(|t| t.hwnd == 0 && t.id == id) { self.new_timer_id() } else { id };
        let timer = Timer { hwnd, id, rate, callback, due: self.now.at + rate };
        match self.timers.iter_mut().find(|t| t.hwnd == hwnd && t.id == id) {
            Some(old) => *old = timer,
            None => self.timers.push(timer),
        }
        id
    }

    /// 线程计时器的新号：不是 0、和这条线程已有的线程计时器不重。从大的往下给，
    /// 程序自己挑的号多半是小的，碰巧撞上已有的会被当成「换那一个」
    fn new_timer_id(&self) -> u64 {
        (1..=0x7FFF).rev().find(|&id| !self.timers.iter().any(|t| t.hwnd == 0 && t.id == id)).unwrap_or(0x8000)
    }

    /// 文档「KillTimer」：撤掉；没有这个计时器答 false。撤掉以后不再生成 WM_TIMER
    pub fn kill_timer(&mut self, hwnd: u32, id: u64) -> bool {
        let before = self.timers.len();
        self.timers.retain(|t| !(t.hwnd == hwnd && t.id == id));
        self.timers.len() != before
    }

    /// 下一个计时器到点的时刻（GetMessage 最多等到这时候），插入符该闪、鼠标停够了的也算（[`Queue::chores_due`]）；都没有答 None
    pub fn next_due(&self) -> Option<u64> {
        self.timers.iter().map(|t| t.due).chain(self.chores_due()).min()
    }

    /// 底座自己的事（插入符闪、鼠标停够了没有）最早什么时候要做；程序看不见，取消息、等消息时顺手做
    pub fn chores_due(&self) -> Option<u64> {
        self.caret.due().into_iter().chain(self.hover.due()).min()
    }

    /// 什么都没有、也没有事要做（消息循环空转的那一圈）：答 true，留下的痕迹和取空了一回一样——「新来的」清零，记下取过。
    /// 有任何一样都答 false、什么也不动，照平常的走
    pub fn idle(&mut self, at: u64, look: Look) -> bool {
        let nothing = self.posted.is_empty()
            && self.input.is_empty()
            && self.quit.is_none()
            && self.paint.is_empty()
            && self.timers.is_empty()
            && self.events.is_empty()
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
    pub fn source(&self) -> (u32, u32) {
        self.source
    }

    /// 还没取走的 WM_INPUT 的句柄，先来的在前（GetRawInputBuffer）
    pub fn raw_input(&self) -> impl Iterator<Item = u64> + '_ {
        self.input.iter().filter(|(m, ..)| m.message == crate::raw_input::WM_INPUT).map(|(m, ..)| m.lparam)
    }

    /// 拿走头 `count` 条 WM_INPUT，别的消息不动
    pub fn drop_raw_input(&mut self, count: usize) {
        let mut left = count;
        self.input.retain(|(m, ..)| {
            let take = left > 0 && m.message == crate::raw_input::WM_INPUT;
            left -= usize::from(take);
            !take
        });
    }

    /// 和 [`Queue::take`] 一样，再答是不是从输入队列里取的（键盘鼠标；程序自己投递的鼠标消息不算，取的时候不做命中测试，ADR 0276）。
    /// 几个窗口都要画的，先画哪个问 `order`
    pub fn take_marked(&mut self, filter: Filter, remove: bool, order: &impl PaintOrder) -> Option<(Message, bool)> {
        // 别的线程发来的还没做的，记号留着：取消息的人看过没有、放了锁再来取，中间刚到的这一封要是抹掉了，接着的
        // MsgWaitForMultipleObjects 不会醒，发的人一直等
        self.changed &= QS_SENDMESSAGE | !filter.looks_at();
        if filter.wants(QS_POSTMESSAGE) {
            if let Some(at) = self.posted.iter().position(|(m, _)| filter.takes(m)) {
                self.source = (0, 0);
                if remove {
                    self.typed = None;
                }
                let found = if remove { self.posted.remove(at) } else { self.posted.get(at).copied() };
                let (m, closing) = found?;
                if remove && closing {
                    self.close_taken = self.seen;
                }
                return Some((m, false));
            }
        }
        if filter.wants(QS_POSTMESSAGE) {
            if let Some(code) = self.quit {
                if remove {
                    self.quit = None;
                }
                let quit =
                    Message { hwnd: 0, message: WM_QUIT, wparam: code as u32 as u64, lparam: 0, time: 0, pt: (0, 0) };
                return Some((quit, false));
            }
        }
        if let Some(at) =
            self.input.iter().position(|(m, ..)| filter.takes(m) && filter.wants(crate::input::kind(m.message)))
        {
            let (mut taken, key, origin) = if remove { self.input.remove(at)? } else { *self.input.get(at)? };
            if key == VK_PACKET {
                let (packet, lparam) = crate::input::packet_of(taken.lparam);
                self.packet = packet.or(self.packet);
                taken.lparam = lparam;
            }
            self.source = crate::input::source(taken.message, origin);
            if !remove {
                return Some((taken, true));
            }
            if let Some((vk, _)) = crate::input::moves(taken.message, key) {
                self.reveal(vk);
            }
            if let Some((vk, down)) = crate::input::take(&mut self.keys, taken.message, key) {
                self.known.set(vk, down);
            }
            self.typed = (crate::input::kind(taken.message) == crate::input::QS_KEY)
                .then_some((taken.message, taken.wparam as u8));
            return Some((taken, true));
        }
        if filter.wants(QS_PAINT) {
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
            let within = |hwnd: u32| matches!(filter.window, Window::Only(parent) if order.within(hwnd, parent));
            let asked = Filter { window: Window::Any, ..filter };
            if let Some(hwnd) = next.filter(|&h| filter.takes(&paint(h)) || (asked.takes(&paint(h)) && within(h))) {
                // 真 Windows 只看不取也用掉内部重画（taskpaint.c 的 `*/2`：头一回看得到，第二回就没有了）
                if order.take_internal(hwnd) {
                    self.set_paint(hwnd, false);
                }
                return Some((paint(hwnd), false));
            }
        }
        if filter.wants(QS_TIMER) {
            let now = self.now;
            let timer = self.timers.iter_mut().find(|t| t.due <= now.at && filter.takes(&t.message(now)))?;
            timer.due = now.at + timer.rate;
            let message = timer.message(now);
            self.source = (0, 0);
            if !remove {
                self.posted.push_back((message, false));
            }
            return Some((message, false));
        }
        None
    }

    fn posted_kinds(&self) -> u32 {
        let quit = if self.quit.is_some() { QS_POSTMESSAGE } else { 0 };
        self.posted.iter().fold(quit, |now, (m, _)| now | posted_kind(m))
    }

    /// 文档「GetQueueStatus」：高 16 位是队列里现在有的种类，低 16 位是上次问过以后新来、还在的；只答 `flags` 里的，
    /// 答过的那几种「新来的」清零
    pub fn status(&mut self, flags: u32) -> u32 {
        let posted = self.posted_kinds();
        let timer = if self.timer_due() { QS_TIMER } else { 0 };
        let paint = if self.paint.is_empty() { 0 } else { QS_PAINT };
        let sent = if self.has_sent() { QS_SENDMESSAGE } else { 0 };
        let now =
            self.input.iter().fold(posted | timer | paint | sent, |now, (m, ..)| now | crate::input::kind(m.message));
        let changed = self.changed & now;
        self.changed &= !flags;
        (now & flags) << 16 | (changed & flags)
    }

    /// MsgWaitForMultipleObjectsEx 该不该醒（文档「MsgWaitForMultipleObjectsEx」）：`mask` 里的种类上次问过队列以后新来过
    /// （GetMessage、PeekMessage、GetQueueStatus 算问过）；`available`（MWMO_INPUTAVAILABLE）时队列里有就醒，不管问没问过。
    /// QS_ALLPOSTMESSAGE 当投递的算。只看不清，问过的记号照旧
    pub fn wakes(&self, mask: u32, available: bool) -> bool {
        /// 文档「GetQueueStatus」
        const QS_ALLPOSTMESSAGE: u32 = 0x0100;
        let mask = if mask & QS_ALLPOSTMESSAGE != 0 { mask | QS_POSTMESSAGE } else { mask };
        let posted = self.posted_kinds();
        let timer = if self.timer_due() { QS_TIMER } else { 0 };
        let paint = if self.paint.is_empty() { 0 } else { QS_PAINT };
        let sent = if self.has_sent() { QS_SENDMESSAGE } else { 0 };
        let now =
            self.input.iter().fold(posted | timer | paint | sent, |now, (m, ..)| now | crate::input::kind(m.message));
        // 系统自己的事不记「新来过」：程序看不见它们，等 QS_SENDMESSAGE 的照样叫醒去做
        let own = self.events.iter().any(|e| !e.sent() && !(self.front_seen && !available && e.is_front()));
        (self.changed & now & mask) != 0 || (available && now & mask != 0) || (mask & QS_SENDMESSAGE != 0 && own)
    }

    /// 把一个窗口的投递消息、计时器都扔掉（窗口销毁时，文档「DestroyWindow」：它的消息不再取得到，计时器跟着撤掉）。
    /// 别的线程发给它、还没做的没人答了；有这样的答 true（要叫醒等着的）
    pub fn forget_window(&mut self, hwnd: u32) -> bool {
        let mut lost = false;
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
            | Event::Reframe(h) => *h != hwnd,
            _ => true,
        });
        self.posted.retain(|(m, _)| m.hwnd != hwnd);
        self.input.retain(|(m, ..)| m.hwnd != hwnd);
        self.timers.retain(|t| t.hwnd != hwnd);
        self.paint.retain(|&h| h != hwnd);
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

    fn letter(hwnd: u32) -> Arc<Letter> {
        Arc::new(Letter::new(hwnd, MID, 0, 0, &[], false, crate::letter::How::Wait, 7))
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
        q.looked(1, Look::ALL);
        assert_eq!(q.take(all, false), Some(m));
        assert!(!q.after_close(0));
        assert!(q.after_close(crate::session::HUNG_AFTER));
        assert_eq!(q.take(all, true), Some(m));
        assert!(!q.after_close(0));
        q.looked(2, Look::ALL);
        assert!(q.after_close(0));
        q.post(m);
        q.post_for_quit(m);
        assert!(!q.after_close(0));
        q.cancel_close();
        assert_eq!(q.posted_count(), 1);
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
        q.posted.clear();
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
            |q| q.push_event(Event::Reframe(W)),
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
        let all = QS_POSTMESSAGE | QS_PAINT;
        for (kinds, range, left) in [
            (QS_SENDMESSAGE, 0, all),
            (QS_POSTMESSAGE, 0, QS_PAINT),
            (QS_POSTMESSAGE, 0x7FF0, QS_PAINT),
            (QS_PAINT, 0, QS_POSTMESSAGE),
            (QS_PAINT, 0x7FF0, all),
            (0, 0, 0),
            (0, 0x7FF0, QS_PAINT),
        ] {
            let mut q = Queue::default();
            q.post(message(W, 0x8001));
            q.set_paint(W, true);
            q.take(Filter { kinds, ..only(range, range) }, false);
            assert_eq!(q.status(all), all << 16 | left, "{kinds:x} {range:x}");
        }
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
        q.push_event(Event::Place(WindowPos { hwnd: W.into(), after: 0, x: 0, y: 0, cx: 0, cy: 0, flags: 0 }));
        q.push_event(Event::Reframe(W));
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

    /// 窗口事件（真 Windows 2025 的 `Events/when`）：等 QS_SENDMESSAGE 的叫得醒，等答的时候、投递的没取完、只看按键的时候不做；
    /// 不取消息的线程不会一直攒
    #[test]
    fn window_events_wait_for_an_empty_look() {
        let mut q = Queue::default();
        let happened = || {
            let what = crate::win_event::Happened {
                event: 0x800c,
                hwnd: W,
                object: 0,
                child: 0,
                process: 1,
                thread: 1,
                time: 0,
            };
            Event::Happened { hook: 3, what }
        };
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
        assert_eq!(q.source(), (0, 0));
        for (handle, up) in [(4, false), (8, true)] {
            q.post_input_from(Message { lparam: handle, ..message(W, WM_INPUT) }, 0, Origin::Injected);
            q.post_input_from(message(W, if up { WM_KEYDOWN + 1 } else { WM_KEYDOWN }), 0x41, Origin::Injected);
        }
        assert_eq!(q.status(QS_KEY | QS_RAWINPUT) >> 16, QS_KEY | QS_RAWINPUT, "等输入的醒得过来");
        assert_eq!(q.raw_input().collect::<Vec<_>>(), [4, 8]);
        q.drop_raw_input(1);
        assert_eq!(q.raw_input().collect::<Vec<_>>(), [8]);
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_KEYDOWN));
        assert_eq!(q.source(), (1, 2), "键盘，程序送的");
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_INPUT));
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_KEYDOWN + 1));
        q.post_input(message(W, crate::input::WM_MOUSEMOVE), 0);
        q.take(any, true);
        assert_eq!(q.source(), (2, 1), "鼠标，真的");
        q.post(message(W, crate::hotkey::WM_HOTKEY));
        assert_eq!(q.status(u32::MAX) >> 16, QS_POSTMESSAGE | QS_HOTKEY);
        q.take(any, true);
        assert_eq!(q.source(), (0, 0), "投递的不是输入");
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
                assert_eq!((q.source(), q.typed()), ((0, 0), None), "上一轮的按键不算刚取走的了");
                q.post_input_from(message(W, WM_KEYDOWN), 0x41, Origin::Injected);
                assert_eq!(q.take(any, false).map(|m| m.message), Some(WM_KEYDOWN));
                assert_eq!(q.source(), (1, 2), "只看了看按键");
                q.take(any, true);
                make(q);
                assert_eq!(q.take(any, !look).map(|m| m.message), Some(want));
                assert_eq!(q.source(), looked, "{want:x} 只看 {look}");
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
        assert_eq!(q.source(), (0, 0), "按键还没取");
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_KEYDOWN));

        q.post_input_from(message(W, WM_MOUSEMOVE), 0, Origin::Injected);
        q.post_input_from(message(W, WM_MOUSEMOVE), 0, Origin::System);
        assert_eq!(q.take(any, true).map(|m| m.message), Some(WM_MOUSEMOVE));
        assert_eq!(q.source(), (0, 4));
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
        assert_eq!(q.next_due(), Some(1230 * MS));

        // PM_NOREMOVE 看到的变成投递的：再看还是它，后投的排在它后面，撤掉计时器以后还取得到；计时器从这一刻重新算
        q.tick(at(1250));
        assert_eq!(q.take(any, false), Some(Message { time: 1250, ..timer }));
        assert_eq!(q.next_due(), Some(1280 * MS));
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
        assert_eq!(*there.keys(), desk.held().keys());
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
