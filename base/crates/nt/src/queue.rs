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
//! 同步发来的消息（别的线程 SendMessage）、WM_PAINT、WM_TIMER、输入还没做，以后接在这里。

use std::collections::VecDeque;

/// 文档「WM_QUIT」
pub const WM_QUIT: u32 = 0x0012;
/// 文档「GetQueueStatus」：队列里有投递的消息
pub const QS_POSTMESSAGE: u32 = 0x0008;
/// 文档「PeekMessageW」的 wRemoveMsg
pub const PM_REMOVE: u32 = 0x0001;

/// 投递的一条消息；`hwnd` 是完整的窗口句柄，线程消息是 0
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message {
    pub hwnd: u32,
    pub message: u32,
    pub wparam: u64,
    pub lparam: u64,
    /// 投递那一刻的 GetTickCount（文档「MSG」的 time）
    pub time: u32,
}

/// 文档「MSG」，64 位的摆法：hwnd、message（后面空 4 字节）、wParam、lParam、time、pt、lPrivate
pub const MSG_SIZE: usize = 48;

impl Message {
    /// 摆成程序看到的 MSG；鼠标位置（pt）还没有，填 0
    pub fn to_bytes(&self) -> [u8; MSG_SIZE] {
        let mut bytes = [0u8; MSG_SIZE];
        bytes[0..8].copy_from_slice(&u64::from(self.hwnd).to_le_bytes());
        bytes[8..12].copy_from_slice(&self.message.to_le_bytes());
        bytes[16..24].copy_from_slice(&self.wparam.to_le_bytes());
        bytes[24..32].copy_from_slice(&self.lparam.to_le_bytes());
        bytes[32..36].copy_from_slice(&self.time.to_le_bytes());
        bytes
    }

    /// 程序给的 MSG 拆回来（[`Message::to_bytes`] 反过来）；窗口句柄只要低 32 位
    pub fn from_bytes(bytes: &[u8; MSG_SIZE]) -> Message {
        let word = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        let half = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        Message { hwnd: word(0) as u32, message: half(8), wparam: word(16), lparam: word(24), time: half(32) }
    }
}

/// 取哪些：窗口和消息号范围（文档「PeekMessageW」的 hWnd、wMsgFilterMin、wMsgFilterMax）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    pub window: Window,
    pub first: u32,
    pub last: u32,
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
}

/// 一条线程的队列
#[derive(Default, Debug)]
pub struct Queue {
    posted: VecDeque<Message>,
    /// PostQuitMessage 记的退出码，取走以前一直在
    quit: Option<i32>,
    /// 上次 GetQueueStatus、PeekMessage、GetMessage 以后新来的种类（GetQueueStatus 答的低 16 位）
    changed: u32,
}

impl Queue {
    pub fn post(&mut self, message: Message) {
        self.posted.push_back(message);
        self.changed |= QS_POSTMESSAGE;
    }

    /// 文档「PostQuitMessage」：记下退出码；再记一次用新的
    pub fn post_quit(&mut self, code: i32) {
        self.quit = Some(code);
        self.changed |= QS_POSTMESSAGE;
    }

    /// 照过滤条件取一条；`remove` 是 PM_REMOVE。没有可取的答 None。取过以后「新来的」清零（文档「GetQueueStatus」）
    pub fn take(&mut self, filter: Filter, remove: bool) -> Option<Message> {
        self.changed = 0;
        if let Some(at) = self.posted.iter().position(|m| filter.takes(m)) {
            return if remove { self.posted.remove(at) } else { self.posted.get(at).copied() };
        }
        let code = self.quit?;
        if remove {
            self.quit = None;
        }
        Some(Message { hwnd: 0, message: WM_QUIT, wparam: code as u32 as u64, lparam: 0, time: 0 })
    }

    /// 文档「GetQueueStatus」：高 16 位是队列里现在有的种类，低 16 位是上次问过以后新来、还在的；只答 `flags` 里的，
    /// 答过的那几种「新来的」清零
    pub fn status(&mut self, flags: u32) -> u32 {
        let now = if self.posted.is_empty() && self.quit.is_none() { 0 } else { QS_POSTMESSAGE };
        let changed = self.changed & now;
        self.changed &= !flags;
        (now & flags) << 16 | (changed & flags)
    }

    /// 把一个窗口的投递消息都扔掉（窗口销毁时，文档「DestroyWindow」：它的消息不再取得到）
    pub fn forget_window(&mut self, hwnd: u32) {
        self.posted.retain(|m| m.hwnd != hwnd);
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
        Message { hwnd, message, wparam: 0x42, lparam: 0x19, time: 7 }
    }

    fn only(first: u32, last: u32) -> Filter {
        Filter { window: Window::Only(W), first, last }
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
        let any = Filter { window: Window::Any, first: 0, last: 0 };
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
        let any = |first, last| Filter { window: Window::Any, first, last };
        // 投递的还有就先给投递的
        assert_eq!(q.take(any(0, 0), true).map(|m| m.message), Some(LOW));
        let quit = Message { hwnd: 0, message: WM_QUIT, wparam: 37, lparam: 0, time: 0 };
        assert_eq!(q.take(any(MID, HIGH), false), Some(quit));
        assert_eq!(q.take(any(MID, HIGH), false), Some(quit));
        assert_eq!(q.take(any(MID, HIGH), true), Some(quit));
        assert_eq!(q.take(any(WM_QUIT, WM_QUIT), false), None);
    }

    #[test]
    fn negative_exit_codes_are_sign_kept_in_the_low_half() {
        let mut q = Queue::default();
        q.post_quit(-1);
        let any = Filter { window: Window::Any, first: 0, last: 0 };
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
        let m = Message { hwnd: W, message: MID, wparam: 0x1122_3344_5566_7788, lparam: 0x99, time: 0xabcd };
        let b = m.to_bytes();
        assert_eq!(u64::from_le_bytes(b[0..8].try_into().unwrap()), u64::from(W));
        assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()), MID);
        assert_eq!(u64::from_le_bytes(b[16..24].try_into().unwrap()), 0x1122_3344_5566_7788);
        assert_eq!(u64::from_le_bytes(b[24..32].try_into().unwrap()), 0x99);
        assert_eq!(u32::from_le_bytes(b[32..36].try_into().unwrap()), 0xabcd);
        assert_eq!(&b[36..48], &[0u8; 12]);
    }
}
