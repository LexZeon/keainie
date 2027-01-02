// SPDX-License-Identifier: LGPL-2.1-or-later
//! 系统参数（ADR 0285）：`NtUserSystemParametersInfo`、`NtUserSystemParametersInfoForDpi`（user32 的 SystemParametersInfoW、
//! SystemParametersInfoForDpi 直接交过来，A 版 user32 自己转）。答什么在 [`base_nt::params`]；这里读程序给的 cbSize、
//! 写回结构、设错误码，看主程序 exe 头里的子系统版本。

use base_nt::params::{self, Answer, Context};

use super::*;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// SystemParametersInfoW(action, uiParam, pvParam, fWinIni)：答 TRUE、FALSE
    pub(super) fn system_parameters(&self, a: &Arguments) -> Status {
        let (action, at) = (a.get(0) as u32, a.get(2));
        // SystemParametersInfoW：给默认输入语言，不跟着单条线程的 ActivateKeyboardLayout 走。
        if action == params::SPI_GETDEFAULTINPUTLANG {
            return self.give_parameter(Answer::Write(self.default_layout().handle().to_le_bytes().to_vec()), at);
        }
        // 文档「SystemParametersInfoW」：设置用 uiParam，读回是 BOOL。只记在进程内，不动 Mac。
        const SPI_SETDRAGFULLWINDOWS: u32 = 0x25;
        const SPI_GETDRAGFULLWINDOWS: u32 = 0x26;
        if action == SPI_SETDRAGFULLWINDOWS {
            self.drag_full.store(a.get(1) as u32 != 0, Ordering::Relaxed);
            return Status(1);
        }
        if action == SPI_GETDRAGFULLWINDOWS {
            let full = u32::from(self.drag_full.load(Ordering::Relaxed));
            return self.give_parameter(Answer::Write(full.to_le_bytes().to_vec()), at);
        }
        if action == params::SPI_SETDOUBLECLICKTIME {
            self.double_click.store(params::double_click_time(a.get(1) as u32), Ordering::Relaxed);
            return Status(1);
        }
        // 前台锁的时间几个进程一份；能换前台的才设得了，新的数就是 pvParam（文档；two/fore.c 的 `time1`）
        if action == params::SPI_GETFOREGROUNDLOCKTIMEOUT {
            let now = self.input.desk().lock_timeout();
            return self.give_parameter(Answer::Write(now.to_le_bytes().to_vec()), at);
        }
        if action == params::SPI_SETFOREGROUNDLOCKTIMEOUT {
            if !self.may_take_front() {
                self.set_last_error(params::ERROR_INVALID_PARAMETER);
                return Status(0);
            }
            self.input.desk().set_lock_timeout(at as u32);
            return Status(1);
        }
        // 别的一个整数的设置：只记在进程内，不动 Mac 的设置，以后问到就答新的
        if let Some((question, value)) = params::set(action, a.get(1) as u32, at as u32) {
            self.changed_parameters.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(question, value);
            return Status(1);
        }
        let changed =
            self.changed_parameters.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&action).copied();
        if let Some(value) = changed {
            return self.give_parameter(Answer::Write(value.to_le_bytes().to_vec()), at);
        }
        // 文档「SystemParametersInfoW」的 SPI_SETWORKAREA：几个进程一份，要说一声的（SPIF_SENDCHANGE）告诉每扇顶层窗口
        if action == params::SPI_GETWORKAREA - 1 {
            let mut b = [0; 16];
            let Some(rect) = self.memory.read(at, &mut b).then(|| rect_from(&b)).flatten() else {
                self.set_last_error(params::ERROR_NOACCESS);
                return Status(0);
            };
            return Status(self.set_work_area(rect, a.get(3) & 2 != 0).into());
        }
        let size = self.parameter_size(action, at);
        let scale = self.caller_scale();
        let screen = if action == params::SPI_GETWORKAREA { self.room_screen() } else { self.screen_at(scale) };
        let empty = if action == params::SPI_GETHIGHCONTRAST { self.empty_string() } else { 0 };
        let cx = Context { folded: !base_nt::metrics::new_program(), work: screen.work, pointer: 8, empty };
        self.give_parameter(params::get_at(action, size, &cx, 96 * scale as u32), at)
    }

    /// SystemParametersInfoForDpi(action, uiParam, pvParam, fWinIni, dpi)
    pub(super) fn system_parameters_for_dpi(&self, a: &Arguments) -> Status {
        let (action, at) = (a.get(0) as u32, a.get(2));
        let size = self.parameter_size(action, at);
        self.give_parameter(params::get_for_dpi(action, size, a.get(4) as u32), at)
    }

    /// 带 cbSize 的结构：读程序给的结构头上那 4 个字节（读不到是 None）
    fn parameter_size(&self, action: u32, at: u64) -> Option<u32> {
        if !params::needs_size(action) || at == 0 {
            return None;
        }
        let mut b = [0u8; 4];
        self.memory.read(at, &mut b).then(|| u32::from_le_bytes(b))
    }

    /// 写回去、答 TRUE；写不了答 FALSE、ERROR_NOACCESS（真 Windows 的 Window/spi_misc：pvParam 是 NULL 时）
    fn give_parameter(&self, answer: Answer, at: u64) -> Status {
        match answer {
            Answer::Write(bytes) => {
                if at == 0 || !self.memory.write(at, &bytes) {
                    self.set_last_error(params::ERROR_NOACCESS);
                    return Status(0);
                }
                Status(1)
            }
            Answer::Fail(error) => {
                if let Some(code) = error {
                    self.set_last_error(code);
                }
                Status(0)
            }
        }
    }

    /// 程序内存里的一个空字符串（只放一次，放不下答 0）
    fn empty_string(&self) -> u64 {
        *self.empty_scheme.get_or_init(|| {
            self.space
                .allocate(0, base_nt::wow::zero_bits(), 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE)
                .map(|r| r.start)
                .unwrap_or(0)
        })
    }
}
