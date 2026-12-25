// SPDX-License-Identifier: LGPL-2.1-or-later
//! 别的进程的窗口（真 Windows 的答案 tools/nt-answers/firefox/xwin.c）。
//!
//! 窗口句柄整个桌面一份（[`crate::shared`] 的 `ranges` 记着哪一段是谁的）。平常的处理函数只看这个进程的窗口表；
//! 分派的地方（[`Calls::by_number`]）先看头一个参数是不是别的进程的窗口，是的话交到那边、用同一个处理函数跑
//! （[`Calls::run_for_another`]），答的值、错误码、写到程序内存里的都带回来。
//!
//! - 问的（多大、什么样式、什么字）马上就有答案；
//! - 发消息、挪窗口这些要等那边的窗口过程，等的时候别人发给这条线程的消息照样做（[`Calls::wait_abroad`]），不然两个进程互相发就都卡住；
//! - 不许做的（销毁、给焦点、换窗口过程）答 0、错误码 5，和真 Windows 一样（`destroy`、`set_focus`、`set_wndproc`）。
//!
//! 发过去的系统消息（0 到 WM_USER-1）参数指着的内容跟着搬（[`message_shape`]，tools/nt-answers/firefox/xctl.c）；还不会搬的几条
//! （WM_MDICREATE、WM_NCCALCSIZE、WM_HELP、WM_GETTITLEBARINFOEX 这些）出声、答 0、错误码 120，不把这边的地址交过去。
//!
//! 还没做的：画别的进程的窗口（GetDC）、在别的进程的窗口里建子窗口、SendMessageCallback、广播给别的进程、
//! 给没开窗口的进程的线程投递消息、问它（GetGUIThreadInfo 答没有这条线程）、前台窗口归别的进程时问得到它；注册的消息、类、剪贴板格式的号两个进程不一样（真 Windows 一样），投递、发过去的消息号照名字换成那边的。

use super::*;
use crate::wine::*;
use base_nt::duplicate::Elsewhere;
use base_nt::letter::{How, Letter, SMTO_BLOCK, SMTO_NOTIMEOUTIFNOTHUNG};
use base_nt::remote::{
    carries_pointers, is_private, keeps_text, length_message, message_shape, needs_place, posted_wparam,
    refuses_notify, sent_wparam,
};
use base_nt::remote::{Kind, Outcome, Parcel, LARGEST, LISTING_SHAPE, MESSAGE_ROOM, NAMED_SHAPE};
use base_nt::window::DESKTOP;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

