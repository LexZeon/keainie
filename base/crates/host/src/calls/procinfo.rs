// SPDX-License-Identifier: LGPL-2.1-or-later
//! 里程碑 M1（7-Zip、Python 命令行）撞上的进程、线程、令牌、系统信息一批（手册轮次账 v5-3）。
//! 答什么照真 Windows 的答案（tools/nt-answers/q_procinfo.h，64 位）；接口参照的文档写在各个函数上。

use super::*;
use crate::times;
use base_nt::thread::Thread;
use base_nt::topology::{self, Level, Topology};
use std::sync::atomic::{AtomicBool, AtomicU32};

/// 查进程的几类（文档「NtQueryInformationProcess」；4、12、37 的编号参照 Wine 的 include/winternl.h）
const PROCESS_TIMES: u32 = 4;
const PROCESS_DEBUG_PORT: u32 = 7;
const PROCESS_DEFAULT_HARD_ERROR_MODE: u32 = 12;
/// 在哪个会话里（文档「ProcessIdToSessionId」经它问）：整个环境是一个会话，和自己的 PEB 里写的一样
const PROCESS_SESSION_INFORMATION: u32 = 24;
/// Wine 自己的类（include/winternl.h 的 ProcessWineMakeProcessSystem）：借来的 services.exe 和 sechost.dll 用
const PROCESS_WINE_MAKE_PROCESS_SYSTEM: u32 = 1000;
const PROCESS_WOW64_INFORMATION: u32 = 26;
const PROCESS_IMAGE_INFORMATION: u32 = 37;
const PROCESS_CYCLE_TIME: u32 = 38;
/// 给线程、纤程的栈留地址（编号和摆法参照 Wine 的 ProcessThreadStackAllocation、PROCESS_STACK_ALLOCATION_INFORMATION：
/// 留多大、高位要几个 0、写回留在哪，各 8 字节）。借来的 ntdll 的 RtlCreateUserStack 用它，CreateFiber 就靠这个
const PROCESS_THREAD_STACK_ALLOCATION: u32 = 41;
/// 进程换一个令牌（编号和摆法参照 Wine 的 ProcessAccessToken、PROCESS_ACCESS_TOKEN：令牌、主线程两个句柄）
const PROCESS_ACCESS_TOKEN: u32 = 9;
/// 查、设线程的两类（文档「GetThreadTimes」「SetThreadDescription」；编号参照 Wine 的 ThreadTimes、ThreadNameInformation）
const THREAD_TIMES: u32 = 1;
/// 冒充谁（ntddk.h 的 ThreadImpersonationToken，文档「SetThreadToken」用它）
const THREAD_IMPERSONATION_TOKEN: u32 = 5;
/// 把每条线程里一个 TLS 槽清零（参照 Wine 的 ThreadZeroTlsCell，TlsFree 用它）
const THREAD_ZERO_TLS_CELL: u32 = 10;
/// 文档「TEB structure」（winternl.h）里 64 位的 TlsSlots（64 个指针）和 TlsExpansionSlots（指着另外 1024 个）在哪
const TEB_TLS_SLOTS: u64 = 0x1480;
const TEB_TLS_EXPANSION_SLOTS: u64 = 0x1780;
/// 文档「Thread Local Storage」：TLS_MINIMUM_AVAILABLE 是 64，加上扩展的 1024 个
const TLS_SLOTS: u32 = 64;
const TLS_EXPANSION_SLOTS: u32 = 1024;
const THREAD_NAME_INFORMATION: u32 = 38;
/// 32 位程序的线程 32 位那边的寄存器（文档「Wow64GetThreadContext」「Wow64SetThreadContext」用它，编号参照 Wine 的 ThreadWow64Context）
const THREAD_WOW64_CONTEXT: u32 = 29;
/// 文档「Process Security and Access Rights」
const PROCESS_SET_INFORMATION: u32 = 0x200;
/// 文档「Thread Security and Access Rights」
const THREAD_SET_LIMITED_INFORMATION: u32 = 0x400;
/// 查系统信息 Ex 的第 107 类（文档「GetLogicalProcessorInformationEx」用它，编号参照 Wine 的
/// SystemLogicalProcessorInformationEx）
const SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION: u32 = 107;
/// UNICODE_STRING 在 64 位里多大（长度、最大长度、4 字节空、指针）
const UNICODE_STRING_SIZE: u64 = 16;
/// 真 Windows 的类号到一百多为止；比这大的当真没有这一类答 C0000003（/unknown_class 问的 0x7777），
/// 小的还没做答 C0000002，底座会说出来（`missing.py` 收）
const NO_SUCH_CLASS_FROM: u32 = 0x200;

/// 这个进程「出错时弹不弹框」（第 12 类，`SetErrorMode` 用它）：真 Windows 起来时跟着父进程，0 或 8000（/hard_error_mode 两遍不一样）；
/// 从 Mac 直接开的从 0 起。存什么读回什么（/hard_error_mode_all 存 ffffffff 读回 ffffffff）
static HARD_ERROR_MODE: AtomicU32 = AtomicU32::new(0);
/// 是不是从 Mac 直接开的，不是别的 Windows 程序开的
static FIRST: AtomicBool = AtomicBool::new(true);

/// 子进程起来时：父进程给的（dllerror.c 的 inherit）
#[cfg(target_arch = "x86_64")]
pub(crate) fn start_with_errors(mode: u32) {
    FIRST.store(false, Ordering::Relaxed);
    HARD_ERROR_MODE.store(mode, Ordering::Relaxed);
}
pub(super) fn errors() -> u32 {
    HARD_ERROR_MODE.load(Ordering::Relaxed)
}
pub(super) fn is_first() -> bool {
    FIRST.load(Ordering::Relaxed)
}

/// 真 Windows joblimits.c 的 before、die 和 jobcpu.c 的「原来就在」：批处理宿主
/// 让首进程在作业里启动，已设 SEM_NOGPFAULTERRORBOX。普通启动不强加这两项。
#[cfg(target_arch = "x86_64")]
pub(crate) fn batch_start() -> Result<(), Status> {
    let outer = base_nt::job::Held::<crate::run::MacProcess>::new();
    outer.job.assign(Arc::new(crate::run::MacProcess::This))?;
    HARD_ERROR_MODE.fetch_or(2, Ordering::Relaxed);
    Ok(())
}

