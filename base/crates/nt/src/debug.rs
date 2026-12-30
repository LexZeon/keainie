// SPDX-License-Identifier: LGPL-2.1-or-later
//! 调试对象（文档「Debugging Functions」「Debugging Events」；规矩问的真 Windows：tools/nt-answers/twenty/dbg.c、dbg2.c）：
//! 被调试的进程里出了事，整个进程停下，排进这里；调试器一件件取走，说了接着跑（ContinueDebugEvent）那边才动。
//!
//! 一个 Windows 进程就是一个 Mac 进程，被调试的那边在别处：怎么跟它说话是宿主的事（[`Debuggee`]）。
//! 交给程序的那一块照借来的 ntdll 的 `DbgUiConvertStateChangeStructure` 认的摆（Wine 的 include/winternl.h）。

use crate::exception::RECORD_SIZE;
use crate::Status;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 调试对象的权限（Wine 的 include/winternl.h）：取事件、挂上和放开、改设置
pub const DEBUG_READ_EVENT: u32 = 1;
pub const DEBUG_PROCESS_ASSIGN: u32 = 2;
pub const DEBUG_SET_INFORMATION: u32 = 4;
pub const DEBUG_ALL_ACCESS: u32 = 0x1F_000F;
/// 建的时候说的：对象没了，挂着的进程跟着结束（文档「DebugSetProcessKillOnExit」）
pub const DEBUG_KILL_ON_CLOSE: u32 = 1;

/// 文档「ContinueDebugEvent」的几种答法（ntstatus.h）
pub const DBG_EXCEPTION_HANDLED: u32 = 0x0001_0001;
pub const DBG_CONTINUE: u32 = 0x0001_0002;
pub const DBG_EXCEPTION_NOT_HANDLED: u32 = 0x8001_0001;

/// 交给程序的那一块（`DBGUI_WAIT_STATE_CHANGE`）多大
pub const STATE_SIZE: usize = 0xb8;

/// 挂着的一个进程，宿主那边怎么找它
pub trait Debuggee: Send + Sync {
    /// 第 `ticket` 件放开，`status` 是调试器的答法
    fn go_on(&self, ticket: u64, status: u32);
    /// 对象没了它跟不跟着结束
    fn kill_on_close(&self, on: bool);
    /// 不调试它了：停着的都放开
    fn leave(&self);
}

/// 出了什么事。`file` 是映像的 NT 路径，说不出来是空的
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// 异常；`first` 是第一次机会
    Exception {
        record: Box<[u8; RECORD_SIZE]>,
        first: bool,
    },
    CreateThread {
        start: u64,
    },
    CreateProcess {
        file: Vec<u16>,
        base: u64,
        start: u64,
    },
    ExitThread(u32),
    ExitProcess(u32),
    /// `name` 是那边哪一格放着指向名字的指针（文档「LOAD_DLL_DEBUG_INFO」的 lpImageName）
    LoadDll {
        file: Vec<u16>,
        base: u64,
        name: u64,
    },
    UnloadDll(u64),
}

/// 一件事：哪个进程的哪条线程，放开它时说的号
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub process: u32,
    pub thread: u64,
    pub ticket: u64,
    pub what: What,
}

/// 取走时要给程序的句柄
#[derive(Debug, Clone, Copy, Default)]
pub struct Given {
    pub process: u64,
    pub thread: u64,
    pub file: u64,
}

impl Report {
    /// 摆成 `DBGUI_WAIT_STATE_CHANGE`
    pub fn state(&self, given: Given) -> [u8; STATE_SIZE] {
        let mut out = [0u8; STATE_SIZE];
        let mut put = |at: usize, bytes: &[u8]| out[at..at + bytes.len()].copy_from_slice(bytes);
        let kind: u32 = match &self.what {
            What::CreateThread { start } => {
                put(24, &given.thread.to_le_bytes());
                put(40, &start.to_le_bytes());
                2
            }
            What::CreateProcess { base, start, .. } => {
                put(24, &given.process.to_le_bytes());
                put(32, &given.thread.to_le_bytes());
                put(48, &given.file.to_le_bytes());
                put(56, &base.to_le_bytes());
                put(80, &start.to_le_bytes());
                3
            }
            What::ExitThread(code) => {
                put(24, &code.to_le_bytes());
                4
            }
            What::ExitProcess(code) => {
                put(24, &code.to_le_bytes());
                5
            }
            What::Exception { record, first } => {
                put(24, &record[..]);
                put(24 + RECORD_SIZE, &u32::from(*first).to_le_bytes());
                match Status(u32::from_le_bytes(record[..4].try_into().expect("四个字节"))) {
                    Status::BREAKPOINT => 7,
                    Status::SINGLE_STEP => 8,
                    _ => 6,
                }
            }
            What::LoadDll { base, name, .. } => {
                put(24, &given.file.to_le_bytes());
                put(32, &base.to_le_bytes());
                put(48, &name.to_le_bytes());
                9
            }
            What::UnloadDll(base) => {
                put(24, &base.to_le_bytes());
                10
            }
        };
        put(0, &kind.to_le_bytes());
        put(8, &u64::from(self.process).to_le_bytes());
        put(16, &self.thread.to_le_bytes());
        out
    }
}

