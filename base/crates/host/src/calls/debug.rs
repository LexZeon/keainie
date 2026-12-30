// SPDX-License-Identifier: LGPL-2.1-or-later
//! 调试别的程序的几个调用（文档「Debugging Functions」；规矩在 [`base_nt::debug`]，怎么和那边说话在 [`crate::debug`]）。
//!
//! 真 Windows 的答案是 tools/nt-answers/twenty/dbg.c、dbg2.c。没有公开文档的参数照 Wine 的 include/winternl.h（LGPL，只取接口）。

use super::*;
use base_nt::debug::{
    Debug, Given, Report, What, DEBUG_KILL_ON_CLOSE, DEBUG_PROCESS_ASSIGN, DEBUG_READ_EVENT, DEBUG_SET_INFORMATION,
    STATE_SIZE,
};
use base_nt::duplicate::PROCESS_ALL_ACCESS;
use base_nt::process::Process as _;
use base_nt::thread::THREAD_ALL_ACCESS;

/// 设调试对象的那一类：没了的时候挂着的进程跟不跟着结束（DebugObjectKillProcessOnExitInformation）
const KILL_ON_EXIT: u32 = 1;
/// 文档「Process Security and Access Rights」：调试要的 PROCESS_SUSPEND_RESUME（「DebugActiveProcess」）
const PROCESS_SUSPEND_RESUME: u32 = 0x800;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 放句柄的地方、权限、OBJECT_ATTRIBUTES、标志（只有第 0 位，`create flags 2`）
    pub(super) fn create_debug_object(&self, a: &Arguments) -> Status {
        let flags = a.get(3) as u32;
        if !self.memory.can_write(a.get(0), 8) {
            return Status::ACCESS_VIOLATION;
        }
        if flags & !DEBUG_KILL_ON_CLOSE != 0 {
            return Status::INVALID_PARAMETER;
        }
        let port = Object::Debug(Arc::new(Debug::new(flags & DEBUG_KILL_ON_CLOSE != 0)));
        self.put_new(a.get(0), a.get(1) as u32, a.get(2), port).unwrap_or_else(|status| status)
    }

    pub(super) fn debug_port(&self, handle: Handle, access: u32) -> Result<Arc<Debug>, Status> {
        match self.handles.get(handle)? {
            Opened { object: Object::Debug(_), access: has } if has & access == 0 => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Debug(port), .. } => Ok(port),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    /// 进程、调试对象（文档「DebugActiveProcess」）。自己调试自己不行（`attach self`）
    pub(super) fn debug_active_process(&self, a: &Arguments) -> Status {
        let attach = || {
            let process = process::which(&self.handles, a.handle(0), PROCESS_SUSPEND_RESUME)?;
            let port = self.debug_port(a.handle(1), DEBUG_PROCESS_ASSIGN)?;
            self.debug_process(&*process.ok_or(Status::ACCESS_DENIED)?, &port, true)
        };
        attach().err().unwrap_or(Status::SUCCESS)
    }

    /// 挂上：那边把已经有的说一遍，排进 `port`
    pub(super) fn debug_process(&self, process: &H::Process, port: &Arc<Debug>, inherit: bool) -> Result<(), Status> {
        self.elsewhere.get().ok_or(Status::NOT_IMPLEMENTED)?.debug(process, port, inherit)
    }

    /// 进程、调试对象（文档「DebugActiveProcessStop」）
    pub(super) fn remove_process_debug(&self, a: &Arguments) -> Status {
        let leave = || {
            let process = process::which(&self.handles, a.handle(0), PROCESS_SUSPEND_RESUME)?;
            let port = self.debug_port(a.handle(1), DEBUG_PROCESS_ASSIGN)?;
            if port.leave(process.ok_or(Status::ACCESS_DENIED)?.id()) {
                Ok(())
            } else {
                Err(Status::PORT_NOT_SET)
            }
        };
        leave().err().unwrap_or(Status::SUCCESS)
    }

    /// 调试对象、CLIENT_ID、答法（文档「ContinueDebugEvent」）
    pub(super) fn debug_continue(&self, a: &Arguments) -> Status {
        let go_on = || {
            let [process, thread] = self.words::<2>(a.get(1), 16)?;
            self.debug_port(a.handle(0), DEBUG_READ_EVENT)?.go_on(process as u32, thread, a.get(2) as u32)
        };
        go_on().err().unwrap_or(Status::SUCCESS)
    }

    /// 对象、哪一类、放在哪、多大、写了多少放在哪（文档「DebugSetProcessKillOnExit」经它设）
    pub(super) fn set_information_debug_object(&self, a: &Arguments) -> Status {
        let set = || {
            let port = self.debug_port(a.handle(0), DEBUG_SET_INFORMATION)?;
            if a.get(1) as u32 != KILL_ON_EXIT {
                return Err(Status::INVALID_PARAMETER);
            }
            if a.get(3) as u32 != 4 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let mut flags = [0u8; 4];
            if !self.memory.read(a.get(2), &mut flags) {
                return Err(Status::ACCESS_VIOLATION);
            }
            port.kill_on_close(u32::from_le_bytes(flags) & DEBUG_KILL_ON_CLOSE != 0);
            Ok(())
        };
        set().err().unwrap_or(Status::SUCCESS)
    }

    /// 对象、能不能被叫醒、放超时的地方、放事件的地方（文档「WaitForDebugEvent」；等不到 0x102）。
    /// 进程、线程、文件的句柄到取走时才开，在取的人的句柄表里
    pub(super) fn wait_for_debug_event(&self, a: &Arguments) -> Status {
        let wait = || {
            let (alertable, timeout_at, place) = (a.boolean(1), a.get(2), a.get(3));
            let port = self.debug_port(a.handle(0), DEBUG_READ_EVENT)?;
            let timeout = match timeout_at {
                0 => None,
                at => Some(self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)?),
            };
            if !self.memory.can_write(place, STATE_SIZE) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let until = timeout.map(|value| wait::left(value, now).map(|left| std::time::Instant::now() + left));
            let keys = Self::with_apcs(alertable, vec![wait::key_of(&*port)]);
            let mut waiting = wait::Waiting::default();
            let report = loop {
                let seen = wait::generation();
                let apc = Self::alerted(alertable)?;
                if let Some(report) = port.take() {
                    break report;
                }
                if until.is_some_and(|end| end.is_none_or(|at| std::time::Instant::now() >= at)) {
                    return Err(Status::TIMEOUT);
                }
                let _ = waiting.sleep(seen, wait::earlier(until.flatten(), apc), &keys, wait::Mode::Any);
            };
            let given = self.open_for(&report);
            self.memory.write(place, &report.state(given));
            Ok(())
        };
        wait().err().unwrap_or(Status::SUCCESS)
    }

    /// 这件事带着的句柄（文档「CREATE_PROCESS_DEBUG_INFO」这几个）。开不了的（那边正好没了）是 0
    fn open_for(&self, report: &Report) -> Given {
        let process = || self.open_with("NtOpenProcess", PROCESS_ALL_ACCESS, report.process.into(), 0);
        let thread = || self.open_with("NtOpenThread", THREAD_ALL_ACCESS, report.process.into(), report.thread);
        match &report.what {
            What::CreateProcess { file, .. } => {
                Given { process: process(), thread: thread(), file: self.open_image(file) }
            }
            What::CreateThread { .. } => Given { thread: thread(), ..Given::default() },
            What::LoadDll { file, .. } => Given { file: self.open_image(file), ..Given::default() },
            _ => Given::default(),
        }
    }

    /// 照号开进程、线程：放句柄的地方、权限、OBJECT_ATTRIBUTES、CLIENT_ID
    fn open_with(&self, name: &str, access: u32, process: u64, thread: u64) -> u64 {
        let attributes = [48u64, 0, 0, 0, 0, 0];
        let client = [process, thread];
        self.opened(name, |out| vec![out, access.into(), attributes.as_ptr() as u64, client.as_ptr() as u64])
    }

    /// 开映像的文件，只读（文档「LOAD_DLL_DEBUG_INFO」的 hFile）
    fn open_image(&self, file: &[u16]) -> u64 {
        /// GENERIC_READ 加 SYNCHRONIZE；同步、不是文件夹；三种共享都给
        const ACCESS: u64 = 0x8010_0000;
        const OPTIONS: u64 = 0x60;
        if file.is_empty() {
            return 0;
        }
        let size = file.len() as u64 * 2;
        let text = [size | size << 16, file.as_ptr() as u64];
        let attributes = [48u64, 0, text.as_ptr() as u64, 0x40, 0, 0];
        let mut said = [0u64; 2];
        let said = said.as_mut_ptr() as u64;
        self.opened("NtOpenFile", |out| vec![out, ACCESS, attributes.as_ptr() as u64, said, 7, OPTIONS])
    }

    /// 用平常的处理函数开，答句柄；没开成是 0
    fn opened(&self, name: &str, arguments: impl FnOnce(u64) -> Vec<u64>) -> u64 {
        let mut handle = 0u64;
        let mut values = arguments(&raw mut handle as u64);
        values.resize(16, 0);
        let Some(open) = Self::named(name) else { return 0 };
        // 安全：参数都在 `values` 里，指着的在叫它的人的栈上，活到调用结束
        match open(self, &unsafe { Arguments::new(values.as_ptr()) }) {
            Status::SUCCESS => handle,
            _ => 0,
        }
    }

    /// 有人在调试这个进程的话，说一声装上了映像
    pub(super) fn tell_loaded(&self, base: u64) {
        #[cfg(target_arch = "x86_64")]
        if crate::debug::is_on() {
            if let Ok(base_nt::space::Origin::File(path)) = self.space.origin_at(base) {
                crate::debug::loaded(base, self.nt_name(path.as_deref()));
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        let _ = base;
    }

    /// 映像的 NT 路径；没有盘符够得着的是空的
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn nt_name(&self, path: Option<&std::path::Path>) -> Vec<u16> {
        let name = path.and_then(|path| self.drives.windows_path(path));
        name.map_or(Vec::new(), |name| format!(r"\??\{name}").encode_utf16().collect())
    }
}

/// 有人在调试这个进程
pub(super) fn is_debugged() -> bool {
    #[cfg(target_arch = "x86_64")]
    return crate::debug::is_on();
    #[cfg(not(target_arch = "x86_64"))]
    false
}
