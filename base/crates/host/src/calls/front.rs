// SPDX-License-Identifier: LGPL-2.1-or-later
//! 前台窗口在几个进程之间换（[`base_nt::desk`]；真 Windows 的答案 tools/nt-answers/two/fore.c）。
//!
//! 整个桌面一个前台窗口。换到别的进程的窗口、从别的进程换过来，两边的线程收到的消息和同一个进程的两条线程之间换一样：前台那一格
//! 换好以后，给失去的、得到的那条线程各放一件事（[`base_nt::queue::Event`]），线程取消息时自己做。别的进程的线程，这件事交到
//! 那边去放（[`NAME`]），放下就回来，不等窗口过程；那边整个停住了的也不等（[`base_nt::duplicate::Elsewhere::tell`]）。
//!
//! 前台那个进程没了：好好退出的自己交出去（[`crate::front::leave`]），被杀的由等着它的进程交（[`crate::front::process_gone`]），没人等的
//! 由头一个问前台的交（[`Calls::front_window`]）。
//!
//! 还没做的：几个进程的线程合用一份输入（AttachThreadInput 接别的进程的线程，主人在别的进程的窗口）。

use super::*;
use base_nt::queue::Event;
use base_nt::remote::{Argument, Kind, Parcel};
use base_nt::window::{Left, WA_ACTIVE};
use std::sync::PoisonError;

/// 给那边的线程放一件换前台的事：不是真有的系统调用，程序按号叫不到
pub(crate) const NAME: &str = "KeainieFrontEvent";
/// 哪一件：[`COMES`]、[`GOES`] 的后面是那边的窗口、另一条线程，[`STAYS`] 的只有窗口；[`TYPED`] 的是消息、wParam、lParam、哪个键，
/// [`TOUCHED`] 的没有，[`HOTKEY`] 的是键、修饰键、本来就按着没有、哪个进程按的
pub(super) const SHAPE: &[Kind] = &[Kind::Value; 5];
const GOES: u64 = 0;
const COMES: u64 = 1;
const TYPED: u64 = 2;
/// 要换给那边的窗口没换成：在它自己的线程里激活，前台不动
const STAYS: u64 = 3;
/// 用户按了一下键，马上交过来：停环境时答应过的要重新问（ADR 0320）
const TOUCHED: u64 = 4;
/// 这边按了一组键，是那边登记的快捷键：登记着的答 1
const HOTKEY: u64 = 5;

fn parcel(values: [u64; 5]) -> Parcel {
    Parcel { arguments: values.map(Argument::Value).to_vec(), ..Parcel::default() }
}

/// 告诉 `hwnd` 的线程：前台到它这里来了，以前在 `from` 那条线程（没有了的是 0）
pub(crate) fn comes(hwnd: u32, from: u64) -> Parcel {
    parcel([COMES, hwnd.into(), from, 0, 0])
}

