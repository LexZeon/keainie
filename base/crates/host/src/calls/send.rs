// SPDX-License-Identifier: LGPL-2.1-or-later
//! 给别的线程的窗口发消息（文档「SendMessageW」「SendMessageTimeoutW」「SendNotifyMessageW」「SendMessageCallbackW」「ReplyMessage」
//! 「InSendMessageEx」）。信放进对面的队列（[`base_nt::letter`]），对面取消息时先做它；发的人等答案的时候，别的线程发给它的照样做，
//! 不然两边互相问就都卡住。答案照真 Windows 2022、2025 的 `Window/xsend_*`。
//!
//! 等的和答的用同一把锁：信的样子只在拿着队列的锁时变，等的人看过没答、放锁去睡之间不会漏掉叫醒。

use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use base_nt::letter::{self, Act, Answer, How, Letter, Outcome};
use base_nt::queue::Event;

use super::*;

pub(super) const HWND_BROADCAST: u64 = 0xFFFF;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
pub(super) const ERROR_TIMEOUT: u32 = 1460;

/// 替别的线程动窗口（[`Act`]）时系统发的消息，一条条各答各的：正在做的这一条，窗口过程用 ReplyMessage 先答了没有
/// （真 Windows 2025 的 `Window/seam_reply_*`）
#[derive(Clone, Copy, PartialEq, Eq)]
enum Said {
    /// 不在替别的线程动窗口
    Idle,
    /// 在替，两条消息中间
    Between,
    /// 窗口过程正在做一条，还没答
    Asked,
    /// 先答了这个
    Replied(i64),
}

thread_local! {
    static SAID: std::cell::Cell<Said> = const { std::cell::Cell::new(Said::Idle) };
}

/// 等到什么时候
#[derive(Clone, Copy)]
struct Patience {
    /// SMTO_*
    flags: u32,
    timeout: Duration,
}

/// 没等到答案
enum Failure {
    /// 对面的线程、窗口没了
    Lost,
    TimedOut,
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 发一条消息给 `hwnd`，答窗口过程的返回值；窗口不在、没人答的答 None。`ansi`：消息是 A 版的
    pub(super) fn send_as(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64, ansi: bool) -> Option<i64> {
        let owner = self.windows.with(u64::from(hwnd), |w| w.thread)?;
        let me = Self::thread_id();
        if owner == me {
            return self.call_procedure(hwnd, message, wparam, lparam, &[], ansi).map(|(result, _)| result);
        }
        let letter = Letter::new(hwnd, message, wparam, lparam, &[], ansi, How::Wait, me);
        self.deliver(owner, letter, None).ok().map(|(result, _)| result)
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
        self.deliver(owner, letter, None).ok()
    }

    /// 窗口 `hwnd` 是别的线程的：请那条线程做 `act`（[`Act`]），答它答的（窗口没了答 0）。是自己线程的（自己做）、窗口不在的答 None。
    /// 前台从这条线程换过去了的（[`super::Asker::Front`]），回程序以前这边先失去激活（真 Windows 2025 的 `Window/out_front_places`、
    /// `seam_front_place`）
    pub(super) fn by_owner(&self, hwnd: u32, act: Act) -> Option<u32> {
        let owner = self.windows.with(u64::from(hwnd), |w| w.thread).filter(|&owner| owner != Self::thread_id())?;
        let me = Self::thread_id();
        let front = self.in_front(me);
        let letter = Letter::asking(hwnd, act, me);
        let done = self.deliver(owner, letter, None).map_or(0, |(result, _)| result as u32);
        if front && !self.in_front(me) {
            self.catch_up_activation(false);
        }
        Some(done)
    }

    /// 不等答的一条，排进窗口那条线程的队列，自己的窗口也排着（InSendMessageEx 是 ISMEX_NOTIFY）
    pub(super) fn notify_later(&self, hwnd: u32, message: u32, wparam: u64, lparam: u64) {
        let Some(owner) = self.window_thread()(hwnd) else { return };
        let letter = Letter::new(hwnd, message, wparam, lparam, &[], false, How::Notify, Self::thread_id());
        self.drop_off(owner, &Arc::new(letter));
    }

