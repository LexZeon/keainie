// SPDX-License-Identifier: LGPL-2.1-or-later
//! 鼠标当指针给（文档「EnableMouseInPointer」）：换成什么、记什么在 [`base_nt::pointer`]，这里是开关、
//! 和取消息那一套（[`Calls::hardware_mouse`]）接起来的几处、程序来问的几个函数。次序照真 Windows 2025 的
//! `twenty/mouseptr.c`。

use super::*;
use base_nt::pointer::*;

/// [`Calls`] 的 `mouse_in_pointer`：整个进程开着、说过不要
pub(super) const ON: u32 = 1;
const OFF: u32 = 2;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_PARAMETER: u32 = 87;

/// 一条鼠标消息怎么给
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Way {
    /// 当指针给
    pub turn: bool,
    /// 是当指针给过、程序交回来的那条
    pub again: bool,
    /// 按下以后归了哪个窗口；没按着、没开的是 0
    pub contact: u32,
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 文档「EnableMouseInPointer」：头一次说了算，一样的再说照成，改口答 FALSE、错误码 5
    pub(super) fn enable_mouse_in_pointer(&self, a: &Arguments) -> Status {
        let wanted = match a.get(0) as u32 {
            0 => OFF,
            1 => ON,
            _ => {
                self.set_last_error(ERROR_INVALID_PARAMETER);
                return Status(0);
            }
        };
        let before = self.mouse_in_pointer.compare_exchange(0, wanted, Ordering::Relaxed, Ordering::Relaxed);
        if before.is_err_and(|set| set != wanted) {
            self.set_last_error(ERROR_ACCESS_DENIED);
            return Status(0);
        }
        Status(1)
    }

    /// user32 按编号要的 2561 号：只管这一条线程，IsMouseInPointerEnabled 照旧答没有
    pub(super) fn enable_mouse_in_pointer_for_thread(&self, _: &Arguments) -> Status {
        let mut queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.own_queue(&mut queues).points_here = true;
        Status(1)
    }

    /// 文档「IsMouseInPointerEnabled」
    pub(super) fn is_mouse_in_pointer_enabled(&self, _: &Arguments) -> Status {
        Status(u32::from(self.mouse_in_pointer.load(Ordering::Relaxed) == ON))
    }

    /// 刚取走的那条鼠标消息怎么给
    pub(super) fn pointer_turn(&self) -> Way {
        let mut way = Way::default();
        self.with_queue_left(|q| {
            let (turn, again) = q.take_turn();
            way = Way { turn, again, contact: q.pointer.contact };
        });
        way
    }

    /// 双击认不认：上一次按下程序自己收下了的不认
    pub(super) fn pointer_click(&self, message: u32, turn: bool) -> u32 {
        let mut message = message;
        if turn {
            self.with_queue_left(|q| message = q.pointer.clicked(message));
        }
        message
    }

    /// 给 `hwnd` 以前，指针原来在别的窗口上的，先告诉那一个
    pub(super) fn leave_pointer(&self, hwnd: u32) {
        let mut left = None;
        self.with_queue_left(|q| left = if q.pointer.over == hwnd { None } else { q.pointer.leave() });
        if let Some((old, wparam)) = left {
            // 输入口说的窗口从队列里取，别的是直接叫（inputsink.cpp）
            if self.sinks.any() && self.sinks.of(old).is_some() {
                self.post(old.into(), WM_POINTERLEAVE, wparam, 0);
                return;
            }
            let _ = self.send(old, WM_POINTERLEAVE, wparam, 0);
        }
    }

    /// 光标去了别的线程、别的程序：还记在 `hwnd` 上的告诉它
    pub(super) fn pointer_gone(&self, hwnd: u32) {
        let mut over = 0;
        self.with_queue_left(|q| over = q.pointer.over);
        if over == hwnd && self.owns(hwnd) {
            self.leave_pointer(0);
        }
    }

    /// 光标挪了，消息给了 `told` 那条线程：指针还在别的线程窗口上的，请那条线程告诉它。按着键的不算离开
    pub(super) fn pointer_moved(&self, told: Option<u64>) {
        let mut said = Vec::new();
        for (&thread, queue) in self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter_mut() {
            let pointer = &queue.pointer;
            if pointer.over != 0 && pointer.contact == 0 && Some(thread) != told {
                let over = pointer.over;
                queue.push_event(base_nt::queue::Event::LeavePointer(over));
                said.push(thread);
            }
        }
        for thread in said {
            self.notify_queue(thread);
        }
    }

    /// 按着鼠标键、光标到了 `thread` 以外的地方：按下那条线程的指针归哪个窗口，和它的客户区
    pub(super) fn pointer_contact(&self, held: bool, thread: Option<u64>) -> Option<(u32, base_nt::metrics::Rect)> {
        let pressed = self.pressed_in.load(Ordering::Relaxed);
        if !held || pressed == 0 || thread == Some(pressed) {
            return None;
        }
        let contact = {
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            queues.get(&pressed).map_or(0, |q| q.pointer.contact)
        };
        self.windows.with(u64::from(contact), |w| (contact, w.client)).filter(|_| contact != 0)
    }

    /// 把鼠标消息 `m` 换成指针消息，写进程序给的 MSG
    pub(super) fn give_pointer(&self, m: &base_nt::queue::Message, outside: bool, at: u64) {
        let m = base_nt::queue::Message { pt: self.message_screen(m.pt), ..*m };
        let mut turned = m;
        self.with_queue_left(|q| {
            turned = q.pointer.turn(&m, outside, counter());
            q.offer(turned.message);
        });
        self.memory.write(at, &turned.to_bytes());
    }

    /// 程序自己收下了的那条：下一次取消息时再问一次点在哪，就没有了（mouseptr.c 的 eat）
    pub(super) fn pointer_kept(&self, m: &base_nt::queue::Message) {
        if self.input.of(Self::thread_id()).capture == 0 && self.window_under(m.pt.0, m.pt.1) == Some(m.hwnd) {
            let _ = self.pass_through(m.hwnd, m.pt);
        }
    }

    /// `NtUserGetPointerInfoList(号, 种类, 一条 POINTER_INFO 多大, 0, 给的那种多大, 几次, 几个, 写到哪)`：
    /// 文档「GetPointerInfo」「GetPointerFrameInfoHistory」一家都从这里答。鼠标只有一个、不留历史，总是一条；
    /// 笔、手指的那几格是 0。没有这个指针的答 FALSE、错误码 87
    pub(super) fn get_pointer_info_list(&self, a: &Arguments) -> Status {
        let mut last = None;
        self.with_queue_left(|q| last = q.pointer.last);
        let (one, whole) = (a.get(2) as usize, a.get(4) as usize);
        let Some(last) =
            last.filter(|_| a.get(0) as u32 == MOUSE && SIZES.contains(&one) && (one..=256).contains(&whole))
        else {
            self.set_last_error(ERROR_INVALID_PARAMETER);
            return Status(0);
        };
        let mut room = true;
        for count in [a.get(5), a.get(6)].into_iter().filter(|&count| count != 0) {
            let mut given = [0; 4];
            if !self.memory.read(count, &mut given) || !self.memory.write(count, &1u32.to_le_bytes()) {
                self.set_last_error(998);
                return Status(0);
            }
            room &= given != [0; 4];
        }
        if a.get(7) != 0 && room {
            let mut bytes = last.to_bytes(one, base_nt::raw_input::DEVICES[0].0);
            bytes.resize(whole, 0);
            if !self.memory.write(a.get(7), &bytes) {
                self.set_last_error(998);
                return Status(0);
            }
        }
        Status(1)
    }
}
