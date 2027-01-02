// SPDX-License-Identifier: MIT
//! 发给别的线程的窗口的消息（文档「SendMessageW」「SendMessageTimeoutW」「SendNotifyMessageW」「SendMessageCallbackW」
//! 「ReplyMessage」「InSendMessageEx」「About Messages and Message Queues」里的 nonqueued messages）。
//!
//! 窗口过程只能在建窗口的那条线程上调，所以发的人把消息放进对面的队列（[`crate::queue::Event::Sent`]），对面取消息时先做它、
//! 答了发的人才接着走。这里是一封信自己的规矩：谁发的、怎么发的、到哪一步了；排队、等、叫醒在宿主。

use crate::window::WindowPos;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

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
pub const SMTO_ERRORONEXIT: u32 = 0x20;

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
    /// 真 Windows farchild 的 drop/main：孩子摘回桌面，父线程接回焦点。
    TakeFocus(u32),
    /// 里头那扇在别的进程、输入连着：它被点了、要焦点，先把外面这扇激活（WM_ACTIVATE 的 wParam、是不是 SetFocus 引起的）
    Front(u32, bool),
    /// 父窗口已经从这个换好了（藏着的窗口），剩下的摆一下、发消息
    Parented(u32),
    /// DestroyWindow：主人销毁时连带关弹窗，父窗口销毁时分两遍收孩子（ADR 0355）。
    DestroyOwned(u32),
    DestroyChild {
        parent: u32,
        non_client: bool,
    },
    /// 换形状（文档「SetWindowRgn」），None 是不要了；重不重画
    Shape(Option<Arc<crate::region::Region>>, bool),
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
    /// 文档「LowLevelKeyboardProc」：给安装线程的内部请求。处理前再核对句柄。
    pub keyboard_hook: Option<u64>,
    /// 做一件事时最后发的那条消息：它答了，整件事也就答了（[`Letter::step`]）
    pub last_of: Option<Arc<Letter>>,
    /// 对面开始做过
    begun: AtomicBool,
    /// 对面不会再碰它了（[`Letter::is_over`]）
    over: AtomicBool,
    inside: Mutex<Inside>,
}

/// 做的时候会变的，一把锁管着（一把 Mac 的锁头一回用要现开，几把的话动一次别的线程的窗口看得出慢）
#[derive(Debug)]
struct Inside {
    state: State,
    /// 整件事答什么已经定了的（[`Letter::promise`]）
    promised: Option<i64>,
    /// 做的时候露出来的，请的那条线程自己画（[`Letter::leave_bare`]）
    bare: Vec<Vec<u32>>,
    /// 请它摆的一批窗口里已经没了的（[`Letter::forget_window`]）
    gone: Vec<u32>,
    /// 参数指着的内容是替别的进程备的：开始做了的，窗口过程返回以前要留着，发的人先走了（ReplyMessage、等过了时间）也一样
    /// （xlate.c）。备的人看还有没有别人拿着它
    lent: Option<Arc<()>>,
}

