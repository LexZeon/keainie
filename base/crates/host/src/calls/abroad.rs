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
//! 还没做的：画别的进程的窗口（GetDC）、在别的进程的窗口里建子窗口、SendMessageCallback、广播给别的进程、
//! 给没开窗口的进程的线程投递消息、问它（GetGUIThreadInfo 答没有这条线程）、前台窗口归别的进程时问得到它；注册的消息、类、剪贴板格式的号两个进程不一样（真 Windows 一样），投递、发过去的消息号照名字换成那边的。

use super::*;
use crate::wine::*;
use base_nt::duplicate::Elsewhere;
use base_nt::letter::{How, Letter, SMTO_BLOCK, SMTO_NOTIMEOUTIFNOTHUNG};
use base_nt::remote::{carries_pointers, message_shape, Kind, Outcome, Parcel, LISTING_SHAPE, NAMED_SHAPE};
use base_nt::window::DESKTOP;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

const MESSAGE_CALL: &str = "NtUserMessageCall";
const POST: &str = "NtUserPostMessage";
const FIND: &str = "NtUserFindWindowEx";
const LIST: &str = "NtUserBuildHwndList";
const REGISTER: &str = "NtUserRegisterWindowMessage";
const POST_THREAD: &str = "NtUserPostThreadMessage";
const HWND_PARAM: &str = "NtUserCallHwndParam";
const GUI_THREAD: &str = "NtUserGetGUIThreadInfo";

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_MESSAGE_SYNC_ONLY: u32 = 1159;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
const ERROR_TIMEOUT: u32 = 1460;
/// 文档「SetWindowLongPtrW」
const GWLP_WNDPROC: i32 = -4;
/// 注册的消息从这里起（文档「RegisterWindowMessageW」）
const REGISTERED: u32 = 0xC000;
/// 列别的进程的窗口先准备几格，不够照它说的再问
const LIST_ROOM: usize = 256;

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
        _ => return None,
    })
}

