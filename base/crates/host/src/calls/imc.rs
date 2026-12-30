// SPDX-License-Identifier: LGPL-2.1-or-later
//! 输入法上下文的窗口调用（文档「Input Method Manager」）：哪个窗口用哪个上下文在 [`base_nt::imc`]，上下文里的东西归借来的 imm32
//! （接口照 Wine 的 `include/ntuser.h`，只当对接线索）。组字数据按 Wine 的 ime_driver_call_params 交回 imm32。

use super::*;
use base_nt::class::ERROR_INVALID_PARAMETER;

/// `include/ntuser.h` 的 `ntuser_thread_info.default_imc`：imm32 直接读写这条线程的默认上下文
const CLIENT_INFO_DEFAULT_IMC: u64 = 52;
/// `enum associate_input_context_result`
const AICR_OK: u32 = 0;
const AICR_FOCUS_CHANGED: u32 = 1;
const AICR_FAILED: u32 = 2;
/// `enum input_context_attr`
const CLIENT_POINTER: u32 = 0;
const THREAD_ID: u32 = 1;

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn contexts(&self) -> std::sync::MutexGuard<'_, base_nt::imc::Contexts> {
        self.contexts.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 本线程的默认上下文记进 TEB：imm32 看见是 0 会自己再要一个
    fn note_default_context(&self) {
        let Some(thread) = base_nt::thread::Thread::current() else { return };
        let handle = self.contexts().default_of(thread.id());
        let at = thread.teb() + crate::wine::TEB_WIN32_CLIENT_INFO + CLIENT_INFO_DEFAULT_IMC;
        self.memory.write(at, &handle.to_le_bytes());
    }

    /// 窗口用哪个上下文（文档「ImmGetContext」）：没有的答 0；窗口不在答 0、错误码 1400（`Window/as_imc`）
    pub(crate) fn window_context(&self, hwnd: u64) -> u32 {
        let Some((window, thread)) =
            self.windows.with(hwnd, |w| w.thread).zip(self.windows.full(hwnd)).map(|(t, h)| (h, t))
        else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return 0;
        };
        if thread == Self::thread_id() {
            self.note_default_context();
        }
        self.contexts().of_window(window, thread)
    }

    /// `NtUserCreateInputContext(imm32 的指针)`（文档「ImmCreateContext」）：指针是 0 的是要本线程的默认上下文
    pub(crate) fn create_input_context(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        Status(self.contexts().create(Self::thread_id(), a.get(0)))
    }

    /// `NtUserDestroyInputContext(上下文)`（文档「ImmDestroyContext」）：默认的、不在的答 0
    pub(crate) fn destroy_input_context(&self, a: &Arguments) -> Status {
        let focus = self.input.of(Self::thread_id()).focus;
        let active = focus != 0 && self.window_context(focus.into()) == a.u32(0);
        let done = self.contexts().destroy(a.get(0) as u32);
        if done && active {
            self.end_ime(focus);
            self.edit_focus(focus);
        }
        if !done {
            self.set_last_error(ERROR_INVALID_HANDLE);
        }
        Status(u32::from(done))
    }

    /// `NtUserQueryInputContext(上下文, 问什么)`：imm32 放的指针、是哪条线程的；不在答 0、错误码 6
    pub(crate) fn query_input_context(&self, a: &Arguments) -> Status {
        let Some((data, thread)) = self.contexts().query(a.get(0) as u32) else {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(0);
        };
        match a.get(1) as u32 {
            CLIENT_POINTER => wide(data),
            THREAD_ID => wide(thread),
            other => {
                self.not_done("NtUserQueryInputContext", other, None);
                Status(0)
            }
        }
    }

    /// `NtUserUpdateInputContext(上下文, 改什么, 值)`：只有 imm32 的指针能改
    pub(crate) fn update_input_context(&self, a: &Arguments) -> Status {
        if a.get(1) as u32 != CLIENT_POINTER {
            self.not_done("NtUserUpdateInputContext", a.get(1) as u32, None);
            return Status(0);
        }
        let done = self.contexts().set_data(a.get(0) as u32, a.get(2));
        if !done {
            self.set_last_error(ERROR_INVALID_HANDLE);
        }
        Status(u32::from(done))
    }

    /// `NtUserAssociateInputContext(窗口, 上下文, 标志)`（文档「ImmAssociateContextEx」）：有焦点的窗口换了的答 1，imm32 再告诉窗口
    pub(crate) fn associate_input_context(&self, a: &Arguments) -> Status {
        let hwnd = a.get(0);
        let Some((window, thread)) = self.windows.full(hwnd).zip(self.windows.with(hwnd, |w| w.thread)) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(AICR_FAILED);
        };
        let changed = self.contexts().associate(window, thread, a.get(1) as u32, a.get(2) as u32);
        match changed {
            None => {
                self.set_last_error(ERROR_INVALID_HANDLE);
                Status(AICR_FAILED)
            }
            Some(true) if self.input.of(thread).focus == window => {
                if thread == Self::thread_id() {
                    self.end_ime(window);
                    self.edit_focus(window);
                }
                Status(AICR_FOCUS_CHANGED)
            }
            Some(_) => Status(AICR_OK),
        }
    }

    /// `NtUserDisableThreadIme(线程)`（文档「ImmDisableIME」）：0 是本线程，-1 是整个进程
    pub(crate) fn disable_thread_ime(&self, a: &Arguments) -> Status {
        let thread = match a.get(0) as u32 {
            0 => Some(Self::thread_id()),
            u32::MAX => None,
            other => Some(u64::from(other)),
        };
        self.contexts().disable(thread);
        if thread.is_none_or(|t| t == Self::thread_id()) {
            self.end_ime(self.input.of(Self::thread_id()).focus);
            self.edit_focus(0);
        }
        Status(1)
    }

    /// `NtUserBuildHimcList(线程, 放得下几个, 放在哪, 几个)`（文档「ImmEnumInputContext」）：0 是本线程，-1 是整个进程
    pub(crate) fn build_himc_list(&self, a: &Arguments) -> Status {
        let thread = match a.get(0) as u32 {
            0 => Self::thread_id(),
            u32::MAX => 0,
            other => u64::from(other),
        };
        let list = self.contexts().of_thread(thread);
        let room = a.get(1) as u32 as usize;
        let bytes: Vec<u8> = list.iter().take(room).flat_map(|h| u64::from(*h).to_le_bytes()).collect();
        let count = (list.len() as u32).to_le_bytes();
        if room == 0 || !self.memory.write(a.get(2), &bytes) || !self.memory.write(a.get(3), &count) {
            return Status::INVALID_PARAMETER;
        }
        if list.len() > room {
            return Status::BUFFER_TOO_SMALL;
        }
        Status::SUCCESS
    }

    /// `NtUserQueryWindow(窗口, 问什么)`：0、1 哪个进程，2 哪条线程，3、4 那条线程的活动窗口、焦点，5 卡没卡住，
    /// 7 是不是前台线程的，8 默认的输入法窗口，9 默认的输入法上下文（`include/ntuser.h` 的 WINDOWINFOCLASS）
    pub(crate) fn query_window(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        const DEFAULT_IME_WINDOW: u32 = 8;
        let (hwnd, class) = (a.get(0), a.get(1) as u32);
        if class == DEFAULT_IME_WINDOW {
            return Status(self.default_ime_window(hwnd).unwrap_or(0));
        }
        let Some((process, thread)) = self.maker_of(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        match class {
            0 | 1 => return Status(process),
            2 => return Status(thread),
            _ => {}
        }
        // 别的几样，别的进程的窗口在分派的地方交到那边去问（[`abroad`]）
        let thread = u64::from(thread);
        let foreground = || self.windows.with(u64::from(self.input.foreground()), |w| w.thread);
        match class {
            3 => Status(self.input.of(thread).active),
            4 => Status(self.input.of(thread).focus),
            5 => Status(self.looks_hung(thread).into()),
            7 => Status(u32::from(foreground() == Some(thread))),
            9 => Status(self.contexts().default_of(thread)),
            other => {
                self.not_done("NtUserQueryWindow", other, None);
                self.set_last_error(ERROR_INVALID_PARAMETER);
                Status(0)
            }
        }
    }
}

