// SPDX-License-Identifier: MIT
//! 发给别的线程的窗口的消息（文档「SendMessageW」「SendMessageTimeoutW」「SendNotifyMessageW」「SendMessageCallbackW」
//! 「ReplyMessage」「InSendMessageEx」「About Messages and Message Queues」里的 nonqueued messages）。
//!
//! 窗口过程只能在建窗口的那条线程上调，所以发的人把消息放进对面的队列（[`crate::queue::Event::Sent`]），对面取消息时先做它、
//! 答了发的人才接着走。这里是一封信自己的规矩：谁发的、怎么发的、到哪一步了；排队、等、叫醒在宿主。

use crate::window::WindowPos;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// `InSendMessageEx` 答的（文档「InSendMessageEx」）
pub const ISMEX_NOSEND: u32 = 0;
pub const ISMEX_SEND: u32 = 1;
pub const ISMEX_NOTIFY: u32 = 2;
pub const ISMEX_CALLBACK: u32 = 4;
pub const ISMEX_REPLIED: u32 = 8;

/// `SendMessageTimeout` 的标志（文档「SendMessageTimeoutW」）
pub const SMTO_BLOCK: u32 = 1;
pub const SMTO_ABORTIFHUNG: u32 = 2;
pub const SMTO_NOTIMEOUTIFNOTHUNG: u32 = 8;

/// 怎么发的
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// 发的人等着答
    Wait,
    /// 不等、也不要答（SendNotifyMessage）
    Notify,
    /// 不等，答了以后在发的那条线程上调 `callback(窗口, 消息, data, 结果)`（SendMessageCallback）
    Callback { callback: u64, data: u64 },
}

/// 窗口过程答的：返回值、带回来的数据
pub type Answer = (i64, Vec<u8>);

#[derive(Debug, PartialEq, Eq)]
enum State {
    /// 还在对面的队列里
    Waiting,
    /// 对面正在做
    Handling,
    Answered(Answer),
    /// 没人会答了：对面的线程、窗口没了
    Lost,
    /// 发的人不等了（到时间了），答了也没人要
    GivenUp,
}

/// 等的人看到的
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Answered(Answer),
    Lost,
}

/// 不是发消息，是请窗口自己的线程动它的窗口。窗口只在自己的线程上动：两条线程一起摆一个窗口、摆到一半那边已经在画，都不会有；
/// 真 Windows 上动别的线程的窗口也要等那条线程（SetWindowPos 的消息要它答，文档「SetWindowPos」的 SWP_ASYNCWINDOWPOS）
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// 摆一批（SetWindowPos、EndDeferWindowPos）；false 的不激活（正在激活，只是提到最上面）
    Place(Vec<WindowPos>, bool),
    /// ShowWindow 的命令
    Show(u32),
    /// 改样式、扩展样式：（是不是扩展样式，新的）
    Style(bool, u32),
    /// 换父窗口（0 是桌面）
    Parent(u32),
    /// 父窗口已经从这个换好了（藏着的窗口），剩下的摆一下、发消息
    Parented(u32),
}

/// 一封信
#[derive(Debug)]
pub struct Letter {
    pub hwnd: u32,
    pub message: u32,
    pub wparam: u64,
    pub lparam: u64,
    /// 消息带的数据（WINDOWPOS 这些），窗口过程改了的跟着答案回来
    pub packed: Vec<u8>,
    /// 消息是 A 版的（SendMessageA 发的）
    pub ansi: bool,
    pub how: How,
    /// 发的那条线程
    pub from: u64,
    /// 请对面做的事；没有的是消息
    pub act: Option<Act>,
    /// 对面开始做过
    begun: AtomicBool,
    /// 对面不会再碰它了（[`Letter::is_over`]）
    over: AtomicBool,
    state: Mutex<State>,
}

impl PartialEq for Letter {
    fn eq(&self, other: &Letter) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for Letter {}

impl Letter {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        hwnd: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
        packed: &[u8],
        ansi: bool,
        how: How,
        from: u64,
    ) -> Letter {
        let state = Mutex::new(State::Waiting);
        Letter {
            hwnd,
            message,
            wparam,
            lparam,
            packed: packed.to_vec(),
            ansi,
            how,
            from,
            act: None,
            begun: AtomicBool::new(false),
            over: AtomicBool::new(false),
            state,
        }
    }