pub(super) const MESSAGE_CALL: &str = "NtUserMessageCall";
const POST: &str = "NtUserPostMessage";
const FIND: &str = "NtUserFindWindowEx";
const LIST: &str = "NtUserBuildHwndList";
const REGISTER: &str = "NtUserRegisterWindowMessage";
const POST_THREAD: &str = "NtUserPostThreadMessage";
const HWND_PARAM: &str = "NtUserCallHwndParam";
const GUI_THREAD: &str = "NtUserGetGUIThreadInfo";

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_NOACCESS: u32 = 998;
pub(super) const ERROR_MESSAGE_SYNC_ONLY: u32 = 1159;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
const ERROR_TIMEOUT: u32 = 1460;
/// 文档「SetWindowLongPtrW」
const GWLP_WNDPROC: i32 = -4;
const GWL_STYLE: i32 = -16;
/// 注册的消息从这里起（文档「RegisterWindowMessageW」）
const REGISTERED: u32 = 0xC000;
/// 列别的进程的窗口先准备几格，不够照它说的再问
const LIST_ROOM: usize = 256;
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
            CALL_HWND_GET_PARENT
            | CALL_HWND_GET_DPI_FOR_WINDOW
            | CALL_HWND_GET_WINDOW_DPI_AWARENESS_CONTEXT
            | CALL_HWND_GET_WINDOW_TEXT_LENGTH
            | CALL_HWND_IS_WINDOW
            | CALL_HWND_IS_WINDOW_ENABLED
            | CALL_HWND_IS_WINDOW_UNICODE
            | CALL_HWND_IS_WINDOW_VISIBLE
            | CALL_HWND_GET_FULL_WINDOW_HANDLE => Way::Ask(&[Value; 2]),
            _ => return None,
        },
        HWND_PARAM => match a.get(2) as u32 {
            CALL_HWND_PARAM_CLIENT_TO_SCREEN | CALL_HWND_PARAM_SCREEN_TO_CLIENT => Way::Ask(&[Value, Both(8), Value]),
            CALL_HWND_PARAM_GET_WINDOW_RECT | CALL_HWND_PARAM_GET_CLIENT_RECT => Way::Ask(&[Value, Points(16), Value]),
            CALL_HWND_PARAM_GET_WINDOW_THREAD => Way::Ask(&[Value, Both(4), Value]),
            // `Affinity/shell`
            CALL_HWND_PARAM_SET_DISPLAY_AFFINITY => Way::Refuse(ERROR_ACCESS_DENIED),
            CALL_HWND_PARAM_GET_WINDOW_RELATIVE
            | CALL_HWND_PARAM_IS_CHILD
            | CALL_HWND_PARAM_MONITOR_FROM_WINDOW
            | CALL_HWND_PARAM_GET_CLASS_LONG_A
            | CALL_HWND_PARAM_GET_CLASS_LONG_W
            | CALL_HWND_PARAM_GET_CLASS_LONG_PTR_A
            | CALL_HWND_PARAM_GET_CLASS_LONG_PTR_W => Way::Ask(&[Value; 3]),
            CALL_HWND_PARAM_GET_WINDOW_LONG_A
            | CALL_HWND_PARAM_GET_WINDOW_LONG_W
            | CALL_HWND_PARAM_GET_WINDOW_LONG_PTR_A
            | CALL_HWND_PARAM_GET_WINDOW_LONG_PTR_W => long(a.get(1), Way::Ask(&[Value; 3])),
            _ => return None,
        },
        "NtUserGetAncestor" => Way::Ask(&[Value; 2]),
        "NtUserGetClassName" => Way::Ask(&[Value, Value, Name]),
        "NtUserInternalGetWindowText" => Way::Ask(&[Value, OutUnits(2), Value]),
        "NtUserGetWindowPlacement" => Way::Ask(&[Value, Both(44)]),
        "NtUserGetWindowDisplayAffinity" => Way::Ask(&[Value, Both(4)]),
        "NtUserGetProp" | "NtUserRemoveProp" => Way::Ask(&[Value, Text]),
        "NtUserSetProp" => Way::Ask(&[Value, Text, Value]),
        FIND => Way::Ask(&[Value, Value, Text16, Text16, Value]),
        "NtUserGetUpdateRect" => Way::Wait(&[Value, Both(16), Value]),
        "NtUserInvalidateRect" => Way::Ask(&[Value, Look(16), Value]),
        "NtUserSetWindowLong" | "NtUserSetWindowLongPtr" => long(a.get(1), Way::Wait(&[Value; 4])),
        "NtUserSetWindowPos" => Way::Wait(&[Value; 7]),
        "NtUserMoveWindow" => Way::Wait(&[Value; 6]),
        "NtUserShowWindow" | "NtUserEnableWindow" => Way::Wait(&[Value; 2]),
        "NtUserShowWindowAsync" => Way::Ask(&[Value; 2]),
        "NtUserSetWindowPlacement" => Way::Wait(&[Value, Look(44)]),
        "NtUserSetForegroundWindow" => Way::Wait(&[Value]),
        // 要画的地方是 HRGN 的（第三个参数）交不过去
        "NtUserRedrawWindow" if a.get(2) == 0 => Way::Wait(&[Value, Look(16), Value, Value]),
        "NtUserDestroyWindow" | "NtUserSetFocus" | "NtUserSetTimer" => Way::Refuse(ERROR_ACCESS_DENIED),
        "NtUserSetCapture" => Way::Refuse(0),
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
    matches!(name, "NtUserCallHwnd" | HWND_PARAM | MESSAGE_CALL | POST | FIND | LIST | "NtUserRedrawWindow")
        || matches!(name, shape::SET | shape::GET)
        || [
            "NtUserGetAncestor",
            "NtUserGetClassName",
            "NtUserInternalGetWindowText",
            "NtUserGetWindowPlacement",
            "NtUserGetWindowDisplayAffinity",
            "NtUserGetProp",
            "NtUserRemoveProp",
            "NtUserSetProp",
            "NtUserGetUpdateRect",
            "NtUserInvalidateRect",
            "NtUserSetWindowLong",
            "NtUserSetWindowLongPtr",
            "NtUserSetWindowPos",
            "NtUserMoveWindow",
            "NtUserShowWindow",
            "NtUserEnableWindow",
            "NtUserShowWindowAsync",
            "NtUserSetWindowPlacement",
            "NtUserSetForegroundWindow",
            "NtUserDestroyWindow",
            "NtUserSetFocus",
            "NtUserSetTimer",
            "NtUserSetCapture",
        ]
        .contains(&name)
}