/// 这个调用要不要先看窗口是谁的（分派表建的时候问一次）
pub(super) fn looks_abroad(name: &str) -> bool {
    matches!(name, "NtUserCallHwnd" | HWND_PARAM | MESSAGE_CALL | POST | FIND | LIST | "NtUserRedrawWindow")
        || [
            "NtUserGetAncestor",
            "NtUserGetClassName",
            "NtUserInternalGetWindowText",
            "NtUserGetWindowPlacement",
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
    looks_abroad(name) || matches!(name, REGISTER | POST_THREAD | GUI_THREAD | idle::NAME)
}

/// 投递，和给线程投递
const POST_SHAPE: &[Kind] = &[Kind::Value; 4];

/// 发消息的（[`Way::Send`]）交过去时参数是什么：消息说 wParam、lParam 指着什么；SendMessageTimeout 的第五个指着
/// `{ UINT 标志; UINT 等多久; DWORD_PTR 成没成 }`，那边照着等、写成没成
fn send_shape(a: &Arguments) -> [Kind; 7] {
    let [first, second] = message_shape(a.get(1) as u32, a.get(6) as u32 != 0);
    let result = if a.get(5) as u32 == MESSAGE_CALL_SEND_MESSAGE_TIMEOUT { Kind::Both(16) } else { Kind::Value };
    [Kind::Value, Kind::Value, first, second, result, Kind::Value, Kind::Value]
}

/// 别的进程交过来的窗口调用，参数该是什么样。这边不会这样交的（不许做的、不等人却带着指针的消息）答 None
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(super) fn arrives(name: &str, a: &Arguments) -> Option<Vec<Kind>> {
    let shape = match name {
        LIST => LISTING_SHAPE,
        REGISTER => NAMED_SHAPE,
        POST_THREAD => POST_SHAPE,
        idle::NAME => idle::SHAPE,
        _ => match way(name, a)? {
            Way::Ask(kinds) | Way::Wait(kinds) => kinds,
            Way::Post => POST_SHAPE,
            Way::Refuse(_) => return None,
            // 不等答案的，交过来的几块跑完就没了，指着它们的消息留不住
            Way::Send if a.get(5) as u32 == MESSAGE_CALL_SEND_NOTIFY && carries_pointers(a.get(1) as u32) => {
                return None;
            }
            Way::Send => return Some(send_shape(a).to_vec()),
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
                self.ask_abroad(process, name, POST_SHAPE, &[hwnd, there, a.get(2), a.get(3)])
            }
            Way::Send => return Some(self.send_abroad(process, a)),
        };
        Some(self.answered_abroad(outcome))
    }

    /// 发消息（文档「SendMessageW」「SendMessageTimeoutW」「SendNotifyMessageW」）
    fn send_abroad(&self, process: u32, a: &Arguments) -> Status {
        let (message, wparam, how) = (a.get(1) as u32, a.get(2), a.get(5) as u32);
        let there = u64::from(self.message_abroad(process, message));
        let kinds = send_shape(a);
        let mut values = [a.get(0), there, wparam, a.get(3), 0, u64::from(how), a.get(6)];
        let mut patience = None;
        match how {
            MESSAGE_CALL_SEND_NOTIFY => {
                if carries_pointers(message) {
                    self.set_last_error(ERROR_MESSAGE_SYNC_ONLY);
                    return Status(0);
                }
                return self.answered_abroad(self.ask_abroad(process, MESSAGE_CALL, &kinds, &values));
            }
            MESSAGE_CALL_SEND_MESSAGE_TIMEOUT => {
                values[4] = a.get(4);
                let asked = self.memory.read_i64(a.get(4)).unwrap_or(0) as u64;
                patience = Some((asked as u32, Duration::from_millis(asked >> 32)));
            }
            _ => {}
        }
        match self.do_abroad(process, MESSAGE_CALL, &kinds, &values, patience) {
            // 到时间了：成没成那一格是 0
            Err(Status::TIMEOUT) => {
                self.memory.write(a.get(4) + 8, &0u64.to_le_bytes());
                self.set_last_error(ERROR_TIMEOUT);
                Status(0)
            }
            outcome => self.answered_abroad(outcome),
        }
    }

    /// 那边答的：错误码设上，高 32 位带上。那边没了就是窗口不在
    fn answered_abroad(&self, outcome: Result<Outcome, Status>) -> Status {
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
                self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                Status(0)
            }
        }
    }

    fn ask_abroad(&self, process: u32, name: &str, kinds: &[Kind], values: &[u64]) -> Result<Outcome, Status> {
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
        let posted = |process: u32| {
            let there = u64::from(self.message_abroad(process, a.get(1) as u32));
            let done = self.ask_abroad(process, POST_THREAD, POST_SHAPE, &[a.get(0), there, a.get(2), a.get(3)]);
            done.is_ok_and(|done| done.status.0 != 0)
        };
        elsewhere.with_windows().into_iter().any(posted)
    }

    /// 问别的进程的线程（文档「GetGUIThreadInfo」：活动窗口不在这个进程里也问得到）：挨个问开着窗口的进程，有这条线程的就答。
    /// 都没有的答 None
    pub(super) fn gui_thread_abroad(&self, a: &Arguments) -> Option<Status> {
        /// GUITHREADINFO 多大
        const SIZE: u32 = 72;
        let ask = |process: u32| {
            let outcome = self.ask_abroad(process, GUI_THREAD, &[Kind::Value, Kind::Both(SIZE)], &[a.get(0), a.get(1)]);
            outcome.ok().map(|outcome| outcome.status).filter(|status| status.0 != 0)
        };
        self.abroad()?.with_windows().into_iter().find_map(ask)
    }

    /// 别的进程的 `NtUserBuildHwndList` 列出来的，一个进程接着一个。`of` 是只问哪个进程
    pub(super) fn list_abroad(&self, a: &Arguments, of: Option<u32>, desktop: u64) -> Vec<u32> {
        let Some(elsewhere) = self.abroad() else { return Vec::new() };
        let ask = |process: u32| -> Option<Vec<u32>> {
            let mut room = LIST_ROOM;
            // 窗口随时会多，照它说的格数多备一些再问；几次都不够就算了
            for _ in 0..4 {
                let parcel = Parcel::listing([0, a.get(1), a.get(2), desktop, a.get(4)], room);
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
        let send =
            |message: u64, how: u32, narrow: u64| arrives(MESSAGE_CALL, &[9, message, 0, 0, 0, how.into(), narrow]);
        let sent = |wide, result| Some(vec![Value, Value, Value, wide, result, Value, Value]);
        assert_eq!(send(WM_SETTEXT, MESSAGE_CALL_SEND_MESSAGE, 0), sent(Text, Value));
        assert_eq!(send(WM_SETTEXT, MESSAGE_CALL_SEND_MESSAGE, 1), sent(NarrowText, Value));
        assert_eq!(send(WM_GETTEXT, MESSAGE_CALL_SEND_MESSAGE_TIMEOUT, 0), sent(OutUnits(2), Both(16)));
        // 不等答案的：没有指针的才行
        assert_eq!(send(0x8001, MESSAGE_CALL_SEND_NOTIFY, 0), sent(Value, Value));
        assert_eq!(send(WM_SETTEXT, MESSAGE_CALL_SEND_NOTIFY, 0), None);
        assert_eq!(arrives(LIST, &[]).as_deref(), Some(LISTING_SHAPE));
        assert_eq!(arrives(REGISTER, &[]).as_deref(), Some(NAMED_SHAPE));
        assert_eq!(
            (arrives(POST, &[]).as_deref(), arrives(POST_THREAD, &[]).as_deref()),
            (Some(POST_SHAPE), Some(POST_SHAPE))
        );
        assert_eq!(arrives(idle::NAME, &[]).as_deref(), Some(idle::SHAPE));
        assert_eq!(arrives("NtUserGetClassName", &[]), Some(vec![Value, Value, Name]));
        assert_eq!(
            arrives(HWND_PARAM, &[9, 0, CALL_HWND_PARAM_GET_WINDOW_RECT.into()]),
            Some(vec![Value, Points(16), Value])
        );
        // 真 Windows 不许的、这边不交的
        assert_eq!(arrives("NtUserDestroyWindow", &[9]), None);
        assert_eq!(arrives("NtUserSetWindowLongPtr", &[9, GWLP_WNDPROC as u32 as u64]), None);
        assert_eq!(arrives("NtUserCallHwnd", &[9, 0xffff]), None);
        assert_eq!(arrives("NtUserRedrawWindow", &[9, 0, 0x44]), None);
    }
}