    /// 替 `from` 那条线程动自己线程的窗口（[`Calls::by_owner`]），答要交回去的。`leaves` 见 [`Calls::handle`]
    fn act(&self, hwnd: u32, act: &Act, from: u64, leaves: bool) -> Option<Answer> {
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
            Act::Parented(old) => {
                self.move_in(hwnd, *old, asker);
                1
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
            let letter = Letter::new(hwnd, message, wparam, lparam, &[], false, How::Notify, me);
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

    /// 放进 `owner` 的队列；它没有队列（线程没了）答 false
    fn drop_off(&self, owner: u64, letter: &Arc<Letter>) -> bool {
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(queue) = queues.get_mut(&owner) else { return false };
        queue.push_event(Event::Sent(letter.clone()));
        drop(queues);
        self.notify_queues();
        true
    }

    /// 送过去、等答案。`patience` 是 None 的一直等
    fn deliver(
        &self,
        owner: u64,
        letter: impl Into<Arc<Letter>>,
        patience: Option<Patience>,
    ) -> Result<Answer, Failure> {
        let letter = letter.into();
        if !self.drop_off(owner, &letter) {
            return Err(Failure::Lost);
        }
        let me = Self::thread_id();
        let flags = patience.map_or(0, |p| p.flags);
        let (started, sent_at) = (Instant::now(), counter());
        loop {
            // 等的时候做别的线程发来的，窗口过程把自己这条线程结束了
            if crate::callback::ending() {
                letter.give_up();
                return Err(Failure::Lost);
            }
            let queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            match letter.outcome() {
                Outcome::Answered(answer) => return Ok(answer),
                Outcome::Lost => {
                    // 对面做到一半线程没了：错误码清成 0；还没做就没了的不动
                    if letter.begun() {
                        self.set_last_error(0);
                    }
                    return Err(Failure::Lost);
                }
                Outcome::Pending => {}
            }
            // 等的时候别的线程发来的照样做；SMTO_BLOCK 说好了不做
            if flags & letter::SMTO_BLOCK == 0 && queues.get(&me).is_some_and(|queue| queue.has_due(None)) {
                drop(queues);
                self.run_events(None);
                continue;
            }
            let Some(patience) = patience else {
                drop(self.queue_changed.wait(queues).unwrap_or_else(PoisonError::into_inner));
                continue;
            };
            // 对面多久没取消息了：SMTO_ABORTIFHUNG 等到它算没响应为止，SMTO_NOTIMEOUTIFNOTHUNG 只要它还有响应就一直等。
            // 最早从放进去那一刻算起：在这以前它可能一直闲着睡在 GetMessage 里（文档「IsHungAppWindow」：在等输入的不算）
            let quiet = queues.get(&owner).map_or(0, |queue| counter().saturating_sub(queue.seen().max(sent_at)));
            let hung_in = Duration::from_nanos(base_nt::session::HUNG_AFTER.saturating_sub(quiet) * 100);
            let mut left = patience.timeout.saturating_sub(started.elapsed());
            if flags & letter::SMTO_NOTIMEOUTIFNOTHUNG != 0 && left.is_zero() {
                // 到时间了、对面还有响应，接着等：真 Windows 这时已经记下超时，后来答了也留着（`Window/xowner_idle_is_not_hung`）
                self.set_last_error(ERROR_TIMEOUT);
                left = hung_in;
            }
            if flags & letter::SMTO_ABORTIFHUNG != 0 {
                left = left.min(hung_in);
            }
            if left.is_zero() {
                letter.give_up();
                return Err(Failure::TimedOut);
            }
            drop(self.queue_changed.wait_timeout(queues, left).unwrap_or_else(PoisonError::into_inner));
        }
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
                self.run_events(None);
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

    /// 在自己的线程上做一封别的线程发来的（取消息时，[`Calls::run_events`]）。`leaves`：这回取消息，换前台的事留着不做
    pub(super) fn handle(&self, letter: Arc<Letter>, leaves: bool) {
        let me = Self::thread_id();
        {
            let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            // 发的人已经不等了的不做
            if !letter.start() {
                return;
            }
            queues.entry(me).or_default().begin(letter.clone());
        }
        // 先换再写标志：外面那条答过的不算这条的（`Window/seam_reply_nested`）
        let outer = SAID.replace(if letter.act.is_some() { Said::Between } else { Said::Idle });
        self.show_receive_flags();
        let answer = match &letter.act {
            Some(act) => self.act(letter.hwnd, act, letter.from, leaves),
            None => {
                let (message, wparam, lparam) = (letter.message, letter.wparam, letter.lparam);
                self.call_procedure(letter.hwnd, message, wparam, lparam, &letter.packed, letter.ansi)
            }
        };
        if let Some(queue) = self.queues.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&me) {
            queue.end();
        }
        SAID.set(outer);
        self.show_receive_flags();
        self.reply(&letter, answer);
    }

    /// 正在替别的线程动窗口，接下来调窗口过程的是系统自己发的那一条
    pub(super) fn speaks_for_another() -> bool {
        SAID.get() == Said::Between
    }

    /// 替别的线程动窗口时发一条：窗口过程先用 ReplyMessage 答了的算那个答案，它带回来的（WINDOWPOS 这些）一概不算，答以前改的也不算
    /// （`Window/seam_reply_change`、`seam_reply_client`）
    #[cold]
    pub(super) fn say_for_another(&self, packed: &[u8], call: impl FnOnce() -> Option<Answer>) -> Option<Answer> {
        SAID.set(Said::Asked);
        let answer = call();
        let Said::Replied(result) = SAID.replace(Said::Between) else { return answer };
        self.show_receive_flags();
        answer.map(|_| (result, packed.to_vec()))
    }

    /// 答一封信：叫醒等着的，或者让发的那条线程去调它的回调。已经答过的答 false
    fn reply(&self, letter: &Letter, answer: Option<Answer>) -> bool {
        let result = answer.as_ref().map(|(result, _)| *result);
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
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
        drop(queues);
        if first {
            self.notify_queues();
        }
        first
    }

    /// 正在做的那封信写进 TEB，user32 的 InSendMessageEx 直接读
    fn show_receive_flags(&self) {
        use crate::wine::{CLIENT_INFO_RECEIVE_FLAGS, TEB_WIN32_CLIENT_INFO};
        let queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        let mut flags =
            queues.get(&Self::thread_id()).and_then(|q| q.current()).map_or(letter::ISMEX_NOSEND, |l| l.flags());
        drop(queues);
        if matches!(SAID.get(), Said::Replied(_)) {
            flags |= letter::ISMEX_REPLIED;
        }
        if let Some(teb) = base_nt::thread::Thread::current().map(|t| t.teb()).filter(|&teb| teb != 0) {
            self.memory.write(teb + TEB_WIN32_CLIENT_INFO + CLIENT_INFO_RECEIVE_FLAGS, &flags.to_le_bytes());
        }
    }

    /// `NtUserReplyMessage(结果)`（文档「ReplyMessage」）：窗口过程还没返回就先答，发的人接着走；窗口过程返回的就不算了。
    /// 不是在做别的线程发来的、已经答过的答 FALSE。替别的线程动窗口时答的是正在做的那一条消息，不是整件事：请的那条线程照样等到做完
    /// （`Window/seam_reply_show`、`seam_reply_style`）
    pub(super) fn reply_message(&self, a: &Arguments) -> Status {
        let current = {
            let queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            queues.get(&Self::thread_id()).and_then(|queue| queue.current().cloned())
        };
        let Some(letter) = current else { return Status(0) };
        if letter.act.is_some() {
            let first = SAID.get() == Said::Asked;
            if first {
                SAID.set(Said::Replied(a.get(0) as i64));
                self.show_receive_flags();
            }
            return Status(first.into());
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
    /// 这条线程的窗口照 SendMessage 直接调窗口过程，等不等都一样（ADR 0286）；到时间的错误码 1460
    pub(super) fn send_message_timeout(&self, a: &Arguments) -> Status {
        let (hwnd, params, ansi) = (a.get(0), a.get(4), a.get(6) as u32 != 0);
        let (message, wparam, lparam) = (a.get(1) as u32, a.get(2), a.get(3));
        let asked = self.memory.read_i64(params).unwrap_or(0) as u64;
        let patience = Patience { flags: asked as u32, timeout: Duration::from_millis(asked >> 32) };
        let me = Self::thread_id();
        let one = |full: u32, owner: u64| -> Result<i64, Failure> {
            if owner == me {
                let answer = self.call_procedure(full, message, wparam, lparam, &[], ansi);
                return answer.map(|(result, _)| result).ok_or(Failure::Lost);
            }
            let letter = Letter::new(full, message, wparam, lparam, &[], ansi, How::Wait, me);
            self.deliver(owner, letter, Some(patience)).map(|(result, _)| result)
        };
        let owner_of = |hwnd: u64| self.windows.full(hwnd).zip(self.windows.with(hwnd, |w| w.thread));
        let answer = if hwnd == HWND_BROADCAST {
            for (full, owner) in self.to_everyone().into_iter().filter_map(|w| owner_of(u64::from(w))) {
                let _ = one(full, owner);
            }
            Ok(1)
        } else {
            owner_of(hwnd).ok_or(Failure::Lost).and_then(|(full, owner)| one(full, owner))
        };
        let (done, result) = match answer {
            Ok(result) => (1u64, result as u64),
            Err(failure) => {
                self.set_last_error(match failure {
                    Failure::Lost => ERROR_INVALID_WINDOW_HANDLE,
                    Failure::TimedOut => ERROR_TIMEOUT,
                });
                (0, 0)
            }
        };
        self.memory.write(params + 8, &done.to_le_bytes());
        wide(result)
    }

    /// 文档「SendNotifyMessageW」：这条线程的窗口和 SendMessage 一样当场做，别的线程的放进它的队列就走。答 TRUE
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
        let (hwnd, message, wparam, lparam) = (a.get(0), a.get(1) as u32, a.get(2), a.get(3));
        let ansi = a.get(6) as u32 != 0;
        let me = Self::thread_id();
        // 答案回来放进自己的队列（[`Calls::reply`]）：没有就建好
        self.queues.lock().unwrap_or_else(PoisonError::into_inner).entry(me).or_default();
        let one = |full: u32| -> bool {
            let Some(owner) = self.windows.with(u64::from(full), |w| w.thread) else { return false };
            if owner != me {
                return self.drop_off(owner, &Arc::new(Letter::new(full, message, wparam, lparam, &[], ansi, how, me)));
            }
            let result = self.call_procedure(full, message, wparam, lparam, &[], ansi).map_or(0, |(result, _)| result);
            if let How::Callback { callback, data } = how {
                Self::send_answered(callback, full, message, data, result);
            }
            true
        };
        let done = if hwnd == HWND_BROADCAST {
            self.to_everyone().into_iter().for_each(|window| {
                one(window);
            });
            true
        } else {
            self.windows.full(hwnd).is_some_and(one)
        };
        if !done {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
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
