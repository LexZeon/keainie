// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给别的线程的窗口发消息（文档「SendMessageW」「SendMessageTimeoutW」「SendNotifyMessageW」「SendMessageCallbackW」「ReplyMessage」
//! 「InSendMessageEx」）。信放进对面的队列（[`base_nt::letter`]），对面取消息时先做它；发的人等答案的时候，别的线程发给它的照样做，
//! 不然两边互相问就都卡住。答案照真 Windows 2022、2025 的 `Window/xsend_*`。
//!
//! 等的和答的用同一把锁：信的样子只在拿着队列的锁时变，等的人看过没答、放锁去睡之间不会漏掉叫醒。

use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use base_nt::letter::{self, Act, Answer, How, Letter, Outcome};
use base_nt::queue::{Event, Queue};

use super::*;

pub(super) const HWND_BROADCAST: u64 = 0xFFFF;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
pub(super) const ERROR_TIMEOUT: u32 = 1460;

/// 等到什么时候
#[derive(Clone, Copy)]
struct Patience {
    /// SMTO_*
    flags: u32,
    /// 0 是一直等（真 Windows 的 `Window/thr_timeout_zero`）
    timeout: Duration,
}

/// 没等到答案
#[derive(PartialEq, Eq)]
enum Failure {
    /// 对面的线程、窗口没了
    Lost,
    TimedOut,
    /// 说了 SMTO_ABORTIFHUNG，对面没响应：没送过去
    Hung,
}

/// 正在替别的线程做的事（[`Calls::act`]）
struct Acting {
    whole: Arc<Letter>,
    /// 下一条发给窗口过程的消息是最后一条
    last: bool,
    /// 外面有几层说了「这一段做完还有要发的」（[`before_more`]）
    more: u32,
}

thread_local! {
    /// 做到窗口过程里面的时候是空的：窗口过程自己再发的消息不是这件事的一步
    static ACTING: std::cell::RefCell<Option<Acting>> = const { std::cell::RefCell::new(None) };
}

// 真 Windows 上做这件事的是请的那条线程，窗口过程用 ReplyMessage 答了最后一条，它就走了，不等窗口过程返回：窗口过程答完再等它，
// 我们不放它走就两边卡死（`Window/thr_last_*`）。哪条是最后一条由摆、显示、换父窗口的代码一段段说：
// 发一条以前说它在自己这一段里是不是最后（[`last_message`]），把一段套进一件更大的事里的说这一段后面还有没有（[`before_more`]）。

/// 接下来要发给窗口过程的那条在这一段里是不是最后一条，由 `last` 答；只在替别的线程做、外面又没有要接着发的时候才问它
pub(super) fn last_message(last: impl FnOnce() -> bool) {
    if ACTING.with_borrow(|acting| acting.as_ref().is_some_and(|acting| acting.more == 0)) {
        let last = last();
        ACTING.with_borrow_mut(|acting| acting.iter_mut().for_each(|acting| acting.last = last));
    }
}

/// 做 `part` 这一段；`more`：做完还有要发的，它里面的都不是最后一条
pub(super) fn before_more<T>(more: bool, part: impl FnOnce() -> T) -> T {
    if !more {
        return part();
    }
    ACTING.with_borrow_mut(|acting| acting.iter_mut().for_each(|acting| acting.more += 1));
    let done = part();
    ACTING.with_borrow_mut(|acting| acting.iter_mut().for_each(|acting| acting.more -= 1));
    done
}

/// 正替别的线程做的这件事已经答了：窗口过程在最后一条消息里先答的，请的那条线程早走了，剩下的那点那时就做好了
/// （[`Calls::reply_message`]），不能再做一遍——它可能已经又请这边做了别的
pub(super) fn answered() -> bool {
    ACTING.with_borrow(|acting| acting.as_ref().is_some_and(|acting| acting.whole.is_over()))
}

/// 正替别的线程做的这件事从这里起答什么（[`Letter::promise`]）。自己的事什么也不做
pub(super) fn promise(answer: Option<i64>) {
    ACTING.with_borrow(|acting| acting.iter().for_each(|acting| acting.whole.promise(answer)));
}