impl Inside {
    fn promised(&self) -> Option<Answer> {
        self.promised.map(|answer| (answer, Vec::new()))
    }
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
        let inside = Inside { state: State::Waiting, promised: None, bare: Vec::new(), gone: Vec::new(), lent: None };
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
            keyboard_hook: None,
            last_of: None,
            begun: AtomicBool::new(false),
            over: AtomicBool::new(false),
            inside: Mutex::new(inside),
        }
    }

    /// 请 `hwnd` 的线程做 `act`，等它做完
    pub fn asking(hwnd: u32, act: Act, from: u64) -> Letter {
        Letter { act: Some(act), ..Letter::new(hwnd, 0, 0, 0, &[], false, How::Wait, from) }
    }

    /// 做 `whole` 请的事时发给窗口过程的一条消息。真 Windows 上做这件事的是请的那条线程，消息是它一条条发过来的，
    /// ReplyMessage 只答眼前这一条，后面的照样发、照样做完才答请的人（`Window/thr_reply_moving`、`thr_reply_show`）；
    /// 是最后一条（`last`）的，请的人这时就走，拿到的是说定了的（[`Letter::promise`]；`thr_reply_moved`、`thr_last_*`）
    pub fn step(whole: &Arc<Letter>, hwnd: u32, message: u32, wparam: u64, last: bool) -> Letter {
        let mut step = Letter::new(hwnd, message, wparam, 0, &[], false, How::Wait, whole.from);
        step.inside.get_mut().unwrap_or_else(PoisonError::into_inner).state = State::Handling;
        Letter { last_of: last.then(|| whole.clone()), begun: AtomicBool::new(true), ..step }
    }

    /// 参数指着的内容是替别的进程备的，记在 `lent` 上
    pub fn lend(&mut self, lent: Option<Arc<()>>) {
        self.inside.get_mut().unwrap_or_else(PoisonError::into_inner).lent = lent;
    }

    /// 窗口过程返回了：替别的进程备的内容不用再留。本来就没有的答 false
    pub fn give_back(&self) -> bool {
        self.inside().lent.take().is_some()
    }

    /// 从这里起，这件事不管后面怎么样都答 `answer`：最后一条消息先答了、线程没了，发的人拿到的都是它。真 Windows 上做这件事的
    /// 是请的那条线程，对面没了它照样有答案（`Window/thr_ends_*`）。None 是还没定
    pub fn promise(&self, answer: Option<i64>) {
        self.inside().promised = answer;
    }

    /// 替别的线程动了一个子窗口，父窗口、兄弟窗口露出来了（`list`）。真 Windows 上动手的是请的那条线程，当场画的是它自己的窗口
    /// （`Window/thr_uncover_far_hide`），留给它画
    pub fn leave_bare(&self, list: Vec<u32>) {
        self.inside().bare.push(list);
    }

    /// 留下来要请的那条线程自己画的（[`Letter::leave_bare`]）
    pub fn take_bare(&self) -> Vec<Vec<u32>> {
        std::mem::take(&mut self.inside().bare)
    }

    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 对面开始做；发的人已经不等了的答 false，不做
    pub fn start(&self) -> bool {
        let mut inside = self.inside();
        let fresh = inside.state == State::Waiting;
        if fresh {
            inside.state = State::Handling;
            self.begun.store(true, Ordering::Relaxed);
        } else {
            self.over.store(true, Ordering::Relaxed);
        }
        fresh
    }

    /// 对面开始做过没有
    pub fn begun(&self) -> bool {
        self.begun.load(Ordering::Relaxed)
    }

    /// 对面做完了，或者拿到手发现没人等、不做了，或者没了：发的人不等了以后，靠它知道对面几时忙完
    pub fn is_over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }

    /// 答了（窗口过程返回了，或者 ReplyMessage）。只有头一次算，答 true；已经答过、没人等的答 false
    pub fn answer(&self, answer: Answer) -> bool {
        let first = self.finish(|_| State::Answered(answer));
        if let (true, Some(whole)) = (first, &self.last_of) {
            whole.finish(|whole| State::Answered(whole.promised().unwrap_or_default()));
        }
        first
    }

    /// 没人会答了；答案已经说定的（[`Letter::promise`]）照它答
    pub fn lose(&self) -> bool {
        self.finish(|inside| inside.promised().map_or(State::Lost, State::Answered))
    }

    fn finish(&self, end: impl FnOnce(&Inside) -> State) -> bool {
        let mut inside = self.inside();
        let end = end(&inside);
        if end != State::GivenUp {
            self.over.store(true, Ordering::Relaxed);
        }
        // 还没开始做就完了的，对面不会再看内容：它忙着的时候，信可能在队列里堆很久（busyask.c）
        if inside.state == State::Waiting {
            inside.lent = None;
        }
        let open = matches!(inside.state, State::Waiting | State::Handling);
        if open {
            inside.state = end;
        }
        open
    }

    /// 窗口 `hwnd` 没了，这封信还没开始做：信是给它的就没人答了，答 true。请对面摆一批的，剩下的照样摆
    /// （真 Windows 的 `Window/thr_batch_first_gone`），都没了才算
    pub fn forget_window(&self, hwnd: u32) -> bool {
        let lost = match &self.act {
            Some(Act::Place(list, _)) => {
                let mut inside = self.inside();
                inside.gone.push(hwnd);
                list.iter().all(|p| inside.gone.contains(&(p.hwnd as u32)))
            }
            _ => self.hwnd == hwnd,
        };
        lost && self.lose()
    }

    /// 发的人不等了
    pub fn give_up(&self) {
        self.finish(|_| State::GivenUp);
    }

    /// 等的人来看：答了的把答案拿走
    pub fn outcome(&self) -> Outcome {
        match &mut self.inside().state {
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
        let replied = !matches!(self.inside().state, State::Waiting | State::Handling);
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

    /// 一批窗口（真 Windows 的 `Window/thr_batch_first_gone`、`thr_batch_all_gone`）：没了一个还得做，都没了才没人答
    #[test]
    fn a_batch_is_lost_with_its_last_window() {
        let at = |hwnd: u32| WindowPos { hwnd: hwnd.into(), after: 0, x: 0, y: 0, cx: 0, cy: 0, flags: 0 };
        let l = Letter::asking(1, Act::Place(vec![at(1), at(2)], true), 7);
        assert!(!l.forget_window(1) && !l.forget_window(9));
        assert_eq!(l.outcome(), Outcome::Pending);
        assert!(l.forget_window(2));
        assert_eq!(l.outcome(), Outcome::Lost);
        let l = letter(How::Wait);
        assert!(!l.forget_window(2) && l.forget_window(1));
    }

    /// 替别的进程备的内容（busyask.c、xlate.c）：没开始做就不等了的当场放掉；开始做了的，先答了、不等了都留着，窗口过程返回才放
    #[test]
    fn lent_content_is_kept_only_while_the_procedure_runs() {
        let lent = Arc::new(());
        let lending = || {
            let mut l = letter(How::Wait);
            l.lend(Some(lent.clone()));
            l
        };
        for end in [Letter::give_up, |l: &Letter| _ = l.lose()] {
            let l = lending();
            end(&l);
            assert_eq!(Arc::strong_count(&lent), 1);
            assert!(!l.start() && !l.give_back());
        }
        for end in [Letter::give_up, |l: &Letter| _ = l.answer((5, Vec::new()))] {
            let l = lending();
            assert!(l.start());
            end(&l);
            assert_eq!(Arc::strong_count(&lent), 2);
            assert!(l.give_back() && !l.give_back());
            assert_eq!(Arc::strong_count(&lent), 1);
        }
    }

    /// 做一件事发的几条消息各答各的（真 Windows 的 `Window/thr_reply_moving`、`thr_reply_moved`）：前面的答了整件事还没答，最后一条答了才答，
    /// 答的是整件事说定了的，不是 ReplyMessage 给的
    #[test]
    fn a_step_answers_the_whole_only_when_it_is_the_last() {
        let whole = Arc::new(Letter::asking(1, Act::Style(false, 5), 7));
        whole.start();
        whole.promise(Some(24));
        let step = Letter::step(&whole, 1, 0x7C, 5, false);
        assert_eq!((step.flags(), step.from, step.wparam), (ISMEX_SEND, 7, 5));
        assert!(step.answer((9, Vec::new())));
        assert_eq!(step.flags(), ISMEX_SEND | ISMEX_REPLIED);
        assert_eq!((whole.outcome(), whole.flags()), (Outcome::Pending, ISMEX_SEND));
        let step = Letter::step(&whole, 1, 0x7D, 5, true);
        assert_eq!(whole.outcome(), Outcome::Pending);
        assert!(step.answer((9, Vec::new())) && !step.answer((8, Vec::new())));
        assert_eq!(whole.outcome(), Outcome::Answered((24, Vec::new())));
    }

    /// 线程没了（真 Windows 的 `Window/thr_ends_hide`、`thr_ends_parent_hid`、`thr_ends_parent_put`）：答案说定了的照它答，
    /// 说定了又不算的（换父窗口，换以前就没了）没人答
    #[test]
    fn a_lost_act_answers_what_was_promised() {
        let act = Letter::asking(1, Act::Show(0), 7);
        act.promise(Some(24));
        assert!(act.lose() && !act.lose());
        assert_eq!(act.outcome(), Outcome::Answered((24, Vec::new())));
        let act = Letter::asking(1, Act::Parent(2), 7);
        act.start();
        act.promise(Some(24));
        act.promise(None);
        assert!(act.lose());
        assert_eq!(act.outcome(), Outcome::Lost);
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