    /// 请 `hwnd` 的线程做 `act`，等它做完
    pub fn asking(hwnd: u32, act: Act, from: u64) -> Letter {
        Letter { act: Some(act), ..Letter::new(hwnd, 0, 0, 0, &[], false, How::Wait, from) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 对面开始做；发的人已经不等了的答 false，不做
    pub fn start(&self) -> bool {
        let mut state = self.state();
        let fresh = *state == State::Waiting;
        if fresh {
            *state = State::Handling;
            self.begun.store(true, Ordering::Relaxed);
        } else {
            self.over.store(true, Ordering::Relaxed);
        }
        fresh
    }

    /// 对面开始做过没有（没人答的时候，发的人看到的错误码跟着变，真 Windows 的 `Window/xowner_exit_in_proc`、`xsend_thread_gone`）
    pub fn begun(&self) -> bool {
        self.begun.load(Ordering::Relaxed)
    }

    /// 对面做完了，或者拿到手发现没人等、不做了，或者没了：发的人不等了以后，靠它知道对面几时忙完
    pub fn is_over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }

    /// 答了（窗口过程返回了，或者 ReplyMessage）。只有头一次算，答 true；已经答过、没人等的答 false
    pub fn answer(&self, answer: Answer) -> bool {
        self.finish(State::Answered(answer))
    }

    /// 没人会答了
    pub fn lose(&self) -> bool {
        self.finish(State::Lost)
    }

    fn finish(&self, end: State) -> bool {
        let mut state = self.state();
        if end != State::GivenUp {
            self.over.store(true, Ordering::Relaxed);
        }
        let open = matches!(*state, State::Waiting | State::Handling);
        if open {
            *state = end;
        }
        open
    }

    /// 发的人不等了
    pub fn give_up(&self) {
        self.finish(State::GivenUp);
    }

    /// 等的人来看：答了的把答案拿走
    pub fn outcome(&self) -> Outcome {
        let mut state = self.state();
        match &mut *state {
            State::Answered((result, back)) => Outcome::Answered((*result, std::mem::take(back))),
            State::Lost | State::GivenUp => Outcome::Lost,
            State::Waiting | State::Handling => Outcome::Pending,
        }
    }

    /// 正在做这封信的时候 InSendMessageEx 答什么
    pub fn flags(&self) -> u32 {
        let how = match self.how {
            How::Wait => ISMEX_SEND,
            How::Notify => ISMEX_NOTIFY,
            How::Callback { .. } => ISMEX_CALLBACK,
        };
        let replied = !matches!(*self.state(), State::Waiting | State::Handling);
        how | if replied { ISMEX_REPLIED } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letter(how: How) -> Letter {
        Letter::new(1, 2, 3, 4, &[], false, how, 7)
    }

    /// ReplyMessage 答过的，窗口过程后来返回的不算（真 Windows 的 `Window/xsend_reply`）
    #[test]
    fn first_answer_counts() {
        let l = letter(How::Wait);
        assert_eq!(l.outcome(), Outcome::Pending);
        assert!(l.start() && !l.start());
        assert_eq!(l.flags(), ISMEX_SEND);
        assert!(l.answer((77, vec![1])));
        assert_eq!(l.flags(), ISMEX_SEND | ISMEX_REPLIED);
        assert!(!l.answer((8, Vec::new())) && !l.lose());
        assert_eq!(l.outcome(), Outcome::Answered((77, vec![1])));
    }

    /// 到时间不等了的：还没开始做的不做了，正在做的做完没人要
    #[test]
    fn given_up_letters_are_not_handled() {
        let l = letter(How::Wait);
        l.give_up();
        assert!(!l.start());
        let l = letter(How::Wait);
        assert!(l.start());
        l.give_up();
        assert!(!l.answer((1, Vec::new())));
        let l = letter(How::Notify);
        assert!(l.lose() && !l.start());
        assert_eq!(l.outcome(), Outcome::Lost);
        assert!(!l.begun());
    }

    /// 不等了以后：对面做完、拿到手不做、没了，都算忙完
    #[test]
    fn a_given_up_letter_is_over_when_the_other_side_is_done_with_it() {
        let ends: [fn(&Letter) -> bool; 3] = [|l| l.answer((1, Vec::new())), |l| l.lose(), |l| l.start()];
        for end in ends {
            let l = letter(How::Wait);
            l.give_up();
            assert!(!l.is_over());
            assert!(!end(&l) && l.is_over());
        }
        let l = letter(How::Wait);
        assert!(l.start() && !l.is_over());
        l.give_up();
        assert!(!l.is_over(), "对面还在做");
        assert!(!l.answer((1, Vec::new())) && l.is_over());
    }
}