pub(super) fn unknown_class(class: u32) -> Status {
    if class >= NO_SUCH_CLASS_FROM {
        Status::INVALID_INFO_CLASS
    } else {
        Status::NOT_IMPLEMENTED
    }
}

/// 64 位栈顶那一块：4 个字节的头（低 16 位是标志），后面是 32 位那边的现场
type NarrowArea = [u8; 4 + base_nt::wow::CONTEXT_SIZE];

/// 照 `given` 换那一块里的，答要换成的浮点（[`base_nt::wow::take`]）
fn take_narrow(given: &[u8; base_nt::wow::CONTEXT_SIZE], whole: &mut NarrowArea) -> Option<[u8; 512]> {
    let (head, now) = whole.split_at_mut(4);
    let mut flags = u16::from_le_bytes([head[0], head[1]]);
    let float = base_nt::wow::take(given, now.try_into().expect("一样大"), &mut flags);
    head[..2].copy_from_slice(&flags.to_le_bytes());
    float
}

/// 把 32 位那边这时的 `now` 交给程序：要哪几组写哪几组，停在哪也答（[`base_nt::context::answered_flags`]）
fn give_narrow(
    thread: &Thread,
    given: &mut [u8; base_nt::wow::CONTEXT_SIZE],
    now: &mut [u8; base_nt::wow::CONTEXT_SIZE],
    selectors: base_nt::wow::Selectors,
    at: base_nt::context::Where,
) {
    let asked = u32::from_le_bytes(given[..4].try_into().expect("四个字节"));
    base_nt::wow::put_debug(now, thread.debug());
    base_nt::wow::give(given, now, selectors);
    given[..4].copy_from_slice(&base_nt::context::answered_flags(asked, base_nt::wow::I386, at).to_le_bytes());
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 查进程的这几类（`query_process` 先问这里，不是这几类答 None）。都要正好那么长，不对答 C0000004、不写实际多大
    /// （/times_short、/times_long、/debug_port_short、/wow64_long、/image_short）；实际多大可以不要（/times_null_return）。
    pub(super) fn query_process_more(&self, a: &Arguments) -> Option<Status> {
        let class = a.get(1) as u32;
        // 别的进程（PT/…，tools/nt-answers/chromium/ptimes.c）；句柄不对的下面 `give` 里答
        let other = process::which(&self.handles, a.handle(0), info::QUERY_PROCESS).ok().flatten();
        let bytes: Vec<u8> = match class {
            PROCESS_TIMES if other.is_some() => {
                use base_nt::process::Process as _;
                let Some(t) = other.and_then(|other| other.times()) else { return Some(Status::NOT_IMPLEMENTED) };
                times::bytes(t.created, t.exited, (t.kernel, t.user)).to_vec()
            }
            // 周期数（文档「QueryProcessCycleTime」）照处理器时间算：已经结束的，进程对象还在就照样查得到（PG/gone_cycles）
            PROCESS_CYCLE_TIME if other.is_some() => {
                use base_nt::process::Process as _;
                let Some(t) = other.and_then(|other| other.times()) else { return Some(Status::NOT_IMPLEMENTED) };
                let spent = times::cycles((t.kernel + t.user) * 100).to_le_bytes();
                [spent, spent].concat()
            }
            PROCESS_DEFAULT_HARD_ERROR_MODE | PROCESS_IMAGE_INFORMATION if other.is_some() => {
                return Some(Status::NOT_IMPLEMENTED)
            }
            PROCESS_TIMES => times::bytes(times::process_started(), 0, times::process_cpu()).to_vec(),
            // 32 位程序答它的 32 位 PEB 在哪，64 位的答 0（/wow64；文档「IsWow64Process」经它问）
            PROCESS_WOW64_INFORMATION
                if other.as_deref().is_some_and(|other| self.machine_of(other) == base_pe::MACHINE_I386) =>
            {
                use base_nt::process::Process as _;
                (other.as_deref().map_or(0, |other| other.peb()) + base_nt::wow::PEB_AFTER).to_le_bytes().to_vec()
            }
            PROCESS_WOW64_INFORMATION if other.is_none() && base_nt::wow::is_on() => {
                (self.this_process().peb + base_nt::wow::PEB_AFTER).to_le_bytes().to_vec()
            }
            // 没人调试答 0（/debug_port），有人是全 1（twenty/dbg2.c 的 `look`）。别的进程的问它自己，已经结束的没有
            PROCESS_DEBUG_PORT
                if other.as_deref().is_some_and(|other| base_nt::process::Process::exit_code(other).is_none()) =>
            {
                return Some(Status::NOT_IMPLEMENTED)
            }
            PROCESS_DEBUG_PORT if other.is_none() && super::debug::is_debugged() => u64::MAX.to_le_bytes().to_vec(),
            PROCESS_DEBUG_PORT | PROCESS_WOW64_INFORMATION => 0u64.to_le_bytes().to_vec(),
            PROCESS_SESSION_INFORMATION => base_nt::names::SESSION.to_le_bytes().to_vec(),
            PROCESS_DEFAULT_HARD_ERROR_MODE => HARD_ERROR_MODE.load(Ordering::Relaxed).to_le_bytes().to_vec(),
            PROCESS_IMAGE_INFORMATION => match self.main_image_information() {
                Ok(bytes) => bytes,
                Err(status) => return Some(status),
            },
            _ => return None,
        };
        let answer = info::Answer {
            size: bytes.len(),
            fields: bytes.chunks(8).enumerate().map(|(i, c)| (i * 8, chunk(c), c.len())).collect(),
            need_when_wrong: false,
        };
        let give = || {
            // 是不是 32 位的：都不是，别的进程、已经结束的也答得出（tools/nt-answers/firefox/xmem.c 的 `wow64`、`gone_wow64`）
            if class == PROCESS_WOW64_INFORMATION {
                process::which(&self.handles, a.handle(0), info::QUERY_PROCESS)?;
            } else {
                info::check_process(&self.handles, a.handle(0))?;
            }
            self.give(a.get(2), a.get(3) & 0xffff_ffff, a.get(4), &answer)
        };
        Some(give().err().unwrap_or(Status::SUCCESS))
    }

    /// 主 exe 的映像信息（和 NtQuerySection 的映像信息一样排，入口是装进来以后的地址，真 Windows 的 /image_entry 是 loaded）。
    /// 主 exe 在哪看 PEB 的 ImageBaseAddress
    fn main_image_information(&self) -> Result<Vec<u8>, Status> {
        let peb = self.this_process().peb;
        let home = self.memory.read_i64(peb + 0x10).ok_or(Status::UNSUCCESSFUL)? as u64;
        let image = self.space.image_at(home).ok_or(Status::UNSUCCESSFUL)?;
        Ok(image.information(home).to_vec())
    }

    /// 文档「NtSetInformationProcess」（ZwSetInformationProcess）的 4 个参数：进程、设什么、从哪、多大。先只做第 12 类：
    /// 正好 4 个字节（/hard_error_mode_long、/hard_error_mode_short 答 C0000004），读不了 C0000005（/hard_error_mode_null）
    pub(super) fn set_process(&self, a: &Arguments) -> Status {
        let class = a.get(1) as u32;
        if class == PROCESS_THREAD_STACK_ALLOCATION {
            return self.reserve_stack(a).err().unwrap_or(Status::SUCCESS);
        }
        if class == PROCESS_ACCESS_TOKEN {
            return self.change_token(a).err().unwrap_or(Status::SUCCESS);
        }
        if class == PROCESS_WINE_MAKE_PROCESS_SYSTEM {
            return self.step_back(a).err().unwrap_or(Status::SUCCESS);
        }
        if let Some(status) = self.tune_process(a) {
            return status;
        }
        let set = || {
            if class != PROCESS_DEFAULT_HARD_ERROR_MODE {
                return Err(unknown_class(class));
            }
            if a.get(3) & 0xffff_ffff != 4 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let mut value = [0; 4];
            if !self.memory.read(a.get(2), &mut value) {
                return Err(Status::ACCESS_VIOLATION);
            }
            base_nt::process::check_is_this(&self.handles, a.handle(0), PROCESS_SET_INFORMATION)?;
            HARD_ERROR_MODE.store(u32::from_le_bytes(value), Ordering::Relaxed);
            Ok(())
        };
        set().err().unwrap_or(Status::SUCCESS)
    }

    /// 进程换令牌：换的人要有 SeAssignPrimaryTokenPrivilege（文档「Privilege Constants」），底座的用户没有，都答 C0000061。
    /// 清单里要管理员的在开门以前就换好了（`run_in_ntdll`）
    fn change_token(&self, a: &Arguments) -> Result<(), Status> {
        use base_nt::token;
        if a.get(3) & 0xffff_ffff != 16 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let given = self.memory.read_i64(a.get(2)).ok_or(Status::ACCESS_VIOLATION)?;
        base_nt::process::check_is_this(&self.handles, a.handle(0), PROCESS_SET_INFORMATION)?;
        token::find_real(&self.handles, &self.token, given, token::TOKEN_ASSIGN_PRIMARY)?;
        Err(Status::PRIVILEGE_NOT_HELD)
    }

    /// 这个进程是后台的（服务管理器、服务）：给一个事件，平常的程序都走了就触发（[`crate::services`]）。
    /// 几个进程共用的表打不开时不知道还有谁在，答 C00000BB：服务管理器自己就退了，不会一直留着
    fn step_back(&self, a: &Arguments) -> Result<(), Status> {
        const SYNCHRONIZE: u32 = 0x10_0000;
        if a.get(3) & 0xffff_ffff != 8 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        if !self.memory.can_write(a.get(2), 8) {
            return Err(Status::ACCESS_VIOLATION);
        }
        base_nt::process::check_is_this(&self.handles, a.handle(0), PROCESS_SET_INFORMATION)?;
        let shared = crate::shared::shared().ok_or(Status::NOT_SUPPORTED)?;
        let event = Arc::new(base_nt::Event::new(false, false));
        let alone = Arc::clone(&event);
        crate::services::step_back(shared, move || {
            alone.set();
            base_nt::wait::changed();
        })
        .map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
        self.place.keeps_services();
        let handle = self.handles.insert(Object::Event(event), SYNCHRONIZE);
        self.memory.write(a.get(2), &handle.to_le_bytes());
        Ok(())
    }

    /// 只留地址，提交哪几页由调的人自己来。长度不对 C0000004、读写不了 C0000005
    fn reserve_stack(&self, a: &Arguments) -> Result<(), Status> {
        const MEM_RESERVE: u32 = 0x2000;
        const PAGE_READWRITE: u32 = 4;
        if a.get(3) & 0xffff_ffff != 24 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let at = a.get(2);
        let (Some(size), Some(zero_bits)) = (self.memory.read_i64(at), self.memory.read_i64(at + 8)) else {
            return Err(Status::ACCESS_VIOLATION);
        };
        if !self.memory.can_write(at + 16, 8) {
            return Err(Status::ACCESS_VIOLATION);
        }
        base_nt::process::check_is_this(&self.handles, a.handle(0), PROCESS_SET_INFORMATION)?;
        let range = self.space.allocate(0, zero_bits as u64, size as u64, MEM_RESERVE, PAGE_READWRITE)?;
        self.memory.write(at + 16, &range.start.to_le_bytes());
        Ok(())
    }

    /// 查线程的这两类（`query_thread` 先问这里，不是这两类答 None）
    pub(super) fn query_thread_more(&self, a: &Arguments) -> Option<Status> {
        let class = a.get(1) as u32;
        if class == THREAD_WOW64_CONTEXT {
            return Some(self.narrow_context(a, false));
        }
        if let Some(status) = self.query_thread_tuning(a) {
            return Some(status);
        }
        let (buffer, length, need_at) = (a.get(2), a.get(3) & 0xffff_ffff, a.get(4));
        let query = || -> Result<(), Status> {
            let thread = base_nt::thread::target(
                &self.handles,
                a.handle(0),
                base_nt::thread::THREAD_QUERY_LIMITED_INFORMATION | base_nt::thread::THREAD_QUERY_INFORMATION,
            )?;
            match class {
                // 正好 32 字节（/times_short 答 C0000004）
                THREAD_TIMES => {
                    let cpu = if a.handle(0) == base_nt::handles::CURRENT_THREAD {
                        times::thread_cpu(times::this_mac_thread())
                    } else {
                        times::thread_cpu(thread.host())
                    };
                    let bytes = times::bytes(thread.created(), 0, cpu);
                    let answer = info::Answer {
                        size: 32,
                        fields: bytes.chunks(8).enumerate().map(|(i, c)| (i * 8, chunk(c), 8)).collect(),
                        need_when_wrong: false,
                    };
                    self.give(buffer, length, need_at, &answer)
                }
                // UNICODE_STRING 后面紧跟着名字，最大长度就是长度（/name 的 max=14）；放不下答 C0000023 并写要多大
                // （/name_room_for_head_only、/name_short 都写 1e）
                _ => {
                    let name: Vec<u8> = thread.name().iter().flat_map(|u| u.to_le_bytes()).collect();
                    let need = UNICODE_STRING_SIZE + name.len() as u64;
                    if need_at != 0 && !self.memory.write(need_at, &(need as u32).to_le_bytes()) {
                        return Err(Status::ACCESS_VIOLATION);
                    }
                    if length < need {
                        return Err(Status::BUFFER_TOO_SMALL);
                    }
                    let mut out = Vec::with_capacity(need as usize);
                    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
                    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
                    out.extend_from_slice(&[0; 4]);
                    out.extend_from_slice(&(buffer + UNICODE_STRING_SIZE).to_le_bytes());
                    out.extend_from_slice(&name);
                    if !self.memory.write(buffer, &out) {
                        return Err(Status::ACCESS_VIOLATION);
                    }
                    Ok(())
                }
            }
        };
        match class {
            THREAD_TIMES | THREAD_NAME_INFORMATION => Some(query().err().unwrap_or(Status::SUCCESS)),
            _ => None,
        }
    }

    /// 交出、换掉 32 位那边的寄存器：停在系统调用里的，都在 64 位栈顶那一块里（[`base_nt::wow::give`]、[`base_nt::wow::take`]）；
    /// 别的线程正好停在 32 位代码里的，在它停下时的 64 位现场里。停在 wow64.dll 那几个 64 位 dll 里的，还是栈顶那一块
    fn narrow_context(&self, a: &Arguments, set: bool) -> Status {
        use base_nt::wow::{self, CONTEXT_SIZE};
        let run = || {
            if a.get(3) & 0xffff_ffff != CONTEXT_SIZE as u64 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let need = if set { base_nt::thread::THREAD_SET_CONTEXT } else { base_nt::thread::THREAD_GET_CONTEXT };
            let thread = base_nt::thread::target(&self.handles, a.handle(0), need)?;
            // 别的进程里的：是不是 32 位的那边才知道，到那边去做（[`Calls::run_on_another`]）
            if thread.is_abroad() {
                return Err(Status::NOT_IMPLEMENTED);
            }
            if !wow::is_on() {
                return Err(Status::INVALID_PARAMETER);
            }
            let mut given = [0u8; CONTEXT_SIZE];
            if !self.memory.read(a.get(2), &mut given) {
                return Err(Status::ACCESS_VIOLATION);
            }
            if !Thread::current().is_some_and(|me| me.id() == thread.id()) {
                self.with_stopped(&thread, |_, wide| self.narrow_context_of(&thread, wide, &mut given, set))??;
            } else if set {
                crate::suspend::apart_from_others(|| self.set_my_narrow_context(&thread, &given))?;
            } else {
                self.my_narrow_context(&thread, &mut given)?;
            }
            if let Some(debug) = wow::debug_from(&given).filter(|_| set) {
                thread.set_debug(debug);
            }
            (set || self.memory.write(a.get(2), &given)).then_some(()).ok_or(Status::ACCESS_VIOLATION)
        };
        // 已经结束的：取的答 STATUS_UNSUCCESSFUL，和 64 位的一样；换的答正在结束（stopping.c 的 32 位答案 `over_set` 是错误码 5）
        match run() {
            Ok(()) => Status::SUCCESS,
            Err(status) if set => status,
            Err(status) => super::ended_has_none(status),
        }
    }

    /// 取自己的 32 位那边。自己一定停在这次调用里，都在 64 位栈顶那一块里，不用拼 64 位那边的整份现场；浮点还在寄存器里，要了才看。
    /// wow64.dll 每开一次回调、每跑一个排着的调用都要取、换自己的，这两样是照这个快的
    fn my_narrow_context(
        &self,
        thread: &Arc<Thread>,
        given: &mut [u8; base_nt::wow::CONTEXT_SIZE],
    ) -> Result<(), Status> {
        use base_nt::wow;
        let selectors = crate::wow::selectors(thread.teb())?;
        let (_, mut whole) = self.narrow_area(thread)?;
        let now: &mut [u8; wow::CONTEXT_SIZE] = (&mut whole[4..]).try_into().expect("一样大");
        if wow::asks_float(given) {
            self.with_stopped(thread, |_, wide| wow::lay_float(now, base_nt::context::float_of(wide)))?;
        }
        give_narrow(thread, given, now, selectors, base_nt::context::Where::Call);
        Ok(())
    }

    /// 换自己的 32 位那边，同上。浮点等这次调用回去时才换（[`crate::wow::float_on_return`]），没给的就不动
    fn set_my_narrow_context(
        &self,
        thread: &Arc<Thread>,
        given: &[u8; base_nt::wow::CONTEXT_SIZE],
    ) -> Result<(), Status> {
        use base_nt::wow;
        let (area, mut whole) = self.narrow_area(thread)?;
        let float = take_narrow(given, &mut whole);
        if let Some(float) = &float {
            whole[wow::AREA_FLOAT..wow::AREA_FLOAT + 512].copy_from_slice(float);
        }
        if !self.memory.write(area, &whole) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if float.is_some() {
            crate::wow::float_on_return(crate::suspend::call_at());
        }
        Ok(())
    }

    /// 线程停在调用里时 32 位那边的现场：在它 64 位栈顶那一块里。答在哪、读出来的（头 4 个字节是标志）
    fn narrow_area(&self, thread: &Thread) -> Result<(u64, NarrowArea), Status> {
        let at = thread.teb() + base_nt::wow::teb64::CPU_AREA as u64;
        let area = self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)? as u64;
        let mut whole = [0u8; size_of::<NarrowArea>()];
        self.memory.read(area, &mut whole).then_some((area, whole)).ok_or(Status::ACCESS_VIOLATION)
    }

    /// 别的线程停好了：`wide` 是它 64 位那边的现场，`given` 是程序给的，取的时候往里填
    /// （文档「Wow64GetThreadContext」「Wow64SetThreadContext」）
    fn narrow_context_of(
        &self,
        thread: &Arc<Thread>,
        wide: &[u8; base_nt::context::SIZE],
        given: &mut [u8; base_nt::wow::CONTEXT_SIZE],
        set: bool,
    ) -> Result<(), Status> {
        use base_nt::context::{segments_of, Where};
        use base_nt::wow;
        let selectors = crate::wow::selectors(thread.teb())?;
        // 正停在 32 位代码里
        if segments_of(wide).cs == selectors.cs {
            let (mut now, float) = wow::from_wide(wide);
            if !set {
                wow::lay_float(&mut now, &float);
                give_narrow(thread, given, &mut now, selectors, Where::Program);
                return Ok(());
            }
            wow::take(given, &mut now, &mut 0);
            let mut changed = *wide;
            wow::into_wide(&now, wow::change_float(given, &float).as_ref(), &mut changed);
            thread.want(changed);
            return Ok(());
        }
        let (area, mut whole) = self.narrow_area(thread)?;
        let now: &mut [u8; wow::CONTEXT_SIZE] = (&mut whole[4..]).try_into().expect("一样大");
        // 停在调用里的，浮点还在它自己的寄存器里，不在那一块里：放进去一次，以后取、换都在那里（恢复以后不生效，自己的还在：
        // context.c 的 32 位答案 `asleep_after_float`）。还没跑的，那一块里就是它要从哪起
        let fresh = thread.first();
        if fresh.is_none() && thread.first_narrow_float() {
            wow::lay_float(now, base_nt::context::float_of(wide));
        }
        let float = if set {
            take_narrow(given, &mut whole)
        } else {
            // 放进去的浮点留在那里
            give_narrow(thread, given, now, selectors, Where::Call);
            None
        };
        if !self.memory.write(area, &whole) {
            return Err(Status::ACCESS_VIOLATION);
        }
        // 还没跑的：从 64 位那边起，浮点照那一份
        if let (Some(float), Some(mut first)) = (float, fresh) {
            base_nt::context::put_float(&mut first, &float);
            thread.want(*first);
        }
        Ok(())
    }

    /// 文档「NtSetInformationThread」的 4 个参数：线程、设什么、从哪、多大。先只做线程名（第 38 类）：
    /// 正好一个 UNICODE_STRING（/name_short、/name_long 答 C0000004），长度是单数答 C000000D（/name_odd_length），
    /// 空的也行（/name_empty），进程的伪句柄答 C0000024（/name_on_process）
    pub(super) fn set_thread(&self, a: &Arguments) -> Status {
        let class = a.get(1) as u32;
        if class == THREAD_ZERO_TLS_CELL {
            return self.zero_tls_cell(a);
        }
        if class == THREAD_WOW64_CONTEXT {
            return self.narrow_context(a, true);
        }
        if class == THREAD_IMPERSONATION_TOKEN {
            return self.set_thread_impersonation(a);
        }
        if let Some(status) = self.tune_thread(a) {
            return status;
        }
        let set = || {
            if class != THREAD_NAME_INFORMATION {
                return Err(unknown_class(class));
            }
            if a.get(3) & 0xffff_ffff != UNICODE_STRING_SIZE {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let mut head = [0; UNICODE_STRING_SIZE as usize];
            if !self.memory.read(a.get(2), &mut head) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let length = u16::from_le_bytes([head[0], head[1]]) as usize;
            if !length.is_multiple_of(2) {
                return Err(Status::INVALID_PARAMETER);
            }
            let mut name = vec![0; length];
            if length != 0 && !self.memory.read(u64::from_le_bytes(head[8..16].try_into().unwrap()), &mut name) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let thread = base_nt::thread::target(&self.handles, a.handle(0), THREAD_SET_LIMITED_INFORMATION)?;
            thread.set_name(name.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect());
            Ok(())
        };
        set().err().unwrap_or(Status::SUCCESS)
    }

    /// 第 10 类：正好 4 个字节的槽号（/zero_tls_long、/zero_tls_short 答 C0000004）；只能对当前线程用（别的线程 C000000D，
    /// 进程的伪句柄 C0000024）；每条线程 TEB 里那一格清零（/zero_tls 自己和别的线程都清了；扩展的那 1024 个，线程还没有就不用清）。
    /// 槽号超出范围也答成功、什么都不动（/zero_tls_out_of_range、/zero_tls_past_expansion）
    fn zero_tls_cell(&self, a: &Arguments) -> Status {
        let zero = || {
            if a.get(3) & 0xffff_ffff != 4 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let target = base_nt::thread::target(&self.handles, a.handle(0), THREAD_SET_LIMITED_INFORMATION)?;
            if Thread::current().is_none_or(|me| me.id() != target.id()) {
                return Err(Status::INVALID_PARAMETER);
            }
            let mut index = [0; 4];
            if !self.memory.read(a.get(2), &mut index) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let index = u32::from_le_bytes(index);
            if index >= TLS_SLOTS + TLS_EXPANSION_SLOTS {
                return Ok(());
            }
            // 32 位程序的只清 32 位那一份：64 位那份里小号的几格是 wow64.dll、wow64cpu.dll 自己的（1 号指着 32 位的现场）
            if base_nt::wow::is_on() {
                self.zero_narrow_tls_cell(index);
                return Ok(());
            }
            // 程序直接读的那一份在 gs 里
            #[cfg(target_arch = "x86_64")]
            crate::thread::clear_tls_slot(index as usize);
            for thread in Thread::all() {
                let teb = thread.teb();
                if teb == 0 {
                    continue;
                }
                let cell = if index < TLS_SLOTS {
                    teb + TEB_TLS_SLOTS + 8 * u64::from(index)
                } else {
                    match self.memory.read_i64(teb + TEB_TLS_EXPANSION_SLOTS) {
                        Some(0) | None => continue,
                        Some(slots) => slots as u64 + 8 * u64::from(index - TLS_SLOTS),
                    }
                };
                self.memory.write(cell, &0u64.to_le_bytes());
            }
            Ok(())
        };
        zero().err().unwrap_or(Status::SUCCESS)
    }

    /// 32 位那一份线程数据块里的那一格（32 位程序的 TlsAlloc 用的是它，每格 4 个字节）
    fn zero_narrow_tls_cell(&self, index: u32) {
        use base_nt::wow::{teb32, TEB_AFTER};
        for teb in Thread::all().iter().map(|thread| thread.teb()).filter(|teb| *teb != 0) {
            let teb = teb + TEB_AFTER;
            let cell = if index < TLS_SLOTS {
                teb + teb32::TLS_SLOTS + 4 * u64::from(index)
            } else {
                let mut slots = [0; 4];
                if !self.memory.read(teb + teb32::TLS_EXPANSION_SLOTS, &mut slots) || slots == [0; 4] {
                    continue;
                }
                u64::from(u32::from_le_bytes(slots)) + 4 * u64::from(index - TLS_SLOTS)
            };
            self.memory.write(cell, &0u32.to_le_bytes());
        }
    }

    /// `NtGetNextThread` 没有公开文档，6 个参数参照 Wine 的 ntdll：进程、上一条线程（0 是从头）、要的权限、属性
    /// （2 是 OBJ_INHERIT，/inheritable）、标志、新句柄放在哪。先把放句柄的地方写成 0（失败时也是，/flags_1 的 untouched=0），
    /// 写不了 C0000005；标志不是 0 答 C000000D；进程不对 C0000008、是线程 C0000024；上一条不对 C0000008；
    /// 头一条是主线程（/first），没有了答 8000001A（/walk）。只列这个进程的
    pub(super) fn get_next_thread(&self, a: &Arguments) -> Status {
        let at = a.get(5);
        let next = || {
            if !self.memory.write(at, &0u64.to_le_bytes()) {
                return Err(Status::ACCESS_VIOLATION);
            }
            if a.get(4) as u32 != 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            base_nt::process::check_is_this(&self.handles, a.handle(0), base_nt::process::PROCESS_QUERY_INFORMATION)?;
            let after = match a.handle(1) {
                0 => None,
                handle => Some(base_nt::thread::target(&self.handles, handle, u32::MAX)?.id()),
            };
            let thread = Thread::next_after(after).ok_or(Status::NO_MORE_ENTRIES)?;
            let flags = base_nt::handles::HandleFlags { inherit: a.get(3) as u32 & 2 != 0, protect: false };
            // 权限照给的存（和打开、新建线程一样）；MAXIMUM_ALLOWED 给全部
            let access = match a.get(2) as u32 {
                0x0200_0000 => base_nt::thread::THREAD_ALL_ACCESS,
                given => given,
            };
            let handle = self.handles.insert_with(Object::Thread(thread), access, flags, None);
            self.memory.write(at, &(handle as u64).to_le_bytes());
            Ok(())
        };
        next().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「NtAdjustPrivilegesToken」（ntifs.h 的 ZwAdjustPrivilegesToken）的 6 个参数：令牌、关掉全部、新状态
    /// （TOKEN_PRIVILEGES）、放旧状态的地方多大、放旧状态的地方、实际要多大放在哪。
    /// 新状态是空的又不是关掉全部答 C000000D（/null_new_state）；令牌要 TOKEN_ADJUST_PRIVILEGES（/no_adjust_access 答 C0000022）。
    /// 要放旧状态时：要多大按新状态的条数算（/disable_again 旧状态 0 条也写 10），实际多大放不了 C0000005（/old_state_null_return），
    /// 地方不够答 C0000023、什么都不改（/old_state_too_small）。令牌里没有的特权答 106（STATUS_NOT_ALL_ASSIGNED，/not_held）
    pub(super) fn adjust_privileges(&self, a: &Arguments) -> Status {
        const TOKEN_ADJUST_PRIVILEGES: u32 = 0x20;
        const STATUS_NOT_ALL_ASSIGNED: Status = Status(0x106);
        let (disable_all, new_at, room, old_at, need_at) =
            (a.get(1) as u8 != 0, a.get(2), a.get(3) & 0xffff_ffff, a.get(4), a.get(5));
        let adjust = || {
            let token = base_nt::token::find(&self.handles, &self.token, a.handle(0), TOKEN_ADJUST_PRIVILEGES)?;
            let mut change = Vec::new();
            if !disable_all {
                if new_at == 0 {
                    return Err(Status::INVALID_PARAMETER);
                }
                let mut count = [0; 4];
                if !self.memory.read(new_at, &mut count) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                for i in 0..u64::from(u32::from_le_bytes(count)) {
                    let mut entry = [0; 12];
                    if !self.memory.read(new_at + 4 + i * 12, &mut entry) {
                        return Err(Status::ACCESS_VIOLATION);
                    }
                    let luid = u64::from_le_bytes(entry[..8].try_into().unwrap());
                    change.push((luid, u32::from_le_bytes(entry[8..].try_into().unwrap())));
                }
            }
            let need = 4 + 12 * change.len() as u64;
            if old_at != 0 {
                if need_at == 0 || !self.memory.write(need_at, &(need as u32).to_le_bytes()) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                if room < need {
                    return Err(Status::BUFFER_TOO_SMALL);
                }
            }
            let adjusted = token.adjust(disable_all, &change, true);
            if old_at != 0 {
                let mut out = (adjusted.previous.len() as u32).to_le_bytes().to_vec();
                for (luid, attributes) in &adjusted.previous {
                    out.extend_from_slice(&luid.to_le_bytes());
                    out.extend_from_slice(&attributes.to_le_bytes());
                }
                // chromium/toksec.c 的 removed_before：成功移掉一项时计数为零，
                // 但 16 字节的旧状态整个清了。多项混合的空位没问过。
                if adjusted.all_assigned
                    && matches!(change.as_slice(), [(_, flags)] if flags & base_nt::token::SE_PRIVILEGE_REMOVED != 0)
                {
                    out.resize(16, 0);
                }
                self.memory.write(old_at, &out);
            }
            Ok(if adjusted.all_assigned { Status::SUCCESS } else { STATUS_NOT_ALL_ASSIGNED })
        };
        adjust().unwrap_or_else(|status| status)
    }

    /// `NtAreMappedFilesTheSame` 没有公开文档，两个地址（参照 Wine 的 ntdll）。真 Windows：两个地址都在同一个映像文件的视图里
    /// 才答成功（/same_image）；不同的映像、数据文件的视图（同一个文件、同一个 section 也算，/data_same_section）答 C00000D4；
    /// 先看第一个再看第二个：没映射的答 C0000141（/unmapped_*），自己申请的内存答 C0000018（/heap_*）
    pub(super) fn mapped_files_same(&self, a: &Arguments) -> Status {
        const STATUS_NOT_SAME_DEVICE: Status = Status(0xC000_00D4);
        const STATUS_CONFLICTING_ADDRESSES: Status = Status(0xC000_0018);
        const STATUS_INVALID_ADDRESS: Status = Status(0xC000_0141);
        let image = |at: u64| -> Result<Option<u64>, Status> {
            let place = self.space.query(at).map_err(|_| STATUS_INVALID_ADDRESS)?;
            if place.state == base_nt::space::MEM_FREE {
                return Err(STATUS_INVALID_ADDRESS);
            }
            if place.kind == base_nt::space::Kind::Private as u32 {
                return Err(STATUS_CONFLICTING_ADDRESSES);
            }
            Ok(self.space.image_at(place.allocation_base).map(|i| Arc::as_ptr(&i) as *const () as u64))
        };
        let same = || {
            let (first, second) = (image(a.get(0))?, image(a.get(1))?);
            match (first, second) {
                (Some(x), Some(y)) if x == y => Ok(()),
                _ => Err(STATUS_NOT_SAME_DEVICE),
            }
        };
        same().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档没有 NtQuerySystemInformationEx 本身，6 个参数参照 Wine 的 ntdll：查什么、输入、输入多大、放在哪、多大、实际多大。
    /// 第 107 类的输入是关系（文档「LOGICAL_PROCESSOR_RELATIONSHIP」，4 字节，多给也行，/input_long；少给、不给 C000000D），
    /// 别的几类在 [`Calls::query_system_ex_more`]。不认的关系答 C0000001（/unknown_relationship）；放不下答 C0000004 并写要多大（/*_need、/group_short）；实际多大可以不要
    pub(super) fn query_system_ex(&self, a: &Arguments) -> Status {
        if let Some(status) = self.query_system_ex_more(a) {
            return status;
        }
        let class = a.get(0) as u32;
        let (input, input_length, buffer, length, need_at) =
            (a.get(1), a.get(2) & 0xffff_ffff, a.get(3), a.get(4) & 0xffff_ffff, a.get(5));
        let query = || {
            if class != SYSTEM_LOGICAL_PROCESSOR_AND_GROUP_INFORMATION {
                return Err(unknown_class(class));
            }
            let mut relationship = [0; 4];
            if input == 0 || input_length < 4 {
                return Err(Status::INVALID_PARAMETER);
            }
            if !self.memory.read(input, &mut relationship) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let bytes = topology::records(mac_topology(), u32::from_le_bytes(relationship), true)
                .ok_or(Status::UNSUCCESSFUL)?;
            if need_at != 0 && !self.memory.write(need_at, &(bytes.len() as u32).to_le_bytes()) {
                return Err(Status::ACCESS_VIOLATION);
            }
            if length < bytes.len() as u64 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            if !self.memory.write(buffer, &bytes) {
                return Err(Status::ACCESS_VIOLATION);
            }
            Ok(())
        };
        query().err().unwrap_or(Status::SUCCESS)
    }
}

/// 8 个字节以内的一段当一个小端的数
fn chunk(bytes: &[u8]) -> u64 {
    let mut full = [0; 8];
    full[..bytes.len()].copy_from_slice(bytes);
    u64::from_le_bytes(full)
}

/// 一个 sysctl 整数（man sysctl）；没有答 None
fn sysctl(name: &std::ffi::CStr) -> Option<u64> {
    let mut value = 0u64;
    let mut size = std::mem::size_of::<u64>();
    // 安全：给的是一个 8 字节的数和它多大；内核按实际宽度写（4 或 8 字节），小端，高位还是 0
    let ok = unsafe { libc::sysctlbyname(name.as_ptr(), (&raw mut value).cast(), &mut size, std::ptr::null_mut(), 0) };
    (ok == 0).then_some(value)
}

/// 一个 sysctl 字（man sysctl）；没有答 None
pub(crate) fn sysctl_text(name: &std::ffi::CStr) -> Option<String> {
    let mut bytes = [0u8; 256];
    let mut size = bytes.len();
    // 安全：给的是自己栈上的一段和它多大
    let ok =
        unsafe { libc::sysctlbyname(name.as_ptr(), bytes.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
    let text = std::ffi::CStr::from_bytes_until_nul(&bytes).ok()?;
    (ok == 0).then(|| text.to_string_lossy().into_owned())
}

/// 处理器多少 MHz：`hw.cpufrequency`（man sysctl，单位是赫兹）。Rosetta 里有，和 CPUID 说的是一回事；读不到的（arm 上）是 0
pub(super) fn mhz() -> u32 {
    let mut hertz = 0u64;
    let mut size = size_of::<u64>();
    // 安全：给的是自己栈上的 8 个字节
    let ok = unsafe {
        libc::sysctlbyname(c"hw.cpufrequency".as_ptr(), (&raw mut hertz).cast(), &mut size, std::ptr::null_mut(), 0)
    };
    if ok == 0 && size == size_of::<u64>() {
        (hertz / 1_000_000) as u32
    } else {
        0
    }
}

/// 处理器叫什么、多少 MHz：和 SMBIOS 表里写的是同一个名字
pub(crate) fn processor() -> (String, u32) {
    (sysctl_text(c"machdep.cpu.brand_string").unwrap_or_default(), mhz())
}

/// 处理器的品牌字串：CPUID 第 80000002～80000004 叶那 48 个字节（Intel 手册卷 2「CPUID」），后面一个 0
pub(super) fn brand() -> [u8; 49] {
    #[allow(unused_mut)]
    let mut text = [0; 49];
    #[cfg(target_arch = "x86_64")]
    for (leaf, part) in (0x8000_0002..=0x8000_0004).zip(text.as_chunks_mut::<16>().0) {
        let leaf = std::arch::x86_64::__cpuid(leaf);
        for (register, bytes) in [leaf.eax, leaf.ebx, leaf.ecx, leaf.edx].iter().zip(part.as_chunks_mut::<4>().0) {
            bytes.copy_from_slice(&register.to_le_bytes());
        }
    }
    text
}

/// 处理器的厂商名：CPUID 第 0 叶，按 EBX、EDX、ECX 的次序（Intel 手册卷 2「CPUID」）
pub(crate) fn vendor() -> String {
    #[cfg(target_arch = "x86_64")]
    {
        let leaf = std::arch::x86_64::__cpuid(0);
        let bytes: Vec<u8> = [leaf.ebx, leaf.edx, leaf.ecx].iter().flat_map(|r| r.to_le_bytes()).collect();
        String::from_utf8_lossy(&bytes).trim_end_matches('\0').to_string()
    }
    #[cfg(not(target_arch = "x86_64"))]
    String::new()
}

/// SMBIOS 表里的处理器 ID（规格 7.5.3）：CPUID 第 1 叶的 EAX，高 4 字节是 EDX
pub(super) fn processor_id() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        let leaf = std::arch::x86_64::__cpuid(1);
        u64::from(leaf.edx) << 32 | u64::from(leaf.eax)
    }
    #[cfg(not(target_arch = "x86_64"))]
    0
}

/// 这台 Mac 的处理器拓扑（man sysctl 的 hw.nperflevels、hw.perflevelN.*：perflevel0 是最快的那档）。
/// 处理器个数要和别处答的一样（std 的 available_parallelism，查系统基本信息用它）；对不上、读不到就当一档、每核一个
pub(super) fn mac_topology() -> &'static Topology {
    static TOPOLOGY: std::sync::OnceLock<Topology> = std::sync::OnceLock::new();
    TOPOLOGY.get_or_init(|| {
        let processors = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
        let line = sysctl(c"hw.cachelinesize").unwrap_or(64) as u16;
        let l3 = sysctl(c"hw.l3cachesize").unwrap_or(0) as u32;
        let read_level = |n: u64| -> Option<Level> {
            let get = |what: &str| sysctl(&std::ffi::CString::new(format!("hw.perflevel{n}.{what}")).ok()?);
            let cores = get("physicalcpu")? as u32;
            let logical = get("logicalcpu")? as u32;
            Some(Level {
                cores,
                threads_per_core: (logical / cores.max(1)).max(1),
                l1_data: get("l1dcachesize").unwrap_or(0) as u32,
                l1_instruction: get("l1icachesize").unwrap_or(0) as u32,
                l2: get("l2cachesize").unwrap_or(0) as u32,
                cores_per_l2: get("cpusperl2").unwrap_or(1) as u32,
            })
        };
        let levels: Option<Vec<Level>> = (0..sysctl(c"hw.nperflevels").unwrap_or(0)).rev().map(read_level).collect();
        let topology = levels.filter(|l| !l.is_empty()).map(|levels| Topology { levels, line, l3 });
        topology.filter(|t| t.processors() == processors.min(64)).unwrap_or_else(|| Topology {
            levels: vec![Level {
                cores: processors,
                threads_per_core: 1,
                l1_data: sysctl(c"hw.l1dcachesize").unwrap_or(0) as u32,
                l1_instruction: sysctl(c"hw.l1icachesize").unwrap_or(0) as u32,
                l2: sysctl(c"hw.l2cachesize").unwrap_or(0) as u32,
                cores_per_l2: processors,
            }],
            line,
            l3,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// chromium/toksec.c 的 bytes_30_8：没有应用容器，长度包含对齐空隙，实际只写条数。
    #[test]
    fn token_buffer_capabilities() {
        use crate::calls::objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let mut answer = [0xcccc_ccccu32; 3];
        let mut need = 0u32;
        let words =
            [base_nt::token::CURRENT_PROCESS_TOKEN as u64, 30, answer.as_mut_ptr() as u64, 8, (&raw mut need) as u64];
        assert_eq!(calls.query_token(&Arguments::over(&words)), Status::SUCCESS);
        assert_eq!(need, 8);
        assert_eq!(answer, [0, 0xcccc_cccc, 0xcccc_cccc]);
    }

    /// chromium/toksec.c 的 removed_before：删去一项，旧状态条数为零，第一项也清掉。只改测试令牌。
    #[test]
    fn token_buffer_removed() {
        use crate::calls::objects::tests::{Alone, TestHost};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let token = Object::Token(Arc::new(base_nt::token::Token::this_process()));
        let handle = calls.handles.insert(token, base_nt::token::TOKEN_ALL_ACCESS);
        let remove = [1u32, 23, 0, 4];
        let mut previous = [0xcccc_ccccu32; 5];
        let mut need = 0u32;
        let words =
            [handle as u64, 0, remove.as_ptr() as u64, 16, previous.as_mut_ptr() as u64, (&raw mut need) as u64];
        assert_eq!(calls.adjust_privileges(&Arguments::over(&words)), Status::SUCCESS);
        assert_eq!(need, 16);
        assert_eq!(previous, [0, 0, 0, 0, 0xcccc_cccc]);
    }

    // joblimits.c：测真实的作业、嵌套和错误模式。作业是进程全局的，另起进程测。
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn batch_job_limits() -> std::io::Result<()> {
        if std::env::var_os("KEAINIE_TEST_BATCH").is_none() {
            let out = std::process::Command::new(std::env::current_exe()?)
                .args(["--exact", "calls::procinfo::tests::batch_job_limits"])
                .env("KEAINIE_TEST_BATCH", "1")
                .output()?;
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
            return Ok(());
        }
        use base_nt::job::{Held, CPU_RATE, EXTENDED_LIMITS};
        assert!(!crate::jobs::here());
        assert_eq!(batch_start(), Ok(()));
        assert!(crate::jobs::here());
        assert!(crate::jobs::current(EXTENDED_LIMITS, 144).is_ok());
        assert_eq!(crate::jobs::current(CPU_RATE, 8), Ok((vec![0; 8], false)));
        let inner = Held::new();
        assert_eq!(inner.job.assign(Arc::new(crate::run::MacProcess::This)), Ok(()));
        let mut limits = [0; 144];
        limits[16..20].copy_from_slice(&0x400u32.to_le_bytes());
        assert_eq!(HARD_ERROR_MODE.load(Ordering::Relaxed) & 2, 2);
        assert!(inner.job.set(EXTENDED_LIMITS, &limits).is_ok());
        assert_eq!(HARD_ERROR_MODE.load(Ordering::Relaxed) & 2, 2);
        Ok(())
    }

    /// 这台 Mac 读出来的拓扑：处理器个数和 available_parallelism 一样，记录走得通
    #[test]
    fn the_mac_topology_agrees_with_the_processor_count() {
        let t = mac_topology();
        let processors = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
        assert_eq!(t.processors(), processors.min(64));
        let group = topology::records(t, topology::RELATION_GROUP, true).unwrap();
        assert_eq!(group[32], processors.min(64) as u8, "PROCESSOR_GROUP_INFO 的有几个");
    }

    #[test]
    fn only_absurd_classes_are_said_to_not_exist() {
        assert_eq!(unknown_class(0x7777), Status::INVALID_INFO_CLASS);
        assert_eq!(unknown_class(33), Status::NOT_IMPLEMENTED);
    }
}