/// 别的进程能要这里跑的窗口调用
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(super) fn known(name: &str) -> bool {
    looks_abroad(name)
        || matches!(name, REGISTER | POST_THREAD | GUI_THREAD | idle::NAME | shape::SET_RECTS | shape::GET_RECTS)
}

/// 问别的进程的线程：线程号、GUITHREADINFO
const GUI_THREAD_SHAPE: &[Kind] = &[Kind::Value, Kind::Both(72)];

/// 投递，和给线程投递
const POST_SHAPE: &[Kind] = &[Kind::Value; 4];

/// 发消息的（[`Way::Send`]）交过去的参数：窗口、消息、wParam、lParam、结果、哪一种、A 还是 W，再加一格 [`MESSAGE_ROOM`]
type Sent = [u64; MESSAGE_ROOM + 1];

/// [`Sent`] 里哪些指着东西，只看这些数就算得出来。
/// SendMessageTimeout 的结果指着 `{ UINT 标志; UINT 等多久; DWORD_PTR 成没成 }`，那边照着等、写成没成；
/// 不等答案的（SendNotifyMessage）指着的内容留不到那边做的时候，带指针的不搬
fn send_shape(sent: &Sent) -> [Kind; MESSAGE_ROOM + 1] {
    use Kind::*;
    let how = sent[5] as u32;
    let mut moved = message_shape(sent[1] as u32, sent[2], sent[6] as u32 != 0, sent[MESSAGE_ROOM] != 0);
    if how == MESSAGE_CALL_SEND_NOTIFY {
        moved = moved.map(|kind| if kind == Value { Value } else { Unmoved });
    }
    let result = if how == MESSAGE_CALL_SEND_MESSAGE_TIMEOUT { Both(16) } else { Value };
    [Value, Value, moved[0], moved[1], result, Value, Value, Value]
}

/// 别的进程交过来的窗口调用，参数该是什么样。这边不会这样交的（不许做的、不许跨进程发的、不等人却带着指针的消息）答 None
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(super) fn arrives(name: &str, a: &Arguments) -> Option<Vec<Kind>> {
    let shape = match name {
        LIST => LISTING_SHAPE,
        REGISTER => NAMED_SHAPE,
        POST_THREAD => POST_SHAPE,
        GUI_THREAD => GUI_THREAD_SHAPE,
        idle::NAME => idle::SHAPE,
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
                let refused = is_private(message, sent[3]) || notify && refuses_notify(message, sent[3]);
                return (!refused && !kinds.contains(&Kind::Unmoved)).then(|| kinds.to_vec());
            }
        },
    };
    Some(shape.to_vec())
}

/// 替这条线程跑一趟：在别的线程上把调用交过去，等到了答案放进 [`Back`]、答这封信（[`Calls::by_number`] 装上）
pub(super) type Errand = Box<dyn Fn(u32, &str, Parcel, Arc<Letter>, Back) + Send + Sync>;
/// 跑回来的答案放在哪
pub(super) type Back = Arc<std::sync::Mutex<Option<Result<Outcome, Status>>>>;

thread_local! {
    /// 这条线程正在替别的进程跑一个调用：设的错误码收在这里
    static FOR_ANOTHER: std::cell::Cell<Option<Option<u32>>> = const { std::cell::Cell::new(None) };
}

