// SPDX-License-Identifier: LGPL-2.1-or-later
//! 别的进程的窗口（真 Windows 的答案 tools/nt-answers/firefox/xwin.c）。
//!
//! 窗口句柄整个桌面一份（[`crate::shared`] 的 `ranges` 记着哪一段是谁的）。平常的处理函数只看这个进程的窗口表；
//! 分派的地方（[`Calls::by_number`]）先看头一个参数是不是别的进程的窗口，是的话交到那边、用同一个处理函数跑
//! （[`Calls::run_for_another`]），答的值、错误码、写到程序内存里的都带回来。
//!
//! - 常问的（在不在、多大、什么样式、谁的）看它写在共享内存里的牌（[`base_nt::desk`]），不用交过去；
//! - 别的问法（什么字、什么类）交过去，马上就有答案；
//! - 发消息、挪窗口这些要等那边的窗口过程，等的时候别人发给这条线程的消息照样做（[`Calls::wait_abroad`]），不然两个进程互相发就都卡住；
//! - 不许做的（销毁、给焦点、换窗口过程）答 0、错误码 5，和真 Windows 一样（`destroy`、`set_focus`、`set_wndproc`）。
//!
//! 发过去的系统消息（0 到 WM_USER-1）参数指着的内容跟着搬（[`message_shape`]，tools/nt-answers/firefox/xctl.c）；还不会搬的几条
//! （WM_MDICREATE、WM_NCCALCSIZE、WM_HELP、WM_GETTITLEBARINFOEX 这些）出声、答 0、错误码 120，不把这边的地址交过去。
//!
//! 还没做的：SendMessageCallback、
//! 给没开窗口的进程的线程投递消息、问它（GetGUIThreadInfo 答没有这条线程）、前台窗口归别的进程时问得到它。

use super::find::fold;
use super::*;
use crate::wine::*;
use base_nt::duplicate::{Elsewhere, ReplyWait};
use base_nt::letter::{How, Letter, SMTO_BLOCK, SMTO_NOTIMEOUTIFNOTHUNG};
use base_nt::remote::{
    carries_pointers, is_private, keeps_text, length_message, message_shape, needs_place, never_sent, posted_wparam,
    refuses_notify, sent_wparam, through_end,
};
use base_nt::remote::{Kind, Outcome, Parcel, LARGEST, LARGEST_SENT, MESSAGE_ROOM};
use base_nt::window::DESKTOP;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

pub(super) const MESSAGE_CALL: &str = "NtUserMessageCall";
const POST: &str = "NtUserPostMessage";
const FIND: &str = "NtUserFindWindowEx";
const POST_THREAD: &str = "NtUserPostThreadMessage";
const HWND_PARAM: &str = "NtUserCallHwndParam";
const GUI_THREAD: &str = "NtUserGetGUIThreadInfo";
const QUERY: &str = "NtUserQueryWindow";

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_NOACCESS: u32 = 998;
pub(super) const ERROR_MESSAGE_SYNC_ONLY: u32 = 1159;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
const ERROR_TIMEOUT: u32 = 1460;
/// 文档「SetWindowLongPtrW」
const GWLP_WNDPROC: i32 = -4;
/// 取一项的字，多备几个字的地方：问了多长以后、取以前，那边可能换成更长的
const SPARE: u64 = 256;