use base_nt::imc::{Change, Input};
use base_nt::metrics::Rect;
use std::cell::RefCell;

// Wine 的 ImeToAsciiEx 先问大小，扩容后再取。同一线程、同一上下文这一趟有效。
// 回调前拿走旧值，返回时放回，不能拿着借用调窗口过程。
thread_local! {
    static DATA: RefCell<Option<(u32, Vec<u8>)>> = const { RefCell::new(None) };
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 文档「ImmDisableIME」「ImmAssociateContext」「RAWINPUTDEVICE」。
    pub(super) fn ime_context(&self, hwnd: u32) -> Option<u32> {
        let thread = self.windows.with(hwnd.into(), |w| w.thread)?;
        if self.input.of(thread).focus != hwnd {
            return None;
        }
        // 微软「Edit Control Styles」：密码和只读编辑框不接受组字，台子也一样。
        if self.windows.with(hwnd.into(), |w| w.style & (0x20 | 0x800) != 0) == Some(true) && self.standard(hwnd) {
            return None;
        }
        let device = self.raw_input.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keyboard();
        if device.is_some_and(|d| d.flags & base_nt::raw_input::RIDEV_NOLEGACY == base_nt::raw_input::RIDEV_NOLEGACY) {
            return None;
        }
        self.contexts().accepts(hwnd, thread)
    }

    /// 文档「CANDIDATEFORM」「COMPOSITIONFORM」「GetCaretPos」。先加窗口自己的
    /// 客户区原点，再统一换成台子单位或 Mac 后备像素。
    pub(super) fn ime_rect(&self, hwnd: u64, scale: i32) -> Option<Rect> {
        let thread = self.windows.with(hwnd, |w| w.thread)?;
        let full = self.windows.full(hwnd)?;
        let caret = self
            .queues
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&thread)
            .and_then(|q| q.caret.info())
            .filter(|(h, ..)| *h == full)
            .map(|(_, _, r)| r);
        self.windows.with(hwnd, |w| {
            // ADR 0337、B95：没有任何定位信息时用客户区左下角的最后一格。
            let r = w
                .tsf_rect
                .or(w.candidate_rect)
                .or(w.composition_rect)
                .or(caret)
                .map(|r| base_nt::paint::offset(&r, w.client.left, w.client.top))
                .unwrap_or_else(|| Rect {
                    left: w.client.left,
                    right: w.client.left.saturating_add(1),
                    top: w.client.bottom.saturating_sub(1),
                    bottom: w.client.bottom,
                });
            r.in_scale(w.scale(), scale)
        })
    }

    // LowLevelKeyboardProc、Window/od_rawkey：输入法只接替普通消息，物理键还要交给原始输入。
    pub(super) fn ime_physical(&self, code: u16, up: bool) -> Option<(u16, bool)> {
        let (pos, scan, extended) = crate::mac_input::key(code)?;
        let vk = self.input_vk(pos, Some((code, up)));
        let key = base_nt::input::Key { vk, scan, extended, up, packet: None };
        if self.keyboard_refuses(key) {
            return None;
        }
        let mut preview = self.keyboard.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        preview.keys = self.desk().held();
        let (message, vk, _) = preview.key(key);
        self.raw_key(
            base_nt::raw_input::Keyboard { scan, extended, up, message, vk: vk as u8, extra: 0 },
            raw::MAC_KEYBOARD,
        );
        Some((scan, extended))
    }

    pub(super) fn ime_key(&self, input: base_nt::imc::Stroke, code: Option<(u16, bool)>) {
        let hwnd = input.hwnd;
        // Keyboard Input Overview：后台线程还保留自己的焦点，不能只比线程内的焦点。
        if self.key_home() != (hwnd, None) {
            return;
        }
        let context = self.ime_context(hwnd);
        if let Some((key, _)) = code {
            if self.plain_key(key, context.is_none()) {
                self.mac_key(key, false);
                return;
            }
        }
        if context != Some(input.himc) {
            return;
        }
        let Some(thread) = self.windows.with(hwnd.into(), |w| w.thread) else { return };
        // 微软「WM_KEYDOWN」第 30 位，Apple「NSEvent.isARepeat」。
        let mut lparam = 1 | (u64::from(code.is_some_and(|(_, repeat)| repeat)) << 30);
        if let Some((key, _)) = code {
            if let Some((scan, extended)) = self.ime_physical(key, false) {
                lparam |= (u64::from(scan) << 16) | (u64::from(extended) << 24);
            } else if crate::mac_input::key(key).is_some() {
                return;
            }
        }
        let pt = *self.cursor.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let message =
            base_nt::queue::Message { hwnd, message: 0x100, wparam: 0xe5, lparam, time: Came::now().time, pt };
        if let Some(q) = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_mut(&thread) {
            q.post_ime(message, input);
        }
        self.notify_queue(thread);
    }

    /// 文档「ImmGetDefaultIMEWnd」、真 Windows（imewindow.c）：每条线程共用一扇看不见的窗口，主人是顶层窗口；还没有
    /// 普通窗口时没有它，主人没了就换主人。借来的 user32 在内置 IME 类上调用 imm32 的窗口过程。有人问、有字要组时才建，
    /// 建的时候防止钩子重入。别的线程还没建的答没有
    fn default_ime_window(&self, hwnd: u64) -> Option<u32> {
        let me = Self::thread_id();
        let thread = if hwnd == 0 { me } else { self.windows.with(hwnd, |w| w.thread)? };
        if self.contexts().is_off(thread) {
            return None;
        }
        if thread != me {
            let queues = self.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            return queues.get(&thread).map(|q| q.ime_window).filter(|&w| w != 0 && w != u32::MAX);
        }
        let was = self.with_own_queue(|q| q.ime_window);
        if was != 0 {
            return (was != u32::MAX).then_some(was);
        }
        let owner = if hwnd == 0 { self.windows.top_levels(me).first().copied()? } else { self.windows.root(hwnd)? };
        self.build_ime(|| {
            self.temporary(24, |at| {
                let mut data = [0u8; 24];
                data[..4].copy_from_slice(&[6, 0, 8, 0]);
                data[8..16].copy_from_slice(&(at + 16).to_le_bytes());
                data[16..22].copy_from_slice(b"I\0M\0E\0");
                if !self.memory.write(at, &data) {
                    return None;
                }
                let mut a = [0u64; 18];
                a[0] = 0x08000080; // WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
                a[1] = at;
                a[4] = 0x80000000; // WS_POPUP
                a[7] = 1;
                a[8] = 1;
                a[9] = owner.into();
                let h = self.create_window(&Arguments::over(&a)).0;
                self.windows.full(h.into())
            })
        })
    }

    fn build_ime(&self, create: impl FnOnce() -> Option<u32>) -> Option<u32> {
        self.with_own_queue(|q| q.ime_window = u32::MAX);
        let made = create();
        // Window/thr_exit_moving：创建钩子能结束线程，不能把已经收走的队列建回来。
        let mut result = None;
        self.with_queue_left(|q| {
            if q.ime_window == u32::MAX {
                q.ime_window = made.unwrap_or(0);
                result = made;
            }
        });
        result
    }

    pub(super) fn ime_here(&self, input: Input) {
        let Input { hwnd, himc, .. } = input;
        if self.key_home() != (hwnd, None) || self.ime_context(hwnd) != Some(himc) || !self.owns(hwnd) {
            return;
        }
        let Some(ime) = self.default_ime_window(hwnd.into()) else { return };
        if self.ime_context(hwnd) != Some(himc) {
            return;
        }
        let Some(data) = self.with_own_queue(|q| q.composition.update(&input)) else { return };
        let saved = DATA.replace(Some((himc, data)));
        // Wine ntuser.h：WM_IME_INTERNAL、IME_INTERNAL_ACTIVATE，随后
        // IMN_WINE_SET_COMP_STRING 让 imm32 写入 hCompStr、按顺序发消息。
        // 0340 认 0x21，只绑上下文，不再发一遍 WM_IME_SETCONTEXT。老包走原接口。
        if self.send(ime, 0x287, 0x21, hwnd.into()) == Some(0) {
            self.send(ime, 0x287, 0x17, hwnd.into());
        }
        if self.ime_context(hwnd) == Some(himc) {
            self.send(ime, 0x282, 0x10, 0);
        }
        DATA.replace(saved);
    }

    pub(super) fn end_ime(&self, hwnd: u32) {
        if hwnd == 0 {
            return;
        }
        self.windows.with(hwnd.into(), |w| w.tsf_rect = None);
        // 0345：上字离开 Rust 队列以后仍可能在文本库等锁，焦点来回也要撤。
        let ime = self.with_own_queue(|q| q.ime_window);
        if ime != 0 && ime != u32::MAX {
            self.send(ime, 0x287, 0x22, hwnd.into());
        }
        let old = self.with_own_queue(|q| {
            q.clear_ime(hwnd);
            let (_, himc) = q.composition.owner.filter(|(h, _)| *h == hwnd)?;
            let bytes = q.composition.update(&Input { hwnd, himc, change: Change::Cancel })?;
            Some((q.ime_window, himc, bytes))
        });
        if let Some((ime, himc, bytes)) = old {
            crate::cocoa::edit::discard(hwnd);
            let saved = DATA.replace(Some((himc, bytes)));
            self.send(ime, 0x282, 0x10, 0);
            DATA.replace(saved);
        }
    }

    pub(super) fn notify_ime_status(&self, a: &Arguments) -> Status {
        let hwnd = a.u32(0);
        if self.owns(hwnd) {
            let h = self.window_context(hwnd.into());
            self.contexts().set_open(h, a.u32(1) != 0);
            super::edit::changed();
        }
        Status(0)
    }

    pub(super) fn ime_driver(&self, a: &Arguments) -> Status {
        let Some(at) = a.get(4).checked_add(16) else { return Status::INVALID_PARAMETER };
        let Some(himc) = self.memory.read_i64(a.get(4)).map(|v| v as u32) else { return Status::ACCESS_VIOLATION };
        if self.contexts().query(himc).map(|(_, t)| t) != Some(Self::thread_id()) {
            return Status::INVALID_PARAMETER;
        }
        // Wine「ime_driver_call_params」：wow64win 已经把四个指针拓宽。
        match a.u32(1) {
            0 => Status(0), // 物理键已经交给 NSTextInputContext，不再喂一次
            1 => DATA.with_borrow(|pending| {
                let Some((_, bytes)) = pending.as_ref().filter(|(h, _)| *h == himc) else {
                    return Status::INVALID_PARAMETER;
                };
                let Some(ptr) = self.memory.read_i64(at).map(|v| v as u64) else { return Status::ACCESS_VIOLATION };
                let mut size = [0; 4];
                if !self.memory.read(ptr, &mut size) {
                    return Status::ACCESS_VIOLATION;
                }
                if (u32::from_le_bytes(size) as usize) < bytes.len() {
                    if !self.memory.write(ptr, &bytes[..4]) {
                        return Status::ACCESS_VIOLATION;
                    }
                    return Status::BUFFER_TOO_SMALL;
                }
                if self.memory.write(ptr, bytes) {
                    Status::SUCCESS
                } else {
                    Status::ACCESS_VIOLATION
                }
            }),
            // 0340，文档「ImmNotifyIME」「ImmSetOpenStatus」。程序自己收掉时，
            // imm32 负责送结果和 END，主线程只撤标记，不能再发一次。
            4 | 6 => {
                let focus = self.input.of(Self::thread_id()).focus;
                if a.u32(1) == 6 {
                    self.contexts().set_open(himc, a.u32(2) != 0);
                    super::edit::changed();
                    if a.u32(2) != 0 {
                        return Status(0);
                    }
                }
                self.with_own_queue(|q| {
                    if q.composition.owner == Some((focus, himc)) {
                        q.composition = Default::default();
                    }
                });
                if focus != 0 && self.window_context(focus.into()) == himc {
                    crate::cocoa::edit::discard(focus);
                }
                Status(0)
            }
            5 => self.ime_position(a, himc),
            // 补丁 0342、ime.c 无参数。台子真正开始组字后由 IME 负责完成。
            7 => {
                let plain = crate::cocoa::headless() || crate::mac_layout::PLAIN.load(Ordering::Acquire);
                Status(u32::from(
                    plain && !self.with_own_queue(|q| q.composition.owner.is_some_and(|(_, h)| h == himc)),
                ))
            }
            _ => Status::NOT_IMPLEMENTED,
        }
    }

    // 0340：state 指向 CANDIDATEFORM（客户区），或 GetTextExt 的 RECT（屏幕）。
    fn ime_position(&self, a: &Arguments, himc: u32) -> Status {
        let hwnd = a.get(0);
        if !self.owns(hwnd as u32) || self.window_context(hwnd) != himc {
            return Status::INVALID_PARAMETER;
        }
        let Some(ptr) = self.memory.read_i64(a.get(4) + 8).map(|p| p as u64) else {
            return Status::ACCESS_VIOLATION;
        };
        let from = self.client_units(hwnd);
        let screen = a.u32(2) != 0;
        let mut data = [0; 32];
        if !self.memory.read(ptr, &mut data[..if screen { 16 } else { 32 }]) {
            return Status::ACCESS_VIOLATION;
        }
        let rect = if screen {
            // GetTextExt：折叠选区可以只有一条边。两边都没有才丢弃。
            rect_from(&data[..16])
                .filter(|r| r.right >= r.left && r.bottom >= r.top && (r.right > r.left || r.bottom > r.top))
                .map(|r| self.desktop_area_in(r, from))
        } else {
            let value = |i: usize| i32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
            let (x, y) = (value(8), value(12));
            match value(4) {
                0x40 => Some(Rect { left: x, top: y, right: x.saturating_add(1), bottom: y.saturating_add(1) }),
                0x80 => rect_from(&data[16..]).map(|r| Rect { left: x, right: x.saturating_add(1), ..r }),
                _ => None,
            }
        };
        self.windows.with(hwnd, |w| {
            let mapped = rect.map(|r| {
                let r = r.in_scale(from, w.scale());
                if screen {
                    base_nt::paint::offset(&r, w.client.left.saturating_neg(), w.client.top.saturating_neg())
                } else {
                    r
                }
            });
            if screen {
                w.tsf_rect = mapped;
            } else {
                w.candidate_rect = mapped;
            }
        });
        super::edit::changed();
        Status(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};

    // Window/thr_exit_moving：创建窗口的回调可重入，也可让线程退出。
    #[test]
    fn review_ime_detach() {
        let c = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        assert_eq!(c.build_ime(|| c.default_ime_window(0)), None);
        assert_eq!(c.with_own_queue(|q| q.ime_window), 0);
        c.build_ime(|| {
            c.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&0);
            None
        });
        assert!(c.queues.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty());
    }

    // DestroyWindow、Input Context：窗口没了，不能让共用同一个上下文的新窗口接着组字。
    #[test]
    fn review_forget_mark() {
        let mut q = base_nt::queue::Queue::default();
        q.composition.update(&Input { hwnd: 7, himc: 9, change: Change::Mark(vec![65], 1) });
        q.forget_window(7);
        assert_eq!(q.composition.owner, None);
    }
}
