// SPDX-License-Identifier: LGPL-2.1-or-later
//! 输入法上下文的窗口调用（文档「Input Method Manager」）：哪个窗口用哪个上下文在 [`base_nt::imc`]，上下文里的东西归借来的 imm32
//! （接口照 Wine 的 `include/ntuser.h`，只当对接线索）。Mac 的输入法还没接进来，这里只管程序怎么关联、怎么关。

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
        let done = self.contexts().destroy(a.get(0) as u32);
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
            Some(true) if self.input.of(thread).focus == window => Status(AICR_FOCUS_CHANGED),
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
            // 输入法的窗口还没有：Mac 的输入法接进来时一起做
            self.not_done("NtUserQueryWindow", class, Some("默认的输入法窗口"));
            return Status(0);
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