/// 用户在 Mac 上换过来的（[`Calls::shown_by_mac`]），前台换走不到这么久的不算：是程序刚让出去、Mac 还没跟上
const SETTLES: u64 = 500;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 毫秒，几个进程一样（GetTickCount64）
    pub(super) fn now() -> u64 {
        crate::clock::shared_tick_count(counter)
    }

    /// 窗口是哪个别的进程的；这个进程自己的、没有的、那边已经没了的答 None。正在替别人跑的也答得出
    pub(super) fn home_of(&self, hwnd: u32) -> Option<u32> {
        self.elsewhere.get()?.window_owner(hwnd.into())
    }

    /// 前台窗口，和它在哪条线程、哪个别的进程（自己的是 None）。它的进程没了的，前台交给下一个再答；没有前台窗口答 None
    pub(super) fn front_window(&self) -> Option<(u32, u64, Option<u32>)> {
        // 交出去的那个可能也刚没了
        for _ in 0..4 {
            let front = self.input.foreground();
            if front == 0 {
                return None;
            }
            if let Some(thread) = self.windows.with(front.into(), |w| w.thread) {
                return Some((front, thread, None));
            }
            // 牌已经收掉、那一段又给了别人的也认得出：别把它当成那个人刚销毁的
            if let Some(gone) = self.input.desk().gone(front) {
                self.pass_front(gone);
                continue;
            }
            let (card, home) = (self.windows.last_seen(front.into()), self.home_of(front));
            // 锁着前台的那个进程销毁了它、还没再开窗口：前台还在那边（two/fore.c 的 `lock8`）；是自己的，就当还没有前台窗口，再开的照样到得了。
            // 那个进程没了的往下交
            let alive = home.is_some() || self.windows.has_block(front.into());
            if alive && self.input.desk().is_kept(front) {
                return home.map(|home| (front, 0, Some(home)));
            }
            if let Some((card, home)) = card.zip(home) {
                return Some((front, card.thread.into(), Some(home)));
            }
            // 刚销毁的，它那条线程正在往外交
            if alive {
                return None;
            }
            self.pass_front(card.map_or(Self::left_nowhere(front), |card| Left {
                hwnd: front,
                owner: card.owner,
                desktop: card.desktop,
                rank: card.rank(),
            }));
        }
        None
    }

    /// 说不出生前在哪的窗口：照最上面的算
    pub(super) fn left_nowhere(hwnd: u32) -> Left {
        Left { hwnd, owner: 0, desktop: base_nt::winstation::INPUT_DESKTOP, rank: (true, u64::MAX) }
    }

    /// 前台还是没了的 `gone` 的，交给下一个
    fn pass_front(&self, gone: Left) {
        if self.input.desk().is_for_nobody(gone.hwnd) {
            self.input.desk().change_front(gone.hwnd, 0);
            return;
        }
        self.input.desk().keep_front(0);
        if self.input.forget(gone.hwnd) {
            self.front_left(&gone, 0);
        }
    }

    /// 给 `hwnd` 那条线程 `thread` 放一件换前台的事，它在别的进程的交到那边去放
    pub(super) fn push_front_event(&self, hwnd: u32, thread: u64, event: Event) {
        let Some(process) = self.home_of(hwnd) else { return self.push_event(thread, event) };
        let (parcel, coming) = match event {
            Event::Activate { hwnd, from } => {
                self.yield_mac(process);
                (comes(hwnd, from), true)
            }
            Event::Deactivate { to } => (parcel([GOES, hwnd.into(), to, 0, 0]), false),
            _ => return,
        };
        let Some(elsewhere) = self.elsewhere.get() else { return };
        match elsewhere.tell(process, NAME, &parcel) {
            // 挑好它以后，那边把它销毁了：那时前台还不是它，那边不会再往下交
            Ok(Some(told)) if told.status == Status(0) && coming => self.pass_front(Self::left_nowhere(hwnd)),
            #[cfg(target_arch = "x86_64")]
            Err(_) => crate::front::process_gone(process),
            _ => {}
        }
    }

    /// 前台换给了进程 `process`：Mac 上也让给它（[`crate::cocoa::yield_to`]），要在它那边激活以前。没有 Mac 窗口的不用
    fn yield_mac(&self, process: u32) {
        if !self.cocoa.lock().unwrap_or_else(PoisonError::into_inner).is_empty() {
            crate::cocoa::yield_to(process);
        }
    }

    /// 键盘焦点在别的进程 `process` 里：按键消息交到那边去
    pub(super) fn type_abroad(&self, process: u32, message: u32, wparam: u64, lparam: u64, key: u8) {
        let Some(elsewhere) = self.elsewhere.get() else { return };
        // 从别的进程交来、这一会儿前台又走了的，不再转手
        if !abroad::is_for_another() {
            let typed = parcel([TYPED, message.into(), wparam, lparam, key.into()]);
            let _ = elsewhere.tell(process, NAME, &typed);
        }
    }

    /// 用户在这边的 Mac 窗口里按了一下键，前台刚换到别的进程、Mac 还没跟上：键要交到那边去，动过的也是那个程序
    pub(super) fn touched_abroad(&self) {
        let Some(elsewhere) = self.elsewhere.get() else { return };
        if let Some((_, _, Some(process))) = self.front_window() {
            let _ = elsewhere.tell(process, NAME, &parcel([TOUCHED, 0, 0, 0, 0]));
        }
    }

    /// 这边按了 `vk` 和 `modifiers`，别的进程登记着这组快捷键：交给它，交到了答 true
    pub(super) fn hotkey_abroad(&self, vk: u8, modifiers: u32, held: bool) -> bool {
        let taken = crate::shared::already_open().is_some_and(|t| t.hotkey_elsewhere(vk.into(), modifiers));
        let Some(elsewhere) = self.elsewhere.get().filter(|_| taken) else { return false };
        let me = base_nt::process::this_id();
        let asked = parcel([HOTKEY, vk.into(), modifiers.into(), held.into(), me.into()]);
        let told =
            |process: u32| matches!(elsewhere.tell(process, NAME, &asked), Ok(Some(told)) if told.status == Status(1));
        crate::peer::everyone().into_iter().skip(1).any(told)
    }

    /// [`NAME`]：别的进程换了前台，和这边的一个窗口有关；或者在那边按了键，前台在这边
    pub(super) fn front_event(&self, a: &Arguments) -> Status {
        if !abroad::is_for_another() {
            return Status::NOT_IMPLEMENTED;
        }
        if a.get(0) == TYPED {
            self.key_typed(a.get(1) as u32, a.get(2), a.get(3), a.get(4) as u8, 0);
            return Status(1);
        }
        if a.get(0) == TOUCHED {
            self.touched.store(counter(), Ordering::Release);
            return Status(1);
        }
        if a.get(0) == HOTKEY {
            return Status(self.hotkey_asked(a.get(1) as u32, a.get(2) as u32, a.get(3) != 0, a.get(4) as u32).into());
        }
        let (comes, hwnd, other) = (a.get(0) == COMES, a.get(1) as u32, a.get(2));
        let Some(thread) = self.windows.with(hwnd.into(), |w| w.thread) else { return Status(0) };
        if a.get(0) == STAYS {
            self.push_event(thread, Event::Activate { hwnd, from: 0 });
            return Status(if self.input.was_in_front(thread) { 2 } else { 1 });
        }
        // 前台到这个程序来、离开这个程序（[`Calls::change_front`]）
        self.settle_front(comes);
        self.show_active();
        let event = if comes {
            // 在后台就激活着的，前台那个进程已经没了：从哪来的说不出来，也要补一条 WM_NCACTIVATE(1)（[`Calls::activate_here`]）
            let known = other != 0 || self.input.of(thread).active != hwnd;
            Event::Activate { hwnd, from: if known { other } else { u64::MAX } }
        } else {
            self.input.leaves_front(thread);
            // 那边自己拿过去的
            if let Some(process) = self.home_of(self.input.foreground()) {
                self.yield_mac(process);
            }
            Event::Deactivate { to: other }
        };
        self.push_event(thread, event);
        Status(1)
    }

    /// 前台那条线程在这个进程里的，把它此刻的活动窗口写给别的进程看（GetForegroundWindow 答的就是它）。活动窗口、前台换了就叫
    pub(super) fn show_active(&self) {
        let front = self.input.foreground();
        if let Some(thread) = self.windows.with(front.into(), |w| w.thread) {
            self.input.desk().tell_active(front, self.input.of(thread).active);
        }
    }

    /// 这条线程调 SetForegroundWindow，许不许它换前台（[`base_nt::desk::Desk::may_take`]）。前台在这个进程里的都许，
    /// 在别的进程里的，没锁着、到前台来的那一回还在也许（[`base_nt::attach`]；`use1`、`use4`、`grand`）
    pub(super) fn may_take_front(&self) -> bool {
        match self.front_window() {
            Some((_, _, Some(_))) => {
                let me = base_nt::process::this_id();
                !self.front_locked() && (self.input.desk().may_take(me, Self::now()) || self.input.may_return())
            }
            _ => true,
        }
    }

    /// 前台是不是这个进程锁着的
    pub(super) fn locks_front(&self) -> bool {
        self.input.desk().locked_by() == base_nt::process::this_id()
    }

    /// 前台锁着没有（LockSetForegroundWindow）。锁着它的进程没了的放开（two/fore.c 的 `lock1`）
    pub(super) fn front_locked(&self) -> bool {
        let desk = self.input.desk();
        let holder = desk.locked_by();
        let there = holder == base_nt::process::this_id()
            || crate::shared::already_open().is_some_and(|shared| shared.lives(base_nt::process::mac_from_id(holder)));
        if holder != 0 && !there {
            desk.unlock_for(holder);
        }
        holder != 0 && there
    }

    /// 前台在别的进程里、它锁着：这边的窗口不管谁叫它激活（自己、前台那个进程替它显示、提到上面），都只在自己线程里激活
    /// （two/fore.c 的 `lock3`、`lock4`）
    pub(super) fn front_kept(&self) -> bool {
        self.input.desk().locked() && matches!(self.front_window(), Some((_, _, Some(_)))) && self.front_locked()
    }

    /// 用户按了一下键、鼠标键（SendInput 发的也算），给窗口 `target`（没有的是 0），它在别的进程 `home` 里：谁能到前台来跟着变（[`base_nt::desk::Desk::pressed`]）
    pub(super) fn pressed(&self, target: u32, home: Option<u32>) {
        let me = base_nt::process::this_id();
        let to = if target == 0 { 0 } else { home.map_or(me, base_nt::process::id_from_mac) };
        self.input.desk().pressed(to, me, Self::now());
    }

    /// 不许换前台的 SetForegroundWindow：只在自己线程里激活，答 FALSE（`allow` 的 `front p1`、`right5`）；别的进程的窗口也是，
    /// 在它那条线程里（`lock2` 的 `front c1`）
    pub(super) fn refused_front(&self, top: u32) -> Status {
        if self.home_of(top).is_some() {
            self.stay_behind(top);
            return Status(0);
        }
        if self.windows.with(top.into(), |w| w.thread) == Some(Self::thread_id())
            && self.input.of(Self::thread_id()).active != top
            && self.activate_asked(top, 0, WA_ACTIVE, false)
        {
            self.set_last_error(0);
        }
        // 用户看得到它想出来：Windows 上任务栏的按钮闪（文档「SetForegroundWindow」的 Remarks），Mac 上跳一下程序坞的图标，每回都跳
        if self.visible(top.into()) {
            crate::cocoa::ask_attention();
        }
        Status(0)
    }

    /// 别的进程的窗口 `top` 没换到前台来：在它自己的线程里激活。答那条线程以前当没当过前台
    pub(super) fn stay_behind(&self, top: u32) -> bool {
        let Some((process, elsewhere)) = self.home_of(top).zip(self.elsewhere.get()) else { return false };
        let told = elsewhere.tell(process, NAME, &parcel([STAYS, top.into(), 0, 0, 0]));
        matches!(told, Ok(Some(told)) if told.status == Status(2))
    }

    /// `hwnd` 是外壳的窗口（[`crate::progman`]）
    pub(super) fn is_shell(&self, hwnd: u64) -> bool {
        hwnd as u32 == base_nt::window::SHELL && self.windows.card(hwnd).is_some()
    }

    /// 发给外壳的消息（参数同 NtUserMessageCall）：答标题、标题多长（progman.c 的 `asked for title`），别的它那边没有人做，答 0
    pub(super) fn sent_to_shell(&self, a: &Arguments) -> Status {
        let title: Vec<u16> = crate::progman::TITLE.encode_utf16().collect();
        match a.get(1) as u32 {
            base_nt::window::WM_GETTEXTLENGTH => Status(title.len() as u32),
            base_nt::window::WM_GETTEXT if a.get(2) > 0 => {
                let count = title.len().min(a.get(2).min(u64::from(u32::MAX)) as usize - 1);
                let ansi = a.get(6) as u32 != 0;
                let bytes: Vec<u8> = title[..count]
                    .iter()
                    .chain([&0])
                    .flat_map(|c| c.to_le_bytes().into_iter().take(if ansi { 1 } else { 2 }))
                    .collect();
                Status(if self.memory.write(a.get(3), &bytes) { count as u32 } else { 0 })
            }
            _ => Status(0),
        }
    }

    /// SetForegroundWindow(外壳的窗口)：前台让出去，谁也不在前台（progman.c 的 `give to shell`）。不许换前台的答 FALSE
    pub(super) fn front_to_shell(&self) -> Status {
        if self.input.foreground() == 0 {
            return Status(1);
        }
        if !self.may_take_front() || self.front_locked() {
            return Status(0);
        }
        self.move_front(0, 0);
        self.set_last_error(0);
        Status(1)
    }

    /// AllowSetForegroundWindow(进程)（文档；`allow` 的几行）：没有这个进程的答 FALSE、错误码 87，自己这时也不许换前台的答 FALSE、错误码 5
    pub(super) fn allow_front(&self, process: u32) -> Status {
        const ERROR_INVALID_PARAMETER: u32 = 87;
        const ERROR_ACCESS_DENIED: u32 = 5;
        let there = process == base_nt::desk::ASFW_ANY
            || process == base_nt::process::this_id()
            || self.elsewhere.get().is_some_and(|e| e.everyone().iter().any(|one| one.id == process));
        let refused = if !there {
            ERROR_INVALID_PARAMETER
        } else if !self.may_take_front() {
            ERROR_ACCESS_DENIED
        } else {
            self.input.desk().allow(process, Self::now());
            return Status(1);
        };
        self.set_last_error(refused);
        Status(0)
    }

    /// LockSetForegroundWindow(锁上、放开)（文档）：前台不在这个进程里的、别的数答 FALSE、错误码 5（`allow` 的 lock 几行）
    pub(super) fn lock_front(&self, code: u32) -> Status {
        const LSFW_LOCK: u32 = 1;
        const LSFW_UNLOCK: u32 = 2;
        const ERROR_ACCESS_DENIED: u32 = 5;
        let ours = self.front_window().is_none_or(|(_, _, home)| home.is_none());
        if !ours || !matches!(code, LSFW_LOCK | LSFW_UNLOCK) {
            self.set_last_error(ERROR_ACCESS_DENIED);
            return Status(0);
        }
        let holder = (code == LSFW_LOCK).then(base_nt::process::this_id);
        self.input.desk().lock(holder, Self::now());
        Status(1)
    }

    /// 用户在 Mac 上把这个程序换到前面来了（点了程序坞、切换程序，或者键盘已经打到这里），前台窗口却还归别的进程、一个也没有：
    /// 换给这个进程最近用过的那扇（[`base_nt::window::Windows::to_come_back`]）。程序自己刚换走的不算（[`SETTLES`]）
    pub(super) fn shown_by_mac(&self) {
        let ours = self.front_window().is_some_and(|(_, _, home)| home.is_none());
        if ours || self.input.desk().front_for(Self::now()) < SETTLES {
            return;
        }
        let Some(top) = self.windows.to_come_back() else { return };
        let Some(thread) = self.windows.with(top.into(), |w| w.thread) else { return };
        // 用户自己换的，锁着的放开（文档「LockSetForegroundWindow」的 Remarks）
        self.input.desk().unlock();
        let from = self.move_front(top, thread);
        self.push_event(thread, Event::Activate { hwnd: top, from });
    }
}