/// 替别的进程跑 `f`：答它的结果和它设的错误码
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(super) fn for_another<R>(f: impl FnOnce() -> R) -> (R, Option<u32>) {
    FOR_ANOTHER.set(Some(None));
    let done = f();
    (done, FOR_ANOTHER.take().flatten())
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
    let running = FOR_ANOTHER.get().is_some();
    if running {
        FOR_ANOTHER.set(Some(Some(code)));
    }
    running
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 能不能去问别的进程：正在替别人跑的不再问别人（问的是「你这儿有没有」）
    fn abroad(&self) -> Option<&dyn Elsewhere<H>> {
        self.elsewhere.get().map(|elsewhere| &**elsewhere).filter(|_| FOR_ANOTHER.get().is_none())
    }

    /// `name` 的头一个参数是别的进程的窗口、又交得过去的，在那边做完，答它的值；不是的答 None，接着在这边做
    pub(super) fn on_anothers_window(&self, name: &str, a: &Arguments) -> Option<Status> {
        let hwnd = a.get(0);
        let process = self.abroad()?.window_owner(hwnd)?;
        let values = |kinds: &[Kind]| (0..kinds.len()).map(|which| a.get(which)).collect::<Vec<_>>();
        let outcome = match way(name, a)? {
            Way::Ask(kinds) => self.ask_abroad(process, name, kinds, &values(kinds)),
            Way::Wait(kinds) => self.do_abroad(process, name, kinds, &values(kinds), None),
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
                let there = u64::from(self.message_abroad(process, message));
                self.ask_abroad(process, name, POST_SHAPE, &[hwnd, there, posted(message, a.get(2)), a.get(3)])
            }
            Way::Send => return Some(self.send_abroad(process, a)),
            Way::Shape => return Some(self.shape_abroad(process, name, a)),
        };
        Some(self.answered_abroad(outcome))
    }

    /// 发消息（文档「SendMessageW」「SendMessageTimeoutW」「SendNotifyMessageW」）
    fn send_abroad(&self, process: u32, a: &Arguments) -> Status {
        let (hwnd, message, lparam, how) = (a.get(0), a.get(1) as u32, a.get(3), a.get(5) as u32);
        let notify = how == MESSAGE_CALL_SEND_NOTIFY;
        let sync_only = notify && refuses_notify(message, lparam);
        // SendMessageTimeout 的「成没成」写在这里面。程序那边没先清过，没发出去的也要写
        let block = if how == MESSAGE_CALL_SEND_MESSAGE_TIMEOUT { a.get(4) } else { 0 };
        let not_sent = || {
            if block != 0 {
                self.memory.write(block + 8, &0u64.to_le_bytes());
            }
            Status(0)
        };
        if sync_only || is_private(message, lparam) {
            let refused = if sync_only { ERROR_MESSAGE_SYNC_ONLY } else { ERROR_ACCESS_DENIED };
            self.set_last_error(refused);
            return not_sent();
        }
        // 自己画的列表框、组合框给的是数据还是字，看那边窗口的样式
        let keeps_text = keeps_text(message, || {
            let values = [hwnd, i64::from(GWL_STYLE) as u64, CALL_HWND_PARAM_GET_WINDOW_LONG_W.into()];
            self.ask_abroad(process, HWND_PARAM, &[Kind::Value; 3], &values).map_or(0, |outcome| outcome.status.0)
        });
        if lparam == 0 && needs_place(message, keeps_text) {
            return not_sent();
        }
        let there = u64::from(self.message_abroad(process, message));
        let wparam = sent(message, a.get(2));
        let sent = [hwnd, there, wparam, lparam, block, how.into(), a.get(6), keeps_text.into()];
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
        if outcome.is_err() && sent[4] != 0 {
            self.memory.write(sent[4] + 8, &0u64.to_le_bytes());
        }
        let code = match outcome {
            Err(Status::TIMEOUT) => ERROR_TIMEOUT,
            // 结构自己说的大小不对（xmsg.c 的 `sweep_53`、`sweep_33f`）
            Err(Status::INVALID_PARAMETER) => ERROR_INVALID_PARAMETER,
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
    /// 答 -1 的（没有这一项）不写。不存字的给的是那一项的数据：真 Windows 只写低 4 个字节、答 4（`raw_get`）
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
            if units.saturating_mul(unit) > LARGEST {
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
            let (answer, size) =
                if keeps_text { (answer, (answer as u64).saturating_add(1).min(units) * unit) } else { (4, 4) };
            let mut text = vec![0; size as usize];
            if !self.memory.read(sent[3], &mut text) || !self.memory.write(to, &text) {
                return Err(self.sent_abroad(&given, Err(Status::ACCESS_VIOLATION)));
            }
            Ok(answer)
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
        let parcel = Parcel::pack(kinds, values, &self.memory)?;
        let mut outcome = elsewhere.run_in(process, name, &parcel, false)?;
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
        let parcel = Parcel::pack(kinds, values, &self.memory)?;
        let mut outcome = self.wait_abroad(process, name, parcel.clone(), patience)?;
        parcel.settle(std::mem::take(&mut outcome.answers), &self.memory)?;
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
        let me = Self::thread_id();
        let listens = self.queues.lock().unwrap_or_else(PoisonError::into_inner).contains_key(&me);
        let Some(errand) = self.errand.get().filter(|_| listens) else {
            return self.abroad().ok_or(Status::NOT_IMPLEMENTED)?.run_in(process, name, &parcel, true);
        };
        let letter = Arc::new(Letter::new(0, 0, 0, 0, &[], false, How::Wait, me));
        let back = Back::default();
        errand(process, name, parcel, letter.clone(), back.clone());
        // 那边自己会照标志等到时间；这里只防它整个停住了。只要它还有响应就一直等的（SMTO_NOTIMEOUTIFNOTHUNG）、时间给 0 一直等的不设
        let (flags, longest) = patience.unwrap_or((SMTO_NOTIMEOUTIFNOTHUNG, Duration::ZERO));
        let ends = flags & SMTO_NOTIMEOUTIFNOTHUNG == 0 && !longest.is_zero();
        let until = ends.then(|| Instant::now() + longest + Duration::from_secs(1));
        self.hold_on(&letter, flags & SMTO_BLOCK == 0, until);
        let done = back.lock().unwrap_or_else(PoisonError::into_inner).take();
        done.unwrap_or(Err(Status::TIMEOUT))
    }

    /// 消息 `message` 在 `process` 里是几号：注册的消息（文档「RegisterWindowMessageW」）两边的号不一样，照名字在那边注册一次
    fn message_abroad(&self, process: u32, message: u32) -> u32 {
        let atom = u16::try_from(message).ok().filter(|_| message >= REGISTERED);
        let Some(name) = atom.and_then(|atom| self.user_atoms.basic(atom).ok()).map(|basic| basic.name) else {
            return message;
        };
        let there =
            self.abroad().and_then(|abroad| abroad.run_in(process, REGISTER, &Parcel::named(&name), false).ok());
        there.map(|outcome| outcome.status.0).filter(|&there| there != 0).unwrap_or(message)
    }

    /// 在别的进程里也找找（文档「FindWindowW」）：这边没找到、又没说从哪个往后找的时候。参数同 `NtUserFindWindowEx`
    pub(super) fn find_abroad(&self, a: &Arguments, desktop: u64) -> u32 {
        let Some(elsewhere) = self.abroad() else { return 0 };
        let kinds = [Kind::Value, Kind::Value, Kind::Text16, Kind::Text16, Kind::Value];
        let Ok(parcel) = Parcel::pack(&kinds, &[a.get(0), 0, a.get(2), a.get(3), desktop], &self.memory) else {
            return 0;
        };
        let found = |process: u32| elsewhere.run_in(process, FIND, &parcel, false).ok().map(|found| found.status.0);
        elsewhere.with_windows().into_iter().filter_map(found).find(|&hwnd| hwnd != 0).unwrap_or(0)
    }

    /// 给别的进程的线程投递消息（文档「PostThreadMessageW」）：挨个问开着窗口的进程，有这条线程的就放进去。答放了没有
    pub(super) fn post_thread_abroad(&self, a: &Arguments) -> bool {
        let Some(elsewhere) = self.abroad() else { return false };
        let message = a.get(1) as u32;
        let wparam = sent(message, a.get(2));
        let try_there = |process: u32| {
            let there = u64::from(self.message_abroad(process, message));
            let done = self.ask_abroad(process, POST_THREAD, POST_SHAPE, &[a.u32(0).into(), there, wparam, a.get(3)]);
            done.is_ok_and(|done| done.status.0 != 0)
        };
        elsewhere.with_windows().into_iter().any(try_there)
    }

    /// 问别的进程的线程（文档「GetGUIThreadInfo」：活动窗口不在这个进程里也问得到）：挨个问开着窗口的进程，有这条线程的就答。
    /// 都没有的答 None
    pub(super) fn gui_thread_abroad(&self, a: &Arguments) -> Option<Status> {
        let ask = |process: u32| {
            let outcome = self.ask_abroad(process, GUI_THREAD, GUI_THREAD_SHAPE, &[a.u32(0).into(), a.get(1)]);
            outcome.ok().map(|outcome| outcome.status).filter(|status| status.0 != 0)
        };
        self.abroad()?.with_windows().into_iter().find_map(ask)
    }

    /// 开着窗口的别的进程里有没有这条线程
    pub(super) fn has_thread_abroad(&self, thread: u32) -> bool {
        let mut info = [0u32; 18];
        info[0] = 72;
        let values = [thread.into(), info.as_mut_ptr() as u64];
        self.abroad().is_some_and(|elsewhere| {
            let ask = |process| self.ask_abroad(process, GUI_THREAD, GUI_THREAD_SHAPE, &values);
            elsewhere.with_windows().into_iter().any(|process| ask(process).is_ok_and(|found| found.status.0 != 0))
        })
    }

    /// 别的进程的 `NtUserBuildHwndList` 列出来的，一个进程接着一个。`of` 是只问哪个进程
    pub(super) fn list_abroad(&self, a: &Arguments, of: Option<u32>, desktop: u64) -> Vec<u32> {
        let Some(elsewhere) = self.abroad() else { return Vec::new() };
        let ask = |process: u32| -> Option<Vec<u32>> {
            let mut room = LIST_ROOM;
            // 窗口随时会多，照它说的格数多备一些再问；几次都不够就算了
            for _ in 0..4 {
                let parcel = Parcel::listing([0, a.get(1), a.u32(2).into(), desktop, a.u32(4).into()], room);
                let outcome = elsewhere.run_in(process, LIST, &parcel, false).ok()?;
                let mut answers = outcome.answers.into_iter().map(|(_, bytes)| bytes);
                let (list, need) = (answers.next()?, answers.next()?);
                let need = u32::from_le_bytes(*need.first_chunk()?) as usize;
                if outcome.status == Status::SUCCESS {
                    let handles = list.as_chunks::<8>().0.iter().map(|at| u64::from_le_bytes(*at) as u32);
                    // 最后一格是 HWND_BOTTOM
                    return Some(handles.take(need.saturating_sub(1)).collect());
                }
                room = need.max(room) + LIST_ROOM;
            }
            None
        };
        let processes = of.map_or_else(|| elsewhere.with_windows(), |process| vec![process]);
        processes.into_iter().filter_map(ask).flatten().collect()
    }

    /// 窗口是哪个别的进程的
    pub(super) fn owner_abroad(&self, hwnd: u64) -> Option<u32> {
        self.abroad()?.window_owner(hwnd)
    }

    /// 进程 `process` 的窗口 `hwnd` 是哪条线程的；窗口不在了答 None
    pub(super) fn thread_abroad(&self, process: u32, hwnd: u32) -> Option<u32> {
        let values = [hwnd.into(), 0, CALL_HWND_PARAM_GET_WINDOW_THREAD.into()];
        let outcome = self.ask_abroad(process, HWND_PARAM, &[Kind::Value; 3], &values).ok()?;
        Some(outcome.status.0).filter(|&thread| thread != 0)
    }

    /// 窗口的客户区左上角在屏幕的哪儿，别的进程的也行（`map_points`、`map_points_mine`）
    pub(super) fn origin_anywhere(&self, hwnd: u64) -> Option<(i32, i32)> {
        if hwnd == 0 || hwnd as u32 == DESKTOP {
            return Some((0, 0));
        }
        let Some(process) = self.owner_abroad(hwnd) else { return self.client_origin(hwnd) };
        let parcel = Parcel::point(hwnd, CALL_HWND_PARAM_CLIENT_TO_SCREEN.into());
        let outcome = self.abroad()?.run_in(process, HWND_PARAM, &parcel, false).ok()?;
        let (_, point) = outcome.answers.into_iter().next().filter(|_| outcome.status.0 != 0)?;
        let side = |at: usize| Some(i32::from_le_bytes(*point.get(at..)?.first_chunk()?));
        Some((side(0)?, side(4)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 交过来的窗口调用参数该是什么样，和这边交过去时是同一份；这边不会这样交的不收
    #[test]
    fn only_calls_this_side_would_send_arrive() {
        let arrives = |name: &str, given: &[u64]| {
            let mut all = [0; 16];
            all[..given.len()].copy_from_slice(given);
            arrives(name, &Arguments::over(&all))
        };
        use Kind::*;
        const WM_SETTEXT: u64 = 0xC;
        const WM_GETTEXT: u64 = 0xD;
        let give = |message: u64, how: u32, narrow: u64, lparam: u64| {
            arrives(MESSAGE_CALL, &[9, message, 0, lparam, 0, how.into(), narrow])
        };
        let send = |message: u64, how: u32, narrow: u64| give(message, how, narrow, 0);
        let sent = |wide, result| Some(vec![Value, Value, Value, wide, result, Value, Value, Value]);
        assert_eq!(send(WM_SETTEXT, MESSAGE_CALL_SEND_MESSAGE, 0), sent(Text, Value));
        assert_eq!(send(WM_SETTEXT, MESSAGE_CALL_SEND_MESSAGE, 1), sent(NarrowText, Value));
        assert_eq!(send(WM_GETTEXT, MESSAGE_CALL_SEND_MESSAGE_TIMEOUT, 0), sent(OutUnits(2), Both(16)));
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
        assert_eq!(arrives(LIST, &[]).as_deref(), Some(LISTING_SHAPE));
        assert_eq!(arrives(REGISTER, &[]).as_deref(), Some(NAMED_SHAPE));
        assert_eq!(
            (arrives(POST, &[]).as_deref(), arrives(POST_THREAD, &[]).as_deref()),
            (Some(POST_SHAPE), Some(POST_SHAPE))
        );
        assert_eq!(arrives(idle::NAME, &[]).as_deref(), Some(idle::SHAPE));
        assert_eq!(arrives(GUI_THREAD, &[]), Some(vec![Value, Both(72)]));
        assert_eq!(arrives("NtUserGetClassName", &[]), Some(vec![Value, Value, Name]));
        assert_eq!(
            arrives(HWND_PARAM, &[9, 0, CALL_HWND_PARAM_GET_WINDOW_RECT.into()]),
            Some(vec![Value, Points(16), Value])
        );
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

    /// 等答案的照消息搬，不等的（SendNotifyMessage）回来时那边还没做，带指针的一样也不搬；SendMessageTimeout 的结果要写回
    #[test]
    fn pointers_only_go_with_messages_that_wait() {
        use Kind::*;
        const EM_GETSEL: u32 = 0xB0;
        const LB_ADDSTRING: u32 = 0x180;
        let shape = |message: u32, how: u32| send_shape(&[1, message.into(), 0, 0, 0, how.into(), 0, 1])[2..5].to_vec();
        assert_eq!(shape(EM_GETSEL, MESSAGE_CALL_SEND_MESSAGE), [Both(4), Both(4), Value]);
        assert_eq!(shape(LB_ADDSTRING, MESSAGE_CALL_SEND_MESSAGE_TIMEOUT), [Value, Text, Both(16)]);
        assert_eq!(shape(EM_GETSEL, MESSAGE_CALL_SEND_NOTIFY), [Unmoved, Unmoved, Value]);
        assert_eq!(shape(0x8001, MESSAGE_CALL_SEND_NOTIFY), [Value; 3]);
        // 最后一格是 0：不存字的列表框，给的是数据
        let data = [1, LB_ADDSTRING.into(), 0, 0x5000, 0, MESSAGE_CALL_SEND_MESSAGE.into(), 0, 0];
        assert_eq!(send_shape(&data), [Value; 8]);
    }
}