struct One {
    process: u32,
    line: Arc<dyn Debuggee>,
    /// 取走了、还没说接着跑的：线程、号、是不是进程结束
    told: Option<(u64, u64, bool)>,
}

#[derive(Default)]
struct Inner {
    /// 挂着的进程
    processes: Vec<One>,
    /// 还没取走的，来的先后
    waiting: VecDeque<Report>,
    kill: bool,
}

/// 一个调试对象
#[derive(Default)]
pub struct Debug {
    inner: Mutex<Inner>,
    pub(crate) security: crate::security::Secured,
}

impl std::fmt::Debug for Debug {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Debug")
    }
}

impl Inner {
    /// 头一件取得到的：那个进程没有正停着等答的（一个进程一回只交一件，文档「Debugging Events」：答了以前整个进程都停着）
    fn first(&self) -> Option<usize> {
        self.waiting.iter().position(|report| self.of(report.process).is_none_or(|one| one.told.is_none()))
    }
    fn of(&self, process: u32) -> Option<&One> {
        self.processes.iter().find(|one| one.process == process)
    }
}

impl Debug {
    pub fn new(kill: bool) -> Debug {
        Debug { inner: Mutex::new(Inner { kill, ..Inner::default() }), ..Debug::default() }
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// 挂上了一个进程
    pub fn attach(&self, process: u32, line: Arc<dyn Debuggee>) {
        self.lock().processes.push(One { process, line, told: None });
    }
    /// `process` 还挂着
    pub fn has(&self, process: u32) -> bool {
        self.lock().of(process).is_some()
    }
    pub fn kills(&self) -> bool {
        self.lock().kill
    }
    pub fn kill_on_close(&self, on: bool) {
        let lines: Vec<_> = {
            let mut inner = self.lock();
            inner.kill = on;
            inner.processes.iter().map(|one| one.line.clone()).collect()
        };
        lines.iter().for_each(|line| line.kill_on_close(on));
    }
    /// 那边来了一件。已经放开了的，放开时还在路上，不要
    pub fn push(&self, report: Report) {
        let mut inner = self.lock();
        if inner.of(report.process).is_none() {
            return;
        }
        inner.waiting.push_back(report);
        drop(inner);
        crate::wait::changed_at(crate::wait::key_of(self));
    }
    /// 等它等得到不：有还没说接着跑的就是，取走了的也算（dbg2.c 的 `object while stopped`）
    pub fn is_set(&self) -> bool {
        let inner = self.lock();
        !inner.waiting.is_empty() || inner.processes.iter().any(|one| one.told.is_some())
    }
    /// 取一件；没有是 None
    pub fn take(&self) -> Option<Report> {
        let mut inner = self.lock();
        let which = inner.first()?;
        let report = inner.waiting.remove(which)?;
        if let Some(one) = inner.processes.iter_mut().find(|one| one.process == report.process) {
            one.told = Some((report.thread, report.ticket, matches!(report.what, What::ExitProcess(_))));
        }
        Some(report)
    }
    /// 文档「ContinueDebugEvent」：只能是正停着等答的那一件（dbg2.c 的 `order:`）
    pub fn go_on(&self, process: u32, thread: u64, status: u32) -> Result<(), Status> {
        if ![DBG_CONTINUE, DBG_EXCEPTION_HANDLED, DBG_EXCEPTION_NOT_HANDLED].contains(&status) {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut inner = self.lock();
        let which = inner
            .processes
            .iter()
            .position(|one| one.process == process && one.told.is_some_and(|(whose, _, _)| whose == thread));
        let which = which.ok_or(Status::INVALID_PARAMETER)?;
        let line = inner.processes[which].line.clone();
        let Some((_, ticket, over)) = inner.processes[which].told.take() else { return Err(Status::INVALID_PARAMETER) };
        if over {
            inner.processes.remove(which);
        }
        let more = inner.first().is_some();
        drop(inner);
        line.go_on(ticket, status);
        if more {
            crate::wait::changed_at(crate::wait::key_of(self));
        }
        Ok(())
    }
    /// 不调试 `process` 了（文档「DebugActiveProcessStop」）：没取走的不要了，停着的放开。没挂着的答 false
    pub fn leave(&self, process: u32) -> bool {
        let mut inner = self.lock();
        let Some(which) = inner.processes.iter().position(|one| one.process == process) else { return false };
        let one = inner.processes.remove(which);
        inner.waiting.retain(|report| report.process != process);
        drop(inner);
        one.line.leave();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct There(Mutex<Vec<(u64, u32)>>);
    impl Debuggee for There {
        fn go_on(&self, ticket: u64, status: u32) {
            self.0.lock().unwrap().push((ticket, status));
        }
        fn kill_on_close(&self, on: bool) {
            self.0.lock().unwrap().push((0, on.into()));
        }
        fn leave(&self) {
            self.0.lock().unwrap().push((0, 7));
        }
    }

    fn report(process: u32, ticket: u64, what: What) -> Report {
        Report { process, thread: u64::from(process) + 1, ticket, what }
    }

    /// 一个进程一回只交一件，答了才有下一件；别的进程的不用等它。没停着的、认错线程的、不认得的答法都不行
    #[test]
    fn one_event_at_a_time_for_each_process() {
        let port = Debug::new(true);
        let (a, b) = (Arc::new(There::default()), Arc::new(There::default()));
        port.attach(4, a.clone());
        port.attach(8, b.clone());
        assert!(!port.is_set() && port.take().is_none());
        for one in
            [report(4, 1, What::ExitThread(1)), report(4, 2, What::UnloadDll(2)), report(8, 1, What::ExitProcess(3))]
        {
            port.push(one);
        }
        assert_eq!(port.take().unwrap().ticket, 1);
        assert_eq!(port.take().unwrap().process, 8, "4 号还停着，轮到 8 号");
        assert!(port.is_set() && port.take().is_none(), "都停着：等得到，取不到");
        for (process, thread, status) in [(4, 6, DBG_CONTINUE), (12, 5, DBG_CONTINUE), (4, 5, 5)] {
            assert_eq!(port.go_on(process, thread, status), Err(Status::INVALID_PARAMETER));
        }
        assert_eq!(port.go_on(4, 5, DBG_EXCEPTION_NOT_HANDLED), Ok(()));
        assert_eq!(port.go_on(4, 5, DBG_CONTINUE), Err(Status::INVALID_PARAMETER), "答过了");
        assert_eq!(*a.0.lock().unwrap(), [(1, DBG_EXCEPTION_NOT_HANDLED)]);
        assert_eq!(port.take().unwrap().ticket, 2);
        assert_eq!(port.go_on(8, 9, DBG_CONTINUE), Ok(()));
        assert!(!port.leave(8), "结束了的已经不算挂着");
        assert!(port.leave(4) && !port.leave(4));
        assert_eq!(a.0.lock().unwrap().last(), Some(&(0, 7)));
        port.push(report(4, 3, What::ExitThread(0)));
        assert!(!port.is_set() && port.take().is_none(), "放开以后才到的不要");
    }

    /// 异常记录原样放在第 24 个字节起，后面是第几次机会；断点、单步有自己的种类
    #[test]
    fn the_state_is_laid_out_the_way_ntdll_reads_it() {
        let mut record = Box::new([0u8; RECORD_SIZE]);
        record[..4].copy_from_slice(&Status::BREAKPOINT.0.to_le_bytes());
        record[0x97] = 9;
        let state = report(4, 1, What::Exception { record, first: true }).state(Given::default());
        assert_eq!((state[0], state[8], state[16], state[24], state[24 + 0x97], state[0xb0]), (7, 4, 5, 3, 9, 1));
        let given = Given { process: 1, thread: 2, file: 3 };
        let state = report(4, 1, What::CreateProcess { file: Vec::new(), base: 5, start: 6 }).state(given);
        assert_eq!((state[0], state[24], state[32], state[48], state[56], state[80]), (3, 1, 2, 3, 5, 6));
    }
}