/// 动了一个子窗口，父窗口、兄弟露出来了（`list`）：正替别的线程动的留给它画（[`Letter::leave_bare`]），答 None；自己动的原样答回来，自己画
pub(super) fn leave_bare(list: Vec<u32>) -> Option<Vec<u32>> {
    ACTING.with_borrow(|acting| {
        let Some(acting) = acting else { return Some(list) };
        acting.whole.leave_bare(list);
        None
    })
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 文档「LowLevelKeyboardProc」：发给安装线程，等它处理。Windows 10 1709 起最多一秒，
    /// 超时悄悄撤掉。输入线程没有 Windows 消息要代办；钩子往下传时仍能接别的线程的请求。
    pub(super) fn ask_keyboard_hook(&self, owner: u64, handle: u64, message: u32, data: &[u8]) -> i64 {
        let mut letter = Letter::new(0, message, 0, 0, data, false, How::Wait, Self::thread_id());
        letter.keyboard_hook = Some(handle);
        let patience = Patience { flags: 0, timeout: Duration::from_secs(1) };
        match self.deliver(owner, letter, Some(patience)) {
            Ok((answer, _)) => answer,
            Err(_) => {
                self.remove_keyboard_hook(handle);
                0
            }
        }
    }

    /// 发一条消息给 `hwnd`，答窗口过程的返回值；窗口不在、没人答的答 None。`ansi`：消息是 A 版的
    pub(super) fn send_as(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64, ansi: bool) -> Option<i64> {
        let owner = self.windows.with(u64::from(hwnd), |w| w.thread)?;
        let me = Self::thread_id();
        if owner == me {
            return self.call_procedure(hwnd, message, wparam, lparam, &[], ansi).map(|(result, _)| result);
        }
        let letter = self.letter(hwnd, message, wparam, lparam, ansi, How::Wait, me);
        self.deliver(owner, Arc::new(letter), None)
            .ok()
            .map(|answer| self.written_back(message, wparam, lparam, answer))
    }

    /// 让 `owner` 那条线程调它的窗口 `hwnd` 的窗口过程，等它答
    pub(super) fn ask(
        &self,
        owner: u64,
        hwnd: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
        packed: &[u8],
    ) -> Option<Answer> {
        let letter = Letter::new(hwnd, message, wparam, lparam, packed, false, How::Wait, Self::thread_id());
        self.deliver(owner, Arc::new(letter), None).ok()
    }

    /// 窗口 `hwnd` 是别的线程的：请那条线程做 `act`（[`Act`]），答它答的；它没做完线程、窗口就没了的答 [`Calls::foretold`]，
    /// 没有的答 0。是自己线程的（自己做）、窗口不在的答 None。
    /// 前台从这条线程换过去了的（[`super::Asker::Front`]），回程序以前这边先失去激活（真 Windows 2025 的 `Window/out_front_places`、
    /// `seam_front_place`）
    pub(super) fn by_owner(&self, hwnd: u32, act: Act) -> Option<u32> {
        let owner = self.windows.with(u64::from(hwnd), |w| w.thread).filter(|&owner| owner != Self::thread_id())?;
        // 替别的进程跑着的，请它做的是那边的线程；前台换走了的，那边自己收尾（[`Calls::on_anothers_window`]）
        let abroad = abroad::asker();
        let me = abroad.unwrap_or_else(Self::thread_id);
        let front = self.in_front(me);
        let foretold = self.foretold(hwnd, &act);
        let letter = Arc::new(Letter::asking(hwnd, act, me));
        letter.promise(foretold);
        let answer = self.deliver(owner, letter.clone(), None).map_or(0, |(result, _)| result as u32);
        for list in letter.take_bare() {
            let _ = self.paint_bare(&list);
        }
        if front && abroad.is_none() && !self.in_front(me) {
            self.catch_up_activation(false);
        }
        Some(answer)
    }

    /// 还没做就知道 `act` 答什么（真 Windows 的 `Window/thr_ends_*`）：ShowWindow 答原来看不看得见，SetWindowLong 答旧的样式，
    /// SetParent 答旧的父窗口。看得见的换父窗口要先藏起来，换上以前都还说不准（没换成的答 0），答 None
    fn foretold(&self, hwnd: u32, act: &Act) -> Option<i64> {
        use base_nt::window::*;
        let (style, ex_style, parent) = self.windows.with(u64::from(hwnd), |w| (w.style, w.ex_style, w.parent))?;
        let seen = style & WS_VISIBLE != 0;
        let answer = match act {
            Act::Place(..) | Act::Parented(_) => 0,
            Act::Shape(..) => 1,
            Act::Show(_) if seen => WAS_VISIBLE,
            Act::Show(_) => 0,
            Act::Style(ex, _) => [style, ex_style][usize::from(*ex)],
            Act::Parent(_) if seen => return None,
            Act::Parent(_) if parent == 0 => DESKTOP,
            Act::Parent(_) => parent,
        };
        Some(answer.into())
    }

    /// 不等答的一条，排进窗口那条线程的队列，自己的窗口也排着（InSendMessageEx 是 ISMEX_NOTIFY）
    pub(super) fn notify_later(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64) {
        let Some(owner) = self.windows.with(hwnd.into(), |w| w.thread) else { return };
        let letter = self.letter(hwnd, message, wparam, lparam, false, How::Notify, Self::thread_id());
        self.drop_off(owner, &Arc::new(letter));
    }

    /// 替 `from` 那条线程动自己线程的窗口（[`Calls::by_owner`]），答要交回去的。`leaves` 见 [`Calls::handle`]
    fn act(&self, hwnd: u32, act: &Act, from: u64, leaves: bool) -> Option<Answer> {
        promise(self.foretold(hwnd, act));
        let asker = if self.input.linked(from, Self::thread_id()) {
            Asker::Joined
        } else if self.in_front(from) {
            Asker::Front { leaves }
        } else {
            Asker::Other(from)
        };
        let answer = match act {
            Act::Place(list, activate) => {
                let activation = if *activate { super::Activation::Usual } else { super::Activation::No };
                self.place_as(list, None, activation, asker);
                0
            }
            Act::Show(command) => {
                let style = self.windows.with(u64::from(hwnd), |w| w.style)?;
                self.show_here(hwnd, style, *command, asker)
            }
            Act::Style(ex, new) => self.change_style(hwnd, *ex, *new)?,
            Act::Parent(parent) => self.change_parent(hwnd, *parent, asker)?,
            Act::Shape(shape, redraw) => {
                self.reshape(hwnd, shape.clone(), *redraw, asker);
                1
            }
            Act::Parented(old) => {
                self.move_in(hwnd, *old, asker);
                0
            }
        };
        Some((answer.into(), Vec::new()))
    }

    /// 同 [`Calls::send_as`]，别的线程的最多等 `most`
    pub(super) fn send_within(&self, hwnd: u32, message: u32, wparam: u64, most: Duration) -> Option<i64> {
        let owner = self.windows.with(u64::from(hwnd), |w| w.thread)?;
        let me = Self::thread_id();
        if owner == me {
            return self.send(hwnd, message, wparam, 0);
        }
        let letter = Letter::new(hwnd, message, wparam, 0, &[], false, How::Wait, me);
        self.deliver(owner, letter, Some(Patience { flags: 0, timeout: most })).ok().map(|(result, _)| result)
    }

    /// 同 [`Calls::send_as`]，别的线程的放进它的队列就走（文档「SendNotifyMessageW」）
    pub(super) fn notify(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64) {
        let Some(owner) = self.windows.with(u64::from(hwnd), |w| w.thread) else { return };
        let me = Self::thread_id();
        if owner == me {
            self.send(hwnd, message, wparam, lparam);
        } else {
            let letter = self.letter(hwnd, message, wparam, lparam, false, How::Notify, me);
            self.drop_off(owner, &Arc::new(letter));
        }
    }

    /// 同 [`Calls::send_within`]，不管答的是什么；等过头了答那封信，看得出对面几时忙完（[`Letter::is_over`]）
    pub(super) fn ask_within(&self, hwnd: u32, message: u32, wparam: u64, most: Duration) -> Option<Arc<Letter>> {
        let owner = self.windows.with(u64::from(hwnd), |w| w.thread)?;
        let me = Self::thread_id();
        if owner == me {
            let _ = self.send(hwnd, message, wparam, 0);
            return None;
        }
        let letter = Arc::new(Letter::new(hwnd, message, wparam, 0, &[], false, How::Wait, me));
        let answer = self.deliver(owner, letter.clone(), Some(Patience { flags: 0, timeout: most }));
        matches!(answer, Err(Failure::TimedOut)).then_some(letter)
    }

    /// 在 Mac 的主线程上发一条、等窗口过程做完：对面 `most` 里还没开始做就不等了，开始做了的最多等 `begun`。
    /// 等的时候照样做交给主线程的事（窗口过程可能正要主线程做点什么，[`crate::main_thread::serve_while`]）。等过头了答那封信
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(super) fn send_from_main(
        &self,
        hwnd: u32,
        message: u32,
        wparam: u64,
        most: Duration,
        begun: Duration,
    ) -> Option<Arc<Letter>> {
        let owner = self.windows.with(u64::from(hwnd), |w| w.thread)?;
        let letter = Arc::new(Letter::new(hwnd, message, wparam, 0, &[], false, How::Wait, Self::thread_id()));
        if !self.drop_off(owner, &letter) {
            return None;
        }
        let done = || {
            let _queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            !matches!(letter.outcome(), Outcome::Pending)
        };
        let wait = crate::main_thread::serve_while;
        if wait(most, done) || letter.begun() && wait(begun.saturating_sub(most), done) {
            return None;
        }
        let _queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        let late = letter.outcome() == Outcome::Pending;
        letter.give_up();
        late.then_some(letter)
    }

    /// 把消息交给窗口过程（[`Calls::run_procedure`]）；正替别的线程做一件事的走 [`Calls::one_step`]
    #[inline(always)]
    pub(super) fn call_procedure(
        &self,
        hwnd: u32,
        message: u32,
        wparam: u64,
        lparam: u64,
        packed: &[u8],
        ansi: bool,
    ) -> Option<Answer> {
        if ACTING.with_borrow(Option::is_none) {
            return self.run_procedure(hwnd, message, wparam, lparam, packed, ansi);
        }
        self.one_step(hwnd, message, wparam, lparam, packed, ansi)
    }

    /// 正替别的线程做一件事，发给窗口过程的这一条单算一封信（[`Letter::step`]）：ReplyMessage 答的是它，答过的照答的算，
    /// 窗口过程后来返回的、带回来的（WINDOWPOS 这些）都不算，答以前改的也不算（`Window/thr_reply_move_edited`、`seam_reply_change`、
    /// `seam_reply_client`）
    #[cold]
    #[inline(never)]
    fn one_step(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64, packed: &[u8], ansi: bool) -> Option<Answer> {
        let Acting { whole, last, more } = ACTING.take()?;
        let step = Arc::new(Letter::step(&whole, hwnd, message, wparam, last));
        // TEB 里的标志这时是整件事的，和刚开始的这一步一样；答过了才要写回去
        self.with_queue_left(|queue| queue.begin(step.clone()));
        let answer = self.run_procedure(hwnd, message, wparam, lparam, packed, ansi);
        self.with_queue_left(|queue| queue.end());
        ACTING.set(Some(Acting { whole, last: false, more }));
        if !step.is_over() {
            return answer;
        }
        let Outcome::Answered((replied, _)) = step.outcome() else { return answer };
        self.show_receive_flags();
        answer.map(|_| (replied, packed.to_vec()))
    }

    /// 放进 `owner` 的队列；它没有队列（线程没了）答 false
    fn drop_off(&self, owner: u64, letter: &Arc<Letter>) -> bool {
        self.drop_off_unless(owner, letter, |_| false) == Ok(())
    }

    /// 同 [`Calls::drop_off`]，它的队列 `refused` 的不放
    fn drop_off_unless(
        &self,
        owner: u64,
        letter: &Arc<Letter>,
        refused: impl FnOnce(&Queue) -> bool,
    ) -> Result<(), Failure> {
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        let queue = queues.get_mut(&owner).ok_or(Failure::Lost)?;
        if refused(queue) {
            return Err(Failure::Hung);
        }
        queue.push_event(Event::Sent(letter.clone()));
        drop(queues);
        self.notify_queues();
        Ok(())
    }

    /// 没响应：5 秒没取消息（文档「SendMessageTimeoutW」「IsHungAppWindow」，[`Queue::quiet`]）。还在启动的程序不算：
    /// 真 Windows 2025 上开始不到 30 秒、还没有哪个顶层窗口露过面的，IsHungAppWindow 说没响应，SendMessageTimeout 照样当它有响应
    /// （tools/ask-windows 问的）
    fn hung(&self, queue: &Queue) -> bool {
        const STARTING: Duration = Duration::from_secs(30);
        let starting = !self.shown.load(Ordering::Relaxed) && self.started.elapsed() < STARTING;
        !starting && queue.quiet(counter()) >= base_nt::session::HUNG_AFTER
    }

    /// 送过去、等答案。`patience` 是 None 的一直等
    fn deliver(
        &self,
        owner: u64,
        letter: impl Into<Arc<Letter>>,
        patience: Option<Patience>,
    ) -> Result<Answer, Failure> {
        let letter = letter.into();
        let me = Self::thread_id();
        let flags = patience.map_or(0, |p| p.flags);
        // SMTO_ABORTIFHUNG 只看送的这一刻：等的时候对面才没响应的，照样等到时间（`Window/thr_hung_soon_abort`）
        self.drop_off_unless(owner, &letter, |queue| flags & letter::SMTO_ABORTIFHUNG != 0 && self.hung(queue))?;
        let timeout = patience.map(|p| p.timeout).filter(|timeout| !timeout.is_zero());
        let mut started = Instant::now();
        loop {
            // 等的时候做别的线程发来的，窗口过程把自己这条线程结束了
            if crate::callback::ending() {
                letter.give_up();
                return Err(Failure::Lost);
            }
            let queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            match letter.outcome() {
                Outcome::Answered(answer) => return Ok(answer),
                // 错误码不动（`Window/thr_exit_sent`、整份跑的 `xowner_exit_in_proc`）。真 Windows 上刚收光窗口、没取过消息的主线程
                // 头一次等的时候会变成 0，和答没答无关，不学
                Outcome::Lost => return Err(Failure::Lost),
                Outcome::Pending => {}
            }
            // 等的时候别的线程发来的照样做；SMTO_BLOCK 说好了不做。做过了时间从头算（`Window/thr_timeout_while_busy`）
            if flags & letter::SMTO_BLOCK == 0 && queues.get(&me).is_some_and(|queue| queue.has_due(None)) {
                drop(queues);
                self.serve_others();
                started = Instant::now();
                continue;
            }
            let Some(timeout) = timeout else {
                drop(self.queue_changed.wait(queues).unwrap_or_else(PoisonError::into_inner));
                continue;
            };
            let mut left = timeout.saturating_sub(started.elapsed());
            if left.is_zero() {
                // 到时间了对面还有响应的，SMTO_NOTIMEOUTIFNOTHUNG 再等这么久。真 Windows 这时已经记下超时，后来答了也留着
                // （`Window/xowner_idle_is_not_hung`）
                if flags & letter::SMTO_NOTIMEOUTIFNOTHUNG == 0 || queues.get(&owner).is_none_or(|q| self.hung(q)) {
                    letter.give_up();
                    return Err(Failure::TimedOut);
                }
                self.set_last_error(ERROR_TIMEOUT);
                started = Instant::now();
                left = timeout;
            }
            drop(self.queue_changed.wait_timeout(queues, left).unwrap_or_else(PoisonError::into_inner));
        }
    }

    /// 文档「IsHungAppWindow」：`thread` 是不是 5 秒没把输入都看一遍了（[`Queue::quiet_all`]，`Window/thr_hung_*`）
    pub(super) fn looks_hung(&self, thread: u64) -> bool {
        let queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        queues.get(&thread).is_some_and(|queue| queue.quiet_all(counter()) >= base_nt::session::HUNG_AFTER)
    }

    /// 别的线程摆了、显示了自己的窗口：发一条不等答的 WM_SYNCPAINT（真 Windows 的 `Window/xact_show_active`，InSendMessageEx 是
    /// ISMEX_NOTIFY；wParam 是 4、lParam 是 0，`Window/out_far_size`），DefWindowProc 收到了画欠着的边框、背景。跟着动的弹窗可能在
    /// 第三条线程上，它的留给它那条线程做、不等（`Window/seam_popup_frame`）。窗口没了答 None
    pub(super) fn sync_paint_message(&self, hwnd: u32) -> Option<()> {
        const FROM_WINDOWS: u64 = 4;
        let from = Self::thread_id();
        let owner = self.windows.with(u64::from(hwnd), |w| w.thread)?;
        let letter = Letter::new(hwnd, base_nt::window::WM_SYNCPAINT, FROM_WINDOWS, 0, &[], false, How::Notify, from);
        let letter = Arc::new(letter);
        if owner == from {
            self.handle(letter, false);
        } else {
            self.drop_off(owner, &letter);
        }
        self.windows.with(u64::from(hwnd), |_| ())
    }

    /// 等的时候做别的线程发来的。自己正替别人做到一半的话，这些不是那件事的一步
    fn serve_others(&self) {
        let outer = ACTING.take();
        self.run_events(None);
        ACTING.set(outer);
    }

    /// 等 `letter` 有人答，或者到 `until`。`serve`：别的线程发来的照样做
    pub(super) fn hold_on(&self, letter: &Letter, serve: bool, until: Option<Instant>) {
        let me = Self::thread_id();
        loop {
            // 同 [`Calls::deliver`]：等的时候做的那一件把自己这条线程结束了，马上走（真 Windows 的 `Window/seam_exit_while_far`）
            if crate::callback::ending() {
                return letter.give_up();
            }
            let queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            if letter.outcome() != Outcome::Pending {
                return;
            }
            if serve && queues.get(&me).is_some_and(|queue| queue.has_due(None)) {
                drop(queues);
                self.serve_others();
                continue;
            }
            let Some(until) = until else {
                drop(self.queue_changed.wait(queues).unwrap_or_else(PoisonError::into_inner));
                continue;
            };
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return letter.give_up();
            }
            drop(self.queue_changed.wait_timeout(queues, left).unwrap_or_else(PoisonError::into_inner));
        }
    }

    /// 答一封没有内容的信（替人跑一趟的回来了，[`abroad`]）
    pub(super) fn back_from_abroad(&self, letter: &Letter) {
        let _ = self.reply(letter, Some((0, Vec::new())));
    }

    /// 在自己的线程上做一封别的线程发来的（取消息时，[`Calls::run_events`]）。`leaves`：这回取消息，换前台的事留着不做。
    /// 开头、收尾各只拿一次队列的锁：发的那条线程这时也在拿它，多拿几次就常常撞上、一撞就要睡一觉
    pub(super) fn handle(&self, letter: Arc<Letter>, leaves: bool) {
        // 文档「LowLevelKeyboardProc」：这封信没有窗口，也不让窗口过程用 ReplyMessage 代答。
        if let Some(handle) = letter.keyboard_hook {
            if letter.start() {
                let result = self.keyboard_hook_here(handle, letter.message, &letter.packed);
                self.reply(&letter, Some((result, Vec::new())));
            }
            return;
        }
        let flags = {
            let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            // 发的人已经不等了的不做
            if !letter.start() {
                return;
            }
            self.own_queue(&mut queues).begin(letter.clone());
            letter.flags()
        };
        self.write_receive_flags(flags);
        // 自己正替别人做到一半（等别的线程答），又来了一封：里面的不算那件事的
        let acting = letter.act.is_some().then(|| Acting { whole: letter.clone(), last: false, more: 0 });
        let outer = ACTING.replace(acting);
        let answer = match &letter.act {
            Some(act) => self.act(letter.hwnd, act, letter.from, leaves),
            None => {
                let (message, wparam, lparam) = (letter.message, letter.wparam, letter.lparam);
                self.call_procedure(letter.hwnd, message, wparam, lparam, &letter.packed, letter.ansi)
            }
        };
        ACTING.set(outer);
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        // 窗口过程把自己这条线程结束了的，队列已经收了（[`Calls::with_queue_left`]）
        let flags = queues.get_mut(&Self::thread_id()).map_or(letter::ISMEX_NOSEND, |queue| {
            queue.end();
            Self::receive_flags(queue)
        });
        let first = Self::settle_letter(&mut queues, &letter, answer);
        drop(queues);
        self.write_receive_flags(flags);
        if first {
            self.notify_queues();
        }
    }

    /// 答一封信：叫醒等着的，或者让发的那条线程去调它的回调。已经答过的答 false
    fn reply(&self, letter: &Letter, answer: Option<Answer>) -> bool {
        let first =
            Self::settle_letter(&mut self.queues.lock().unwrap_or_else(PoisonError::into_inner), letter, answer);
        if first {
            self.notify_queues();
        }
        first
    }

    /// [`Calls::reply`] 拿着队列的锁做的那一半；答 true 的，放了锁要叫醒等着的
    fn settle_letter(
        queues: &mut std::collections::HashMap<u64, Queue>,
        letter: &Letter,
        answer: Option<Answer>,
    ) -> bool {
        let result = answer.as_ref().map(|(result, _)| *result);
        let first = match answer {
            Some(answer) => letter.answer(answer),
            None => letter.lose(),
        };
        if let (true, How::Callback { callback, data }, Some(result)) = (first, letter.how, result) {
            if let Some(queue) = queues.get_mut(&letter.from) {
                let (hwnd, message) = (letter.hwnd, letter.message);
                queue.push_event(Event::Replied { callback, hwnd, message, data, result });
            }
        }
        first
    }

    /// 正在做的那封信写进 TEB，user32 的 InSendMessageEx 直接读
    fn show_receive_flags(&self) {
        let flags = {
            let queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            queues.get(&Self::thread_id()).map_or(letter::ISMEX_NOSEND, Self::receive_flags)
        };
        self.write_receive_flags(flags);
    }

    fn receive_flags(queue: &Queue) -> u32 {
        queue.current().map_or(letter::ISMEX_NOSEND, |letter| letter.flags())
    }

    fn write_receive_flags(&self, flags: u32) {
        use crate::wine::{CLIENT_INFO_RECEIVE_FLAGS, TEB_WIN32_CLIENT_INFO};
        if let Some(teb) = base_nt::thread::Thread::current().map(|t| t.teb()).filter(|&teb| teb != 0) {
            self.memory.write(teb + TEB_WIN32_CLIENT_INFO + CLIENT_INFO_RECEIVE_FLAGS, &flags.to_le_bytes());
        }
    }

    /// `NtUserReplyMessage(结果)`（文档「ReplyMessage」）：窗口过程还没返回就先答，发的人接着走；窗口过程返回的就不算了。
    /// 不是在做别的线程发来的、已经答过的答 FALSE。替别的线程动窗口时答的是正在做的那一条消息，不是整件事：请的那条线程照样等到做完
    /// （`Window/seam_reply_show`、`seam_reply_style`，每条消息单算一封信：[`Calls::call_procedure`]）
    ///
    /// 答的是最后一条 WM_SHOWWINDOW（只有父窗口看不见的子窗口是这样，[`last_message`]），请的那条线程马上就走，真 Windows 上它走的时候
    /// WS_VISIBLE 已经改好了：先改再答（`Window/thr_last_dark_show_back`、`thr_last_dark_hide_back`、`thr_last_parent_dark_back`）
    pub(super) fn reply_message(&self, a: &Arguments) -> Status {
        let current = {
            let queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            queues.get(&Self::thread_id()).and_then(|queue| queue.current().cloned())
        };
        let Some(letter) = current else { return Status(0) };
        if letter.last_of.is_some() && letter.message == base_nt::window::WM_SHOWWINDOW && !letter.is_over() {
            self.show_in_the_dark(letter.hwnd, letter.wparam != 0);
        }
        let first = self.reply(&letter, Some((a.get(0) as i64, Vec::new())));
        self.show_receive_flags();
        Status(first.into())
    }

    /// SendMessageCallback 的回调（用户态回调，user32 替程序调）
    pub(super) fn send_answered(callback: u64, hwnd: u32, message: u32, data: u64, result: i64) {
        let block = crate::wine::send_async_params(callback, hwnd, message, data, result);
        let _ = crate::callback::user_callback(crate::wine::CALL_SEND_ASYNC, &block);
    }

    /// 发给所有顶层窗口（HWND_BROADCAST）的是哪些：这个进程里的顶层窗口，只收消息的不算（文档「SendMessageW」）
    pub(super) fn to_everyone(&self) -> Vec<u32> {
        self.windows.on_desktop(self.desktop_id())
    }

    /// 文档「SendMessageTimeoutW」：第 5 个参数指着 `{ UINT 标志; UINT 等多久; DWORD_PTR 成没成 }`，答窗口过程答的。
    /// 这条线程的窗口照 SendMessage 直接调窗口过程，等不等都一样（ADR 0286）。没答的：到时间的答 0、错误码 1460；
    /// 对面没响应、说了 SMTO_ABORTIFHUNG 的答 0、错误码不动（`Window/thr_hung_abort`）；对面的线程、窗口没了的答 1、结果 0、错误码不动，
    /// 说了 SMTO_ERRORONEXIT 的才答 0、错误码 1400（`Window/thr_timeout_exit`、`thr_timeout_gone`）
    pub(super) fn send_message_timeout(&self, a: &Arguments) -> Status {
        let (hwnd, params, ansi) = (a.get(0), a.get(4), a.get(6) as u32 != 0);
        let (message, lparam) = (a.get(1) as u32, a.get(3));
        // 自己线程的窗口也这样收到（wparams.c 的 `own_*`）
        let wparam = super::abroad::sent(message, a.get(2));
        let asked = self.memory.read_i64(params).unwrap_or(0) as u64;
        let patience = Patience { flags: asked as u32, timeout: Duration::from_millis(asked >> 32) };
        let me = Self::thread_id();
        let one = |full: u32, owner: u64| -> Result<i64, Failure> {
            if owner == me {
                let answer = self.call_procedure(full, message, wparam, lparam, &[], ansi);
                return answer.map(|(result, _)| result).ok_or(Failure::Lost);
            }
            let letter = self.letter(full, message, wparam, lparam, ansi, How::Wait, me);
            let answer = self.deliver(owner, Arc::new(letter), Some(patience))?;
            Ok(self.written_back(message, wparam, lparam, answer))
        };
        let owner_of = |hwnd: u64| self.windows.full(hwnd).zip(self.windows.with(hwnd, |w| w.thread));
        let answer = if hwnd == HWND_BROADCAST {
            for (full, owner) in self.to_everyone().into_iter().filter_map(|w| owner_of(u64::from(w))) {
                let _ = one(full, owner);
            }
            Ok(1)
        } else {
            if self.is_shell(hwnd) {
                self.memory.write(params + 8, &1u64.to_le_bytes());
                return self.sent_to_shell(a);
            }
            let Some((full, owner)) = owner_of(hwnd) else {
                self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                self.memory.write(params + 8, &0u64.to_le_bytes());
                return Status(0);
            };
            one(full, owner)
        };
        let (done, result) = match answer {
            Ok(result) => (1u64, result as u64),
            Err(Failure::Lost) if patience.flags & letter::SMTO_ERRORONEXIT == 0 => (1, 0),
            Err(Failure::Lost) => {
                self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
                (0, 0)
            }
            Err(Failure::TimedOut) => {
                self.set_last_error(ERROR_TIMEOUT);
                (0, 0)
            }
            Err(Failure::Hung) => (0, 0),
        };
        self.memory.write(params + 8, &done.to_le_bytes());
        wide(result)
    }

    /// 文档「SendNotifyMessageW」：这条线程的窗口和 SendMessage 一样当场做，别的线程的放进它的队列就走。答 TRUE。
    /// 带着指针的不收（[`base_nt::remote::notify_error`]）
    pub(super) fn send_notify(&self, a: &Arguments) -> Status {
        self.send_without_waiting(a, How::Notify)
    }

    /// 文档「SendMessageCallbackW」：同 [`Calls::send_notify`]，窗口过程答了以后调回调：这条线程的窗口当场就调，
    /// 别的线程的等这条线程取消息时调
    pub(super) fn send_callback(&self, a: &Arguments) -> Status {
        let read = |at| self.memory.read_i64(at).map(|v| v as u64);
        let (Some(callback), Some(data)) = (read(a.get(4)), read(a.get(4) + 8)) else { return Status(0) };
        self.send_without_waiting(a, How::Callback { callback, data })
    }

    fn send_without_waiting(&self, a: &Arguments, how: How) -> Status {
        let (hwnd, message, lparam) = (a.get(0), a.get(1) as u32, a.get(3));
        let wparam = super::abroad::sent(message, a.get(2));
        let ansi = a.get(6) as u32 != 0;
        let me = Self::thread_id();
        // 答案回来放进自己的队列（[`Calls::reply`]）：没有就建好
        self.with_own_queue(|_| ());
        // 没发出去的错误码；0 是照真 Windows 不动它
        let error = std::cell::Cell::new(ERROR_INVALID_WINDOW_HANDLE);
        let everyone = hwnd == HWND_BROADCAST;
        let one = |full: u32| -> bool {
            let Some(owner) = self.windows.with(u64::from(full), |w| w.thread) else { return false };
            // 发的人不等，指着的内容留不住
            if let Some(code) = base_nt::remote::notify_error(message, lparam).filter(|_| !everyone) {
                error.set(code);
                return false;
            }
            // 群发的自己的窗口也排着，这条线程取消息时才做（`broadcast_notify_*` 的 then）
            if owner != me || everyone {
                return self.drop_off(owner, &Arc::new(self.letter(full, message, wparam, lparam, ansi, how, me)));
            }
            let result = self.call_procedure(full, message, wparam, lparam, &[], ansi).map_or(0, |(result, _)| result);
            if let How::Callback { callback, data } = how {
                Self::send_answered(callback, full, message, data, result);
            }
            true
        };
        // 发给所有顶层窗口的，SendNotifyMessage 带着指针也发（文档「WM_SETTINGCHANGE」），SendMessageCallback 不收
        // （wparams.c 的 `broadcast_*`）
        let done = if everyone && how != How::Notify && base_nt::remote::refuses_notify(message, lparam) {
            error.set(super::abroad::ERROR_MESSAGE_SYNC_ONLY);
            false
        } else if everyone {
            self.to_everyone().into_iter().for_each(|window| {
                one(window);
            });
            true
        } else {
            self.windows.full(hwnd).is_some_and(one)
        };
        if !done && error.get() != 0 {
            self.set_last_error(error.get());
        }
        Status(done.into())
    }

    /// 文档「ShowWindowAsync」：交给窗口自己的线程去显示、隐藏，不等；答 TRUE。自己线程的窗口和 ShowWindow 一样当场做
    pub(super) fn show_window_async(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let (hwnd, command) = (a.get(0), a.get(1) as u32);
        let Some((full, owner)) = self.windows.full(hwnd).zip(self.windows.with(hwnd, |w| w.thread)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        if owner == Self::thread_id() {
            return self.show_window(a);
        }
        self.push_event(owner, Event::Show { hwnd: full, command });
        Status(1)
    }
}