/// 一个窗口调用怎么办
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// 交过去问，马上就有答案
    Ask(&'static [Kind]),
    /// 交过去做，要等那边的窗口过程
    Wait(&'static [Kind]),
    /// 真 Windows 不许：答 0、这个错误码（0 是不设）
    Refuse(u32),
    Send,
    Post,
    /// 窗口的形状（[`Calls::shape_abroad`]）
    Shape,
}

/// 头一个参数是窗口的调用，窗口是别的进程的时候怎么办。None：还在这边做（答窗口不在）
fn way(name: &str, a: &Arguments) -> Option<Way> {
    use Kind::*;
    let long = |offset: u64, otherwise| {
        // `wndproc`、`set_wndproc`
        if offset as u32 as i32 == GWLP_WNDPROC {
            Way::Refuse(ERROR_ACCESS_DENIED)
        } else {
            otherwise
        }
    };
    Some(match name {
        "NtUserCallHwnd" => match a.get(1) as u32 {
            CALL_HWND_GET_WINDOW_TEXT_LENGTH => Way::Ask(&[Value; 2]),
            _ => return None,
        },
        HWND_PARAM => match a.get(2) as u32 {
            // 微软 IsTouchWindow 只问登记。RegisterTouchWindow、UnregisterTouchWindow
            // 要求调用线程拥有该窗口，不能请窗口所属进程代办。
            CALL_HWND_PARAM_TOUCH_QUERY => Way::Ask(&[Value; 3]),
            CALL_HWND_PARAM_TOUCH_REGISTER | CALL_HWND_PARAM_TOUCH_UNREGISTER | CALL_HWND_PARAM_HITS => {
                Way::Refuse(ERROR_ACCESS_DENIED)
            }
            // `Affinity/shell`
            CALL_HWND_PARAM_SET_DISPLAY_AFFINITY => Way::Refuse(ERROR_ACCESS_DENIED),
            CALL_HWND_PARAM_GET_CLASS_LONG_A
            | CALL_HWND_PARAM_GET_CLASS_LONG_W
            | CALL_HWND_PARAM_GET_CLASS_LONG_PTR_A
            | CALL_HWND_PARAM_GET_CLASS_LONG_PTR_W => Way::Ask(&[Value; 3]),
            CALL_HWND_PARAM_GET_WINDOW_LONG_A
            | CALL_HWND_PARAM_GET_WINDOW_LONG_W
            | CALL_HWND_PARAM_GET_WINDOW_LONG_PTR_A
            | CALL_HWND_PARAM_GET_WINDOW_LONG_PTR_W => match a.get(1) as u32 as i32 {
                0.. => Way::Ask(&[Value; 3]),
                GWLP_WNDPROC => Way::Refuse(ERROR_ACCESS_DENIED),
                // 别的都写在牌上（[`Calls::window_long`]）
                _ => return None,
            },
            _ => return None,
        },
        // 哪个进程、哪条线程写在牌上（[`Calls::query_window`]）
        QUERY if a.get(1) as u32 > 2 => Way::Ask(&[Value; 2]),
        "NtUserGetClassName" => Way::Ask(&[Value, Value, Name]),
        "NtUserInternalGetWindowText" => Way::Ask(&[Value, OutUnits(2), Value]),
        "NtUserGetWindowPlacement" => Way::Ask(&[Value, Both(44)]),
        "NtUserGetWindowDisplayAffinity" => Way::Ask(&[Value, Both(4)]),
        "NtUserGetProp" | "NtUserRemoveProp" => Way::Ask(&[Value, Text]),
        "NtUserSetProp" => Way::Ask(&[Value, Text, Value]),
        "NtUserBuildPropList" => Way::Ask(&[Value, Value, GiveItems(1, 16), Both(4)]),
        FIND => Way::Ask(&[Value, Value, Text16, Text16, Value]),
        "NtUserGetUpdateRect" => Way::Wait(&[Value, Both(16), Value]),
        "NtUserInvalidateRect" => Way::Ask(&[Value, Look(16), Value]),
        "NtUserSetWindowLong" | "NtUserSetWindowLongPtr" => long(a.get(1), Way::Wait(&[Value; 4])),
        "NtUserSetWindowPos" => Way::Wait(&[Value; 7]),
        "NtUserMoveWindow" => Way::Wait(&[Value; 6]),
        // 文档「SetParent」：子窗口在另一进程的，请它在自己的窗口表上换。
        "NtUserSetParent" | "NtUserShowWindow" | "NtUserEnableWindow" => Way::Wait(&[Value; 2]),
        "NtUserShowWindowAsync" => Way::Ask(&[Value; 2]),
        "NtUserSetWindowPlacement" => Way::Wait(&[Value, Look(44)]),
        // 要画的地方是 HRGN 的（第三个参数）交不过去
        "NtUserRedrawWindow" if a.get(2) == 0 => Way::Wait(&[Value, Look(16), Value, Value]),
        "NtUserDestroyWindow" | "NtUserScheduleDispatchNotification" | "NtUserSetFocus" | "NtUserSetTimer" => {
            Way::Refuse(ERROR_ACCESS_DENIED)
        }
        "NtUserSetCapture" => Way::Refuse(0),
        // 文档「WM_DROPFILES」：0077 把锁住的块和长度交给 NtUserPostMessage。
        // peer 两端用同一张表，Parcel::fits 还要核对收到的块和长度。旧 user32 只给句柄，不收。
        POST if a.u32(1) == file_drop::WM_DROPFILES => {
            if a.get(2) == 0 || !(20..=LARGEST).contains(&a.get(3)) {
                Way::Refuse(ERROR_INVALID_PARAMETER)
            } else {
                Way::Ask(&[Value, Value, InWide(3), Value])
            }
        }
        MESSAGE_CALL => match a.get(5) as u32 {
            MESSAGE_CALL_SEND_MESSAGE | MESSAGE_CALL_SEND_MESSAGE_TIMEOUT | MESSAGE_CALL_SEND_NOTIFY => Way::Send,
            _ => return None,
        },
        POST => Way::Post,
        shape::SET | shape::GET => Way::Shape,
        _ => return None,
    })
}

/// 这个调用要不要先看窗口是谁的（分派表建的时候问一次）
pub(super) fn looks_abroad(name: &str) -> bool {
    matches!(name, "NtUserCallHwnd" | HWND_PARAM | MESSAGE_CALL | POST | FIND | QUERY | "NtUserRedrawWindow")
        || matches!(name, shape::SET | shape::GET)
        || [
            "NtUserGetClassName",
            "NtUserInternalGetWindowText",
            "NtUserGetWindowPlacement",
            "NtUserGetWindowDisplayAffinity",
            "NtUserGetProp",
            "NtUserRemoveProp",
            "NtUserSetProp",
            "NtUserBuildPropList",
            "NtUserGetUpdateRect",
            "NtUserInvalidateRect",
            "NtUserSetWindowLong",
            "NtUserSetWindowLongPtr",
            "NtUserSetParent",
            "NtUserSetWindowPos",
            "NtUserMoveWindow",
            "NtUserShowWindow",
            "NtUserEnableWindow",
            "NtUserShowWindowAsync",
            "NtUserSetWindowPlacement",
            "NtUserDestroyWindow",
            "NtUserSetFocus",
            "NtUserSetTimer",
            "NtUserSetCapture",
        ]
        .contains(&name)
}

// ADR 0352：只交句柄和位移，不把一边的窗口过程交到另一边。
pub(crate) const BRANCH: &str = "KeainieWindowBranch";
pub(super) const BRANCH_SHAPE: &[Kind] = &[Kind::Value; 6];

/// 整个进程挂起、恢复：挂起还是恢复、哪条线程不算（twenty/pausing.c）
pub(super) const EVERY_THREAD: &str = "KeainieEveryThread";
pub(super) const EVERY_THREAD_SHAPE: &[Kind] = &[Kind::Value; 2];

/// 别的进程能要这里跑的窗口调用
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(super) fn known(name: &str) -> bool {
    looks_abroad(name)
        || matches!(name, POST_THREAD | GUI_THREAD | idle::NAME | front::NAME | stage::NAME | BRANCH | EVERY_THREAD)
        || matches!(name, shape::SET_RECTS | shape::GET_RECTS)
}

/// 问别的进程的线程：线程号、GUITHREADINFO
const GUI_THREAD_SHAPE: &[Kind] = &[Kind::Value, Kind::Both(72)];

/// 投递，和给线程投递
const POST_SHAPE: &[Kind] = &[Kind::Value; 4];

/// 发消息的（[`Way::Send`]）交过去的参数：窗口、消息、wParam、lParam、结果、哪一种、A 还是 W，再加一格 [`MESSAGE_ROOM`]
type Sent = [u64; MESSAGE_ROOM + 1];

/// wparams.c 的 broadcast_notify_1a、1b：广播这两条时允许带字符串。第 5 格在 Notify 时原本不用，
/// 跨进程时标记这是广播的一份，接收方在返回前把字复制到信里。
fn setting_notice(sent: &Sent) -> bool {
    sent[5] as u32 == MESSAGE_CALL_SEND_NOTIFY && sent[4] == 1 && matches!(sent[1] as u32, 0x1a | 0x1b)
}

/// [`Sent`] 里哪些指着东西，只看这些数就算得出来。
/// SendMessageTimeout 的结果指着 `{ UINT 标志; UINT 等多久; DWORD_PTR 成没成 }`，那边照着等、写成没成；
/// 不等答案的（SendNotifyMessage）指着的内容留不到那边做的时候，带指针的不搬
fn send_shape(sent: &Sent) -> [Kind; MESSAGE_ROOM + 1] {
    use Kind::*;
    let how = sent[5] as u32;
    let mut moved = message_shape(sent[1] as u32, sent[2], sent[6] as u32 != 0, sent[MESSAGE_ROOM] != 0);
    if how == MESSAGE_CALL_SEND_NOTIFY && !setting_notice(sent) {
        moved = moved.map(|kind| if kind == Value { Value } else { Unmoved });
    }
    let result = if how == MESSAGE_CALL_SEND_MESSAGE_TIMEOUT { Both(16) } else { Value };
    [Value, Value, moved[0], moved[1], result, Value, Value, Value]
}

/// 别的进程交过来的窗口调用，参数该是什么样。这边不会这样交的（不许做的、不许跨进程发的、不等人却带着指针的消息）答 None
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(super) fn arrives(name: &str, a: &Arguments) -> Option<Vec<Kind>> {
    let shape = match name {
        POST_THREAD => POST_SHAPE,
        GUI_THREAD => GUI_THREAD_SHAPE,
        idle::NAME => idle::SHAPE,
        front::NAME => front::SHAPE,
        BRANCH => BRANCH_SHAPE,
        EVERY_THREAD => EVERY_THREAD_SHAPE,
        stage::NAME => stage::SHAPE,
        shape::SET_RECTS => shape::SET_SHAPE,
        shape::GET_RECTS => shape::GET_SHAPE,
        _ => match way(name, a)? {
            Way::Ask(kinds) | Way::Wait(kinds) => kinds,
            Way::Post => POST_SHAPE,
            Way::Refuse(_) | Way::Shape => return None,
            Way::Send => {
                let sent: Sent = std::array::from_fn(|i| a.get(i));
                let (message, notify) = (sent[1] as u32, sent[5] as u32 == MESSAGE_CALL_SEND_NOTIFY);
                let kinds = send_shape(&sent);
                let refused = is_private(message, sent[3])
                    || notify && !setting_notice(&sent) && refuses_notify(message, sent[3]);
                return (!refused && !kinds.contains(&Kind::Unmoved)).then(|| kinds.to_vec());
            }
        },
    };
    Some(shape.to_vec())
}

/// 替这条线程跑一趟：在别的线程上把调用交过去，等到了答案放进 [`Back`]、答这封信（[`Calls::by_number`] 装上）
pub(super) type Errand = Box<dyn Fn(u32, &str, Parcel, Arc<Letter>, Back, ReplyWait) + Send + Sync>;
/// 跑回来的答案放在哪
pub(super) type Back = Arc<std::sync::Mutex<Option<Result<Outcome, Status>>>>;

thread_local! {
    /// 这条线程正在替别的进程跑一个调用：那边哪条线程问的，设的错误码
    static FOR_ANOTHER: std::cell::Cell<Option<(u64, Option<u32>)>> = const { std::cell::Cell::new(None) };
    /// 这一个调用带来的内容，谁拿着这一格谁还要用（[`Letter::lend`]）
    static LENT: std::cell::RefCell<Option<Arc<()>>> = const { std::cell::RefCell::new(None) };
}

/// 带来的内容记在 `lent` 上，跑 `f`
pub(super) fn lending<R>(lent: &Arc<()>, f: impl FnOnce() -> R) -> R {
    LENT.set(Some(lent.clone()));
    let done = f();
    LENT.take();
    done
}

/// 替别的进程跑的时候，发出去的信都带上它
pub(super) fn lent() -> Option<Arc<()>> {
    LENT.with_borrow(Clone::clone)
}

/// 替别的进程的线程 `asker` 跑 `f`：答它的结果和它设的错误码
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(super) fn for_another<R>(asker: u64, f: impl FnOnce() -> R) -> (R, Option<u32>) {
    FOR_ANOTHER.set(Some((asker, None)));
    let done = f();
    (done, FOR_ANOTHER.take().and_then(|(_, error)| error))
}

/// 正在替别的进程跑的，是那边哪条线程问的
pub(super) fn asker() -> Option<u64> {
    FOR_ANOTHER.get().map(|(asker, _)| asker)
}

/// 这个程序发的消息，wParam 送到时是什么（[`sent_wparam`]）；替别的进程发的，那边已经换过了
pub(super) fn sent(message: u32, wparam: u64) -> u64 {
    if is_for_another() {
        return wparam;
    }
    sent_wparam(message, wparam, base_nt::wow::is_on())
}

/// 同 [`sent`]，投递给窗口的（[`posted_wparam`]）
pub(super) fn posted(message: u32, wparam: u64) -> u64 {
    if is_for_another() {
        return wparam;
    }
    posted_wparam(message, wparam, base_nt::wow::is_on())
}

/// 这条线程正在替别的进程跑一个调用
pub(super) fn is_for_another() -> bool {
    FOR_ANOTHER.get().is_some()
}

/// 正在替别的进程跑：这次设的错误码要带回去。不是的答 false
pub(super) fn keep_error(code: u32) -> bool {
    let asker = asker();
    FOR_ANOTHER.set(asker.map(|asker| (asker, Some(code))));
    asker.is_some()
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 文档「WM_PARENTNOTIFY」：跨进程也由父窗口的线程接信。等回信时照 SendMessage 的办法接信。
    pub(super) fn tell_parent(&self, parent: u32, what: u64, arg: u64) {
        self.family_message(parent, 0x210, what, arg);
    }

    /// farchild 的 click 和 focus：父窗口也收到 MOUSEACTIVATE，换焦点先通知原来的窗口。
    pub(super) fn family_message(&self, hwnd: u32, message: u32, what: u64, arg: u64) -> Option<i64> {
        let local = self.send(hwnd, message, what, arg);
        if local.is_some() || self.windows.has_block(hwnd.into()) {
            return local;
        }
        let process = self.home_of(hwnd)?;
        let mut values: Sent = [0; MESSAGE_ROOM + 1];
        values[..4].copy_from_slice(&[hwnd.into(), message.into(), what, arg]);
        // ADR 0355：内部的 WM_PARENTNOTIFY、焦点和鼠标激活走 SendMessageTimeout。
        // 参数块在本次调用内有效，Parcel 复制过去；让对面等窗口的线程也能收工。
        let mut params =
            [((send::SYSTEM_WAIT.as_millis() as u64) << 32) | u64::from(base_nt::letter::SMTO_ABORTIFHUNG), 0];
        values[4] = params.as_mut_ptr() as u64;
        values[5] = MESSAGE_CALL_SEND_MESSAGE_TIMEOUT.into();
        let answer = self.send_there(process, &values).ok()?;
        if params[1] == 0 {
            return None;
        }
        Some((u64::from(answer.high) << 32 | u64::from(answer.status.0)) as i64)
    }

    /// Window/layout_parent_moved：只挪屏幕矩形。每扇窗口只交一次，不让收到的那端再转交。
    pub(super) fn shift_branch(&self, parent: u32, dx: i32, dy: i32) {
        for hwnd in self.windows.shift_descendants(parent, dx, dy) {
            if let Some(pid) = self.home_of(hwnd) {
                let values =
                    [hwnd.into(), parent.into(), 0, dx as u64, dy as u64, self.window_scale(parent.into()) as u64];
                let _ = self.ask_abroad(pid, BRANCH, BRANCH_SHAPE, &values);
            }
        }
    }

    // farchild 的 close：只等服务线程记下请求，孩子取消息时自己收尾。
    pub(super) fn finish_branch(&self, parent: u32, hwnd: u32) {
        if let Some(pid) = self.home_of(hwnd) {
            let values = [hwnd.into(), parent.into(), 1, 0, 0, 0];
            let _ = self.ask_abroad(pid, BRANCH, BRANCH_SHAPE, &values);
        }
    }

    /// 文档「Mouse Input Overview」「WM_MOUSEMOVE」：交的是屏幕点，收件线程取消息时仍要命中测试。
    pub(super) fn mouse_abroad(&self, hwnd: u32, message: u32, flags: u64, (x, y): (i32, i32), came: Came) {
        let Some(root) = self.windows.root(hwnd.into()).filter(|&h| self.is_there(h)) else { return };
        let Some(pid) = self.home_of(hwnd) else { return };
        let point = (x as u32 as u64) | ((y as u32 as u64) << 32);
        let stamp = (u64::from(came.time) << 32) | u64::from(message);
        let values = [hwnd.into(), root.into(), 3, stamp, flags, point];
        let _ = self.ask_abroad(pid, BRANCH, BRANCH_SHAPE, &values);
    }

    pub(super) fn branch_event(&self, a: &Arguments) -> Status {
        let (hwnd, parent) = (a.u32(0), a.u32(1));
        if !is_for_another() || parent == 0 {
            return Status(0);
        }
        if a.get(2) >= family::JOIN {
            return self.family_event(a);
        }
        if self.home_of(parent).is_none() {
            return Status(0);
        }
        match a.get(2) {
            0 if matches!(a.get(5), 1 | 2) && self.is_child(parent.into(), hwnd.into()) => {
                self.windows.with(hwnd.into(), |w| {
                    // 挪的是更外面那层的，直接的父窗口已经跟着挪过、牌也换了：照它补，记着的那一份才对得上，
                    // 下一回不会多挪（twenty/embedded.c 的 top moved 以后 pane moved）
                    if self.follow_parent(hwnd, w) {
                        return;
                    }
                    let (dx, dy) =
                        base_nt::metrics::point_in((a.u32(3) as i32, a.u32(4) as i32), a.u32(5) as i32, w.scale());
                    w.window = base_nt::paint::offset(&w.window, dx, dy);
                    w.client = base_nt::paint::offset(&w.client, dx, dy);
                });
            }
            3 if (0x200..=0x20e).contains(&a.u32(3))
                && self.is_there(hwnd)
                && self.windows.root(hwnd.into()) == Some(parent) =>
            {
                let pt = (a.u32(5) as i32, (a.get(5) >> 32) as i32);
                let Some(r) = self.windows.with(hwnd.into(), |w| w.client) else { return Status(0) };
                let (x, y) = self.window_point(hwnd, pt);
                let at = base_nt::input::point_lparam(x.saturating_sub(r.left), y.saturating_sub(r.top));
                *self.cursor.lock().unwrap_or_else(PoisonError::into_inner) = pt;
                let came = Came { time: (a.get(3) >> 32) as u32, ..Came::now() };
                self.post_input_from(hwnd, a.u32(3), (a.get(4), at), 0, came);
            }
            1 | 2 if self.windows.with(hwnd.into(), |w| w.parent) == Some(parent) => {
                self.parent_closing(hwnd, parent);
            }
            _ => return Status(0),
        }
        Status(1)
    }

    /// 能不能去问别的进程：正在替别人跑的不再问别人（问的是「你这儿有没有」）
    fn abroad(&self) -> Option<&dyn Elsewhere<H>> {
        self.elsewhere.get().map(|elsewhere| &**elsewhere).filter(|_| FOR_ANOTHER.get().is_none())
    }

    /// 文档「DPI virtualization」：读原牌才知道那边按几个像素画一个点。
    fn recipient_scale(&self, hwnd: u64) -> i32 {
        if self.windows.last_seen(hwnd).is_some_and(|card| card.scale == 2) {
            2
        } else {
            1
        }
    }

    /// 文档「WM_MOUSEMOVE」「WM_NCHITTEST」「WM_MOUSEWHEEL」「WM_CONTEXTMENU」「WM_MOVE」：
    /// lParam 是两个有符号的坐标。「WM_SIZE」的两半是无符号的宽高。
    /// 键盘叫出来的菜单给 (-1,-1)，不要换。自定义消息原样交过去。
    fn point_abroad(&self, hwnd: u64, message: u32, param: u64) -> u64 {
        if !matches!(message, 3 | 5 | 0x7b | 0x84 | 0xa0..=0xa9 | 0xab..=0xad | 0x200..=0x20e)
            || (message == 0x7b && param as u32 == u32::MAX)
        {
            return param;
        }
        let (from, to) = (self.caller_scale(), self.recipient_scale(hwnd));
        if from == to {
            return param;
        }
        let coord = |v: u64| {
            let unit = if message == 5 { v as u16 as i32 } else { v as i16 as i32 };
            u64::from(base_nt::metrics::in_scale(unit, from, to) as u16)
        };
        coord(param) | coord(param >> 16) << 16
    }

    /// `name` 的头一个参数是别的进程的窗口、又交得过去的，在那边做完，答它的值；不是的答 None，接着在这边做
    #[inline]
    pub(super) fn on_anothers_window(&self, name: &str, a: &Arguments) -> Option<Status> {
        let process = self.abroad()?.window_owner(a.get(0))?;
        self.forward_window_call(process, name, a)
    }

    // 文档「SendMessageW」。确认是别的进程的窗口以后才留转交参数和结果的栈空间。
    #[inline(never)]
    fn forward_window_call(&self, process: u32, name: &str, a: &Arguments) -> Option<Status> {
        let hwnd = a.get(0);
        // 里头还有再别的进程的（也可能是这边自己的）：只有这边两样都看得到，在这边找
        if name == FIND && self.windows.has_guests(hwnd) {
            return None;
        }
        // 输入连着的（一扇摆在另一扇里头）焦点给得过去，谁都能给（twenty/embfocus.c 的 outer focuses inside）
        if name == "NtUserSetFocus" && self.joined_to(hwnd as u32) {
            return Some(Status(self.focus(hwnd as u32)));
        }
        let values = |kinds: &[Kind]| (0..kinds.len()).map(|which| a.get(which)).collect::<Vec<_>>();
        let outcome = match way(name, a)? {
            Way::Ask(kinds) => self.ask_abroad(process, name, kinds, &values(kinds)),
            Way::Wait(kinds) => {
                let me = Self::thread_id();
                let front = self.in_front(me);
                let mut args = values(kinds);
                // 文档「MoveWindow」「SetWindowPos」：只换 x、y、宽、高，句柄和标志不动。
                if matches!(name, "NtUserMoveWindow" | "NtUserSetWindowPos") {
                    let first = if name == "NtUserMoveWindow" { 1 } else { 2 };
                    let (from, to) = (self.caller_scale(), self.recipient_scale(hwnd));
                    if from != to {
                        for v in &mut args[first..first + 4] {
                            *v = base_nt::metrics::in_scale(*v as i32, from, to) as u64;
                        }
                    }
                }
                let outcome = self.do_abroad(process, name, kinds, &args, None);
                // 前台跟着换过去了的，回程序以前这边先失去激活，同 [`Calls::by_owner`]（two/fore.c 的 `show`、`top`）
                if front && !self.in_front(me) {
                    // 不是用 SetForegroundWindow 让出去的，还拿得回来一回（`use2`、`use3`）
                    self.input.set_may_return(true);
                    self.catch_up_activation(false);
                }
                outcome
            }
            Way::Refuse(code) => {
                if code != 0 {
                    self.set_last_error(code);
                }
                return Some(Status(0));
            }
            Way::Post => {
                let message = a.get(1) as u32;
                if carries_pointers(message) {
                    self.set_last_error(ERROR_MESSAGE_SYNC_ONLY);
                    return Some(Status(0));
                }
                let there = u64::from(message);
                self.ask_abroad(
                    process,
                    name,
                    POST_SHAPE,
                    &[hwnd, there, posted(message, a.get(2)), self.point_abroad(hwnd, message, a.get(3))],
                )
            }
            Way::Send => return Some(self.send_abroad(process, a, false)),
            Way::Shape => return Some(self.shape_abroad(process, name, a)),
        };
        Some(self.answered_abroad(outcome))
    }

    /// 文档「SendMessageW」「SendMessageTimeoutW」：本桌面所有顶层窗口，逐窗使用完整超时。
    /// 先取一份名单，外进程的走原有的消息搬运和等待，在这里留下本进程的给调用方处理。
    pub(super) fn broadcast_targets<'a>(&'a self, a: &'a Arguments) -> impl Iterator<Item = u32> + 'a {
        self.windows.everywhere_on(self.desktop_id()).into_iter().filter(move |&window| {
            let Some(process) = self.owner_abroad(window.into()) else { return true };
            let args = [window.into(), a.get(1), a.get(2), a.get(3), a.get(4), a.get(5), a.get(6)];
            self.send_abroad(process, &Arguments::over(&args), true);
            false
        })
    }

    /// 发消息（文档「SendMessageW」「SendMessageTimeoutW」「SendNotifyMessageW」）
    fn send_abroad(&self, process: u32, a: &Arguments, broadcast: bool) -> Status {
        let (hwnd, message, lparam, how) = (a.get(0), a.get(1) as u32, a.get(3), a.get(5) as u32);
        let notify = how == MESSAGE_CALL_SEND_NOTIFY;
        let settings = broadcast && notify && matches!(message, 0x1a | 0x1b);
        let sync_only = notify && !settings && refuses_notify(message, lparam);
        // SendMessageTimeout 的「成没成」写在这里面。程序那边没先清过，没发出去的也要写
        let block = if how == MESSAGE_CALL_SEND_MESSAGE_TIMEOUT { a.get(4) } else { 0 };
        let not_sent = || {
            if block != 0 {
                self.memory.write(block + 8, &0u64.to_le_bytes());
            }
            Status(0)
        };
        // WM_MDICREATE 只有自己的进程发得了（xmsg.c 的 `mdicreate`）
        if let Some(code) = never_sent(message).or((message == 0x220).then_some(0)) {
            if code != 0 {
                self.set_last_error(code);
            }
            return not_sent();
        }
        if sync_only || is_private(message, lparam) {
            let refused = if sync_only { ERROR_MESSAGE_SYNC_ONLY } else { ERROR_ACCESS_DENIED };
            self.set_last_error(refused);
            return not_sent();
        }
        // 自己画的列表框、组合框给的是数据还是字，看那边窗口的样式
        let keeps_text = keeps_text(message, || self.windows.see(hwnd, |w| w.style).unwrap_or(0));
        if lparam == 0 && needs_place(message, keeps_text) {
            return not_sent();
        }
        let there = u64::from(message);
        let wparam = sent(message, a.get(2));
        // 问字多长的几条，lParam 送到时是 0（xmsg.c 的 `sweep_e`）
        let measures = matches!(message, 0xE | 0x149 | 0x18A);
        let lparam = if measures { 0 } else { self.point_abroad(hwnd, message, lparam) };
        let sent = [hwnd, there, wparam, lparam, block | u64::from(settings), how.into(), a.get(6), keeps_text.into()];
        if let Some(length) = length_message(message).filter(|_| !notify) {
            return self.fetch_text_abroad(process, sent, length);
        }
        let outcome = self.send_there(process, &sent);
        self.sent_abroad(&sent, outcome)
    }

    /// 发一条，参数照 [`send_shape`]
    fn send_there(&self, process: u32, sent: &Sent) -> Result<Outcome, Status> {
        let (kinds, how) = (send_shape(sent), sent[5] as u32);
        if how == MESSAGE_CALL_SEND_NOTIFY {
            return self.ask_abroad(process, MESSAGE_CALL, &kinds, sent);
        }
        let patience = (how == MESSAGE_CALL_SEND_MESSAGE_TIMEOUT).then(|| {
            let asked = self.memory.read_i64(sent[4]).unwrap_or(0) as u64;
            (asked as u32, Duration::from_millis(asked >> 32))
        });
        self.do_abroad(process, MESSAGE_CALL, &kinds, sent, patience)
    }

    /// 发过去的答案给程序。没交成的，SendMessageTimeout 成没成那一格写 0（取字的前一步可能已经写成 1）；参数指着的还不会搬：出声，答 0
    fn sent_abroad(&self, sent: &Sent, outcome: Result<Outcome, Status>) -> Status {
        if outcome.is_err() && sent[5] as u32 == MESSAGE_CALL_SEND_MESSAGE_TIMEOUT && sent[4] != 0 {
            self.memory.write(sent[4] + 8, &0u64.to_le_bytes());
        }
        let code = match outcome {
            Err(Status::TIMEOUT) => ERROR_TIMEOUT,
            // 结构自己说的大小不对（xmsg.c 的 `sweep_53`、`sweep_33f`）
            Err(Status::INVALID_PARAMETER) => ERROR_INVALID_PARAMETER,
            // 指着的地方读不了、写不了：错误码不动（xmsg.c 的 `lb_add_bad`、xlarge.c 的 `copy_bad`），
            // 两个参数都指着的几条不是（`em_getsel_bad`）
            Err(Status::ACCESS_VIOLATION) if !matches!(sent[1], 0xB0 | 0xE3 | 0x140) => return Status(0),
            Err(Status::NOT_IMPLEMENTED) => {
                let name = "给别的进程的窗口发这条消息，参数指着的东西搬不过去";
                self.not_done(MESSAGE_CALL, sent[1] as u32, Some(name));
                ERROR_CALL_NOT_IMPLEMENTED
            }
            outcome => return self.answered_abroad(outcome),
        };
        self.set_last_error(code);
        Status(0)
    }

    /// 取列表框、组合框一项的字（文档「LB_GETTEXT」「CB_GETLBTEXT」）：程序没说地方有多大，先发 `length` 问那一项多长
    /// （真 Windows 也先问，xctl.c 的 `shape_more`），字放在自己备的一块里，再照窗口答的长短抄给程序，多的一个字节也不写（`lb_get`）。
    /// 答 -1 的（没有这一项）不写。不存字的给的是那一项的数据：真 Windows 当字抄到头一个 0 为止、答 4（`raw_get`、xmsg.c 的 `lb_item_gettext`）
    fn fetch_text_abroad(&self, process: u32, given: Sent, length: u32) -> Status {
        let (to, block, unit) = (given[3], given[4], if given[6] as u32 != 0 { 1 } else { 2 });
        let keeps_text = given[MESSAGE_ROOM] != 0;
        let send = |sent: &Sent| -> Result<i64, Status> {
            let outcome = self.send_there(process, sent);
            // SendMessageTimeout 没成的（那一格是 0），错误码已经在答案里
            let done = block == 0 || self.memory.read_i64(block + 8) != Some(0);
            match outcome {
                Ok(Outcome { status, high, .. }) if done => Ok((u64::from(high) << 32 | u64::from(status.0)) as i64),
                outcome => Err(self.sent_abroad(&given, outcome)),
            }
        };
        let fetch = || -> Result<i64, Status> {
            let mut sent = given;
            (sent[1], sent[3]) = (length.into(), 0);
            let long = send(&sent)?;
            if long < 0 || to == 0 {
                return Ok(-1);
            }
            // 多长是那边的窗口过程答的，什么数都可能：一趟搬不下的不备地方
            let units = (long as u64).saturating_add(1 + SPARE);
            if units.saturating_mul(unit) > LARGEST_SENT {
                return Err(self.sent_abroad(&given, Err(Status::NOT_IMPLEMENTED)));
            }
            // 8 个字节对齐；不存字的那 8 个字节也放得下
            let mut room = vec![0u64; (units * unit).div_ceil(8) as usize];
            sent = given;
            sent[3] = room.as_mut_ptr() as u64;
            if keeps_text {
                sent[MESSAGE_ROOM] = units;
            }
            let answer = send(&sent)?;
            if answer < 0 {
                return Ok(answer);
            }
            let (answer, most) =
                if keeps_text { (answer, (answer as u64).saturating_add(1).min(units) * unit) } else { (4, 8) };
            let mut text = vec![0; most as usize];
            let read = self.memory.read(sent[3], &mut text);
            if !keeps_text {
                text.truncate(through_end(&text, unit as usize));
            }
            // 程序给的地方写不了答 -1（`lb_gettext_bad`）
            let written = read && self.memory.write(to, &text);
            Ok(if written { answer } else { -1 })
        };
        fetch().map_or_else(|status| status, |answer| wide(answer as u64))
    }

    /// 那边答的：错误码设上，高 32 位带上。那边没了就是窗口不在
    pub(super) fn answered_abroad(&self, outcome: Result<Outcome, Status>) -> Status {
        match outcome {
            Ok(outcome) => {
                if let Some(code) = outcome.error {
                    self.set_last_error(code);
                }
                wide(u64::from(outcome.high) << 32 | u64::from(outcome.status.0))
            }
            Err(status) => {
                if status == Status::NOT_IMPLEMENTED {
                    self.not_done("别的进程的窗口", 0, None);
                }
                // 程序给的地方读不了、写不了（xctl.c 的 `bad_line`）
                let bad_place = status == Status::ACCESS_VIOLATION;
                self.set_last_error(if bad_place { ERROR_NOACCESS } else { ERROR_INVALID_WINDOW_HANDLE });
                Status(0)
            }
        }
    }

    pub(super) fn ask_abroad(
        &self,
        process: u32,
        name: &str,
        kinds: &[Kind],
        values: &[u64],
    ) -> Result<Outcome, Status> {
        let elsewhere = self.abroad().ok_or(Status::NOT_IMPLEMENTED)?;
        let parcel = Parcel { asker: Self::thread_id(), ..Parcel::pack(kinds, values, &self.memory)? };
        let mut outcome = elsewhere.run_in(process, name, &parcel, ReplyWait::Quick)?;
        parcel.settle(std::mem::take(&mut outcome.answers), &self.memory)?;
        Ok(outcome)
    }

    /// 同 [`Calls::ask_abroad`]，要等那边的窗口过程。`patience`：SendMessageTimeout 的标志、最多等多久
    pub(super) fn do_abroad(
        &self,
        process: u32,
        name: &str,
        kinds: &[Kind],
        values: &[u64],
        patience: Option<(u32, Duration)>,
    ) -> Result<Outcome, Status> {
        let parcel = Parcel { asker: Self::thread_id(), ..Parcel::pack(kinds, values, &self.memory)? };
        let kept = parcel.kept();
        let mut outcome = self.wait_abroad(process, name, parcel, patience)?;
        kept.settle(std::mem::take(&mut outcome.answers), &self.memory)?;
        Ok(outcome)
    }

    /// 交过去、等答案。这条线程有消息队列的话，等的时候别人发给它的照样做（文档「SendMessageW」：等的线程照样处理
    /// nonqueued messages），所以由另一条线程去问
    fn wait_abroad(
        &self,
        process: u32,
        name: &str,
        parcel: Parcel,
        patience: Option<(u32, Duration)>,
    ) -> Result<Outcome, Status> {
        // 微软「SendMessageW」「SendMessageTimeoutW」「WaitForInputIdle」。应用要求无限等、
        // 还在响应就续等的，不能强行截断。底座自己的调用给五秒，沿用一秒传输余量。
        // 没有消息队列、代办线程开不出来时也用同一截止时刻，不能只叫醒前台而留下代办线程。
        let (flags, longest) = patience.unwrap_or((0, send::SYSTEM_WAIT));
        let forever = patience.is_none() && matches!(name, MESSAGE_CALL | idle::NAME)
            || flags & SMTO_NOTIMEOUTIFNOTHUNG != 0
            || (longest.is_zero() && name != idle::NAME);
        let until = (!forever).then(|| Instant::now() + longest + Duration::from_secs(1));
        let wait = ReplyWait::Procedure(until);
        let me = Self::thread_id();
        let listens = self.queues.lock().unwrap_or_else(PoisonError::into_inner).contains_key(&me);
        let Some(errand) = self.errand.get().filter(|_| listens) else {
            return self.abroad().ok_or(Status::NOT_IMPLEMENTED)?.run_in(process, name, &parcel, wait);
        };
        let letter = Arc::new(Letter::new(0, 0, 0, 0, &[], false, How::Wait, me));
        let back = Back::default();
        errand(process, name, parcel, letter.clone(), back.clone(), wait);
        self.hold_on(&letter, flags & SMTO_BLOCK == 0, until, false);
        let done = back.lock().unwrap_or_else(PoisonError::into_inner).take();
        done.unwrap_or(Err(Status::TIMEOUT))
    }

    /// 在别的进程里也找找（文档「FindWindowW」）：这边没找到、又没说从哪个往后找的时候。参数同 `NtUserFindWindowEx`
    pub(super) fn find_abroad(&self, a: &Arguments, desktop: u64) -> u32 {
        let Some(elsewhere) = self.abroad() else { return 0 };
        let kinds = [Kind::Value, Kind::Value, Kind::Text16, Kind::Text16, Kind::Value];
        let Ok(parcel) = Parcel::pack(&kinds, &[a.get(0), 0, a.get(2), a.get(3), desktop], &self.memory) else {
            return 0;
        };
        let found =
            |process: u32| elsewhere.run_in(process, FIND, &parcel, ReplyWait::Quick).ok().map(|found| found.status.0);
        elsewhere.with_windows().into_iter().filter_map(found).find(|&hwnd| hwnd != 0).unwrap_or(0)
    }

    /// 摆别的进程的一扇窗口，数是程序给的原样：等它摆完
    pub(super) fn place_abroad(&self, p: &base_nt::window::WindowPos) {
        let Some(process) = self.home_of(p.hwnd as u32) else { return };
        // 换成那边的单位，和直接叫 SetWindowPos 的一样（[`Calls::on_anothers_window`]）
        let (from, to) = (self.caller_scale(), self.recipient_scale(p.hwnd));
        let number = |v: i32| base_nt::metrics::in_scale(v, from, to) as i64 as u64;
        let values = [p.hwnd, p.after, number(p.x), number(p.y), number(p.cx), number(p.cy), p.flags.into()];
        let _ = self.do_abroad(process, "NtUserSetWindowPos", &[Kind::Value; 7], &values, None);
    }

    /// 别的进程的窗口 `hwnd` 是不是这个类、这个标题（都折过大小写，没给的不看）：FindWindowEx 在一扇窗口里头找的时候用
    /// （twenty/embedded.c 的 find by class、by title）
    pub(super) fn called_abroad(&self, hwnd: u32, class: Option<&[u16]>, title: Option<&[u16]>) -> bool {
        let Some(process) = self.home_of(hwnd) else { return false };
        // 类名最多 256 个字（文档「WNDCLASSEXW」）
        let same_class = |wanted: &[u16]| {
            let mut text = [0u16; 260];
            let mut name = [u64::from((text.len() * 2) as u16) << 16, text.as_mut_ptr() as u64];
            let values = [hwnd.into(), 0, name.as_mut_ptr() as u64];
            let kinds = [Kind::Value, Kind::Value, Kind::Name];
            let answer = self.ask_abroad(process, "NtUserGetClassName", &kinds, &values);
            let got = answer.map_or(0, |answer| answer.status.0 as usize);
            text.get(..got).is_some_and(|text| fold(text) == wanted)
        };
        let same_title = |wanted: &[u16]| {
            // 多备一格放末尾的 0，再多一格看得出更长的
            let mut text = vec![0u16; wanted.len() + 2];
            let values = [hwnd.into(), text.as_mut_ptr() as u64, text.len() as u64];
            let kinds = [Kind::Value, Kind::OutUnits(2), Kind::Value];
            let answer = self.ask_abroad(process, "NtUserInternalGetWindowText", &kinds, &values);
            let got = answer.map_or(0, |answer| answer.status.0 as usize);
            text.get(..got).is_some_and(|text| fold(text) == wanted)
        };
        class.is_none_or(same_class) && title.is_none_or(same_title)
    }

    /// 给别的进程的线程投递消息（文档「PostThreadMessageW」）：按线程号找，不要求开过窗口。
    /// 答配额已满也是找到了，保留错误码，不能接着找、最后误报线程不存在。
    pub(super) fn post_thread_abroad(&self, a: &Arguments) -> Option<Outcome> {
        let elsewhere = self.abroad()?;
        let message = a.get(1) as u32;
        let wparam = sent(message, a.get(2));
        let try_there = |process: u32| {
            let there = u64::from(message);
            let done = self.ask_abroad(process, POST_THREAD, POST_SHAPE, &[a.u32(0).into(), there, wparam, a.get(3)]);
            done.ok().filter(|r| r.status.0 != 0 || r.error == Some(base_nt::queue::ERROR_NOT_ENOUGH_QUOTA))
        };
        elsewhere.queue_processes(a.u32(0)).into_iter().find_map(try_there)
    }

    /// 问别的进程的线程（文档「GetGUIThreadInfo」）：有消息队列但没开窗的也问得到。
    /// 都没有的答 None
    pub(super) fn gui_thread_abroad(&self, a: &Arguments) -> Option<Status> {
        let ask = |process: u32| {
            let outcome = self.ask_abroad(process, GUI_THREAD, GUI_THREAD_SHAPE, &[a.u32(0).into(), a.get(1)]);
            outcome.ok().map(|outcome| outcome.status).filter(|status| status.0 != 0)
        };
        self.abroad()?.queue_processes(a.u32(0)).into_iter().find_map(ask)
    }

    /// 同上，知道是 `process` 的线程 `thread`，GUITHREADINFO 放在 `at`
    pub(super) fn gui_thread_of(&self, process: u32, thread: u64, at: u64) -> Option<Status> {
        let outcome = self.ask_abroad(process, GUI_THREAD, GUI_THREAD_SHAPE, &[thread, at]);
        outcome.ok().map(|outcome| outcome.status).filter(|status| status.0 != 0)
    }

    /// 别的进程里有没有这条带队列的线程
    pub(super) fn has_thread_abroad(&self, thread: u32) -> bool {
        let mut info = [0u32; 18];
        info[0] = 72;
        let values = [thread.into(), info.as_mut_ptr() as u64];
        self.gui_thread_abroad(&Arguments::over(&values)).is_some()
    }

    /// 窗口是哪个别的进程的
    pub(super) fn owner_abroad(&self, hwnd: u64) -> Option<u32> {
        self.abroad()?.window_owner(hwnd)
    }

    /// 窗口是哪个进程、哪条线程开的，别的进程的也答；不在答 None
    pub(super) fn maker_of(&self, hwnd: u64) -> Option<(u32, u32)> {
        // nofront.c 的 desktop，GetWindowThreadProcessId 不能把桌面算给调用者。
        if hwnd as u32 == DESKTOP {
            return Some((base_nt::process::id_from_mac(crate::progman::DESKTOP_MAC), crate::progman::DESKTOP_THREAD));
        }
        if matches!(hwnd as u32, base_nt::window::SHELL | base_nt::window::TRAY) {
            return Some((crate::progman::process(), crate::progman::THREAD));
        }
        if let Some(thread) = self.windows.with(hwnd, |w| w.thread) {
            return Some((base_nt::process::this_id(), thread as u32));
        }
        let card = self.windows.card(hwnd)?;
        Some((base_nt::process::id_from_mac(self.home_of(card.hwnd)?), card.thread))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GWL_STYLE: i32 = -16;

    /// 交过来的窗口调用参数该是什么样，和这边交过去时是同一份；这边不会这样交的不收
    #[test]
    fn only_calls_this_side_would_send_arrive() {
        let arrives = |name: &str, given: &[u64]| {
            let mut all = [0; 16];
            all[..given.len()].copy_from_slice(given);
            arrives(name, &Arguments::over(&all))
        };
        use Kind::*;
        // IsTouchWindow 只收数值，收到代办登记、撤销的请求也不执行。
        let touch = |code: u32| arrives(HWND_PARAM, &[9, 0, code.into()]);
        assert_eq!(touch(CALL_HWND_PARAM_TOUCH_QUERY), Some(vec![Value; 3]));
        assert_eq!(touch(CALL_HWND_PARAM_TOUCH_REGISTER), None);
        assert_eq!(touch(CALL_HWND_PARAM_TOUCH_UNREGISTER), None);
        const WM_SETTEXT: u64 = 0xC;
        const WM_GETTEXT: u64 = 0xD;
        let give = |message: u64, how: u32, narrow: u64, lparam: u64| {
            arrives(MESSAGE_CALL, &[9, message, 0, lparam, 0, how.into(), narrow])
        };
        let send = |message: u64, how: u32, narrow: u64| give(message, how, narrow, 0);
        let sent = |wide, result| Some(vec![Value, Value, Value, wide, result, Value, Value, Value]);
        assert_eq!(send(WM_SETTEXT, MESSAGE_CALL_SEND_MESSAGE, 0), sent(Text, Value));
        assert_eq!(send(WM_SETTEXT, MESSAGE_CALL_SEND_MESSAGE, 1), sent(NarrowText, Value));
        assert_eq!(send(WM_GETTEXT, MESSAGE_CALL_SEND_MESSAGE_TIMEOUT, 0), sent(GiveText(2, 2), Both(16)));
        // 不等答案的：没有指针的才行
        assert_eq!(send(0x8001, MESSAGE_CALL_SEND_NOTIFY, 0), sent(Value, Value));
        assert_eq!(send(WM_SETTEXT, MESSAGE_CALL_SEND_NOTIFY, 0), None);
        // 带指针、这里还不会搬、照数交的（WM_GESTURENOTIFY）一样不收；空的收，等着的也收
        const WM_GESTURENOTIFY: u64 = 0x11A;
        assert_eq!(give(WM_GESTURENOTIFY, MESSAGE_CALL_SEND_NOTIFY, 0, 0x5000), None);
        assert_eq!(give(WM_GESTURENOTIFY, MESSAGE_CALL_SEND_NOTIFY, 0, 0), sent(Value, Value));
        assert_eq!(give(WM_GESTURENOTIFY, MESSAGE_CALL_SEND_MESSAGE, 0, 0x5000), sent(Value, Value));
        // 不许跨进程发的（WM_CREATE），这边不交
        assert_eq!(send(1, MESSAGE_CALL_SEND_MESSAGE, 0), None);
        let drop = u64::from(file_drop::WM_DROPFILES);
        assert_eq!(arrives(POST, &[9, drop, 0x1000, 32]), Some(vec![Value, Value, InWide(3), Value]));
        for size in [0, 19, LARGEST + 1, (1 << 32) + 32] {
            assert_eq!(arrives(POST, &[9, drop, 0x1000, size]), None);
        }
        assert_eq!(arrives(POST, &[9, drop, 0, 32]), None);
        // 真 Windows（postdrop.c）：发过去的只有句柄那个数，对方照样收到消息，读不出文件
        assert_eq!(send(drop, MESSAGE_CALL_SEND_MESSAGE, 0), send(0x400, MESSAGE_CALL_SEND_MESSAGE, 0));
        assert_eq!(
            (arrives(POST, &[]).as_deref(), arrives(POST_THREAD, &[]).as_deref()),
            (Some(POST_SHAPE), Some(POST_SHAPE))
        );
        assert_eq!(arrives(idle::NAME, &[]).as_deref(), Some(idle::SHAPE));
        assert_eq!(arrives(GUI_THREAD, &[]), Some(vec![Value, Both(72)]));
        assert_eq!(arrives("NtUserGetClassName", &[]), Some(vec![Value, Value, Name]));
        // 写在牌上的不交过来
        assert_eq!(arrives(HWND_PARAM, &[9, 0, CALL_HWND_PARAM_GET_WINDOW_RECT.into()]), None);
        let long =
            |offset: i32| arrives(HWND_PARAM, &[9, offset as u32 as u64, CALL_HWND_PARAM_GET_WINDOW_LONG_W.into()]);
        assert_eq!((long(0), long(GWL_STYLE), long(GWLP_WNDPROC)), (Some(vec![Value; 3]), None, None));
        assert_eq!((arrives(QUERY, &[9, 5]), arrives(QUERY, &[9, 2])), (Some(vec![Value; 2]), None));
        assert_eq!(arrives(front::NAME, &[]).as_deref(), Some(front::SHAPE));
        assert_eq!(arrives(stage::NAME, &[]).as_deref(), Some(stage::SHAPE));
        // 真 Windows 不许的、这边不交的
        assert_eq!(arrives("NtUserDestroyWindow", &[9]), None);
        // 区域的句柄不过去，矩形过去
        assert_eq!((arrives(shape::SET, &[9]), arrives(shape::GET, &[9])), (None, None));
        assert_eq!(arrives(shape::SET_RECTS, &[9]).as_deref(), Some(shape::SET_SHAPE));
        assert_eq!(arrives(shape::GET_RECTS, &[9]).as_deref(), Some(shape::GET_SHAPE));
        assert_eq!(arrives("NtUserSetWindowLongPtr", &[9, GWLP_WNDPROC as u32 as u64]), None);
        assert_eq!(arrives("NtUserCallHwnd", &[9, 0xffff]), None);
        assert_eq!(arrives("NtUserRedrawWindow", &[9, 0, 0x44]), None);
    }

    #[test]
    fn broadcast_settings_have_a_copy_of_the_text() {
        let mut sent = [1, 0x1a, 0, 0x5000, 1, MESSAGE_CALL_SEND_NOTIFY.into(), 0, 0];
        assert_eq!(arrives(MESSAGE_CALL, &Arguments::over(&sent)).unwrap()[3], Kind::Text);
        sent[4] = 0;
        assert_eq!(arrives(MESSAGE_CALL, &Arguments::over(&sent)), None);
        sent[4] = 1;
        sent[1] = 0x0c;
        assert_eq!(arrives(MESSAGE_CALL, &Arguments::over(&sent)), None);
    }

    /// 等答案的照消息搬，不等的（SendNotifyMessage）回来时那边还没做，带指针的一样也不搬；SendMessageTimeout 的结果要写回
    #[test]
    fn pointers_only_go_with_messages_that_wait() {
        use Kind::*;
        const EM_GETSEL: u32 = 0xB0;
        const LB_ADDSTRING: u32 = 0x180;
        let shape = |message: u32, how: u32| send_shape(&[1, message.into(), 0, 0, 0, how.into(), 0, 1])[2..5].to_vec();
        assert_eq!(shape(EM_GETSEL, MESSAGE_CALL_SEND_MESSAGE), [Give(4), Give(4), Value]);
        assert_eq!(shape(LB_ADDSTRING, MESSAGE_CALL_SEND_MESSAGE_TIMEOUT), [Value, Text, Both(16)]);
        assert_eq!(shape(EM_GETSEL, MESSAGE_CALL_SEND_NOTIFY), [Unmoved, Unmoved, Value]);
        assert_eq!(shape(0x8001, MESSAGE_CALL_SEND_NOTIFY), [Value; 3]);
        // 最后一格是 0：不存字的列表框，给的是数据
        let data = [1, LB_ADDSTRING.into(), 0, 0x5000, 0, MESSAGE_CALL_SEND_MESSAGE.into(), 0, 0];
        assert_eq!(send_shape(&data), [Value; 8]);
    }
}
