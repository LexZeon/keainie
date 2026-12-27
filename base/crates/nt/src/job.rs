// SPDX-License-Identifier: LGPL-2.1-or-later
//! 作业对象：把几个进程拢在一起，一起数、一起结束（文档「Job Objects」「Nested Jobs」「SetInformationJobObject」
//! 「QueryInformationJobObject」「JOBOBJECT_ASSOCIATE_COMPLETION_PORT」）。
//! 行为照真 Windows 的答案（tools/nt-answers/chromium/job.c，「JB/…」）。
//!
//! 作业归建它的那个进程记。进到作业里的别的进程，那边也知道自己在哪个作业里（[`crate::process::Process::join_job`]）：
//! 它再开的子进程要先问过这里（[`Job::admit`]），建作业的进程没了时照「关了就结束」办。

use crate::completion::{Packet, Port};
use crate::process::{Process, Times};
use crate::security::Secured;
use crate::Status;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 文档「Job Object Security and Access Rights」
pub const JOB_OBJECT_ASSIGN_PROCESS: u32 = 1;
pub const JOB_OBJECT_SET_ATTRIBUTES: u32 = 2;
pub const JOB_OBJECT_QUERY: u32 = 4;
pub const JOB_OBJECT_TERMINATE: u32 = 8;

/// 文档「JOBOBJECT_BASIC_LIMIT_INFORMATION」的 LimitFlags
const LIMIT_WORKINGSET: u32 = 0x1;
const LIMIT_JOB_TIME: u32 = 0x4;
const LIMIT_ACTIVE_PROCESS: u32 = 0x8;
const LIMIT_AFFINITY: u32 = 0x10;
const LIMIT_PRIORITY_CLASS: u32 = 0x20;
const LIMIT_PRESERVE_JOB_TIME: u32 = 0x40;
const LIMIT_DIE_ON_UNHANDLED_EXCEPTION: u32 = 0x400;
const LIMIT_BREAKAWAY_OK: u32 = 0x800;
const LIMIT_SILENT_BREAKAWAY_OK: u32 = 0x1000;
const LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
const LIMIT_SUBSET_AFFINITY: u32 = 0x4000;
/// 基本的那种只认前 8 个（JB/set_800 的 basic）
const BASIC_LIMITS: u32 = 0xFF;
const ALL_LIMITS: u32 = 0x7FFF;
/// 照着办的几个。别的（内存、时间、处理器、优先级）只记着，不管
const KEPT: u32 = LIMIT_ACTIVE_PROCESS
    | LIMIT_DIE_ON_UNHANDLED_EXCEPTION
    | LIMIT_BREAKAWAY_OK
    | LIMIT_SILENT_BREAKAWAY_OK
    | LIMIT_KILL_ON_JOB_CLOSE;

/// 文档「JOBOBJECTINFOCLASS」
const ACCOUNTING: u32 = 1;
const LIMITS: u32 = 2;
const PROCESS_LIST: u32 = 3;
const UI: u32 = 4;
const SECURITY_LIMITS: u32 = 5;
const END_OF_JOB: u32 = 6;
pub const PORT: u32 = 7;
const ACCOUNTING_AND_IO: u32 = 8;
const EXTENDED_LIMITS: u32 = 9;
pub const CPU_RATE: u32 = 15;

/// 文档「JOBOBJECT_CPU_RATE_CONTROL_INFORMATION」：没开启 CPU 限制，ControlFlags 是 0。
/// 还不能设置这种限额，所有作业都一样。真 Windows 的 CL/job_15（两种位数）只收 8 字节。
pub fn cpu_rate(length: u32) -> Result<Vec<u8>, Status> {
    if length != 8 {
        return Err(Status::INFO_LENGTH_MISMATCH);
    }
    Ok(vec![0; 8])
}
/// 文档里最后一个是 JobObjectNetRateControlInformation（32）；中间、后面没有公开的真 Windows 2025 也认（tools/nt-answers/nolen.c 的 job_*）
const LAST_CLASS: u32 = 52;

/// 文档「JOBOBJECT_ASSOCIATE_COMPLETION_PORT」：发给完成端口的几种
const ACTIVE_PROCESS_ZERO: u32 = 4;
const NEW_PROCESS: u32 = 6;
const EXIT_PROCESS: u32 = 7;
const ABNORMAL_EXIT_PROCESS: u32 = 8;

/// 同一篇文档列的「不正常的退出」：没接住的那几种异常
fn abnormal(code: u32) -> bool {
    matches!(
        code,
        0xC000_0005 // STATUS_ACCESS_VIOLATION
            | 0xC000_0006 // STATUS_IN_PAGE_ERROR
            | 0xC000_001D // STATUS_ILLEGAL_INSTRUCTION
            | 0xC000_0025 // STATUS_NONCONTINUABLE_EXCEPTION
            | 0xC000_0026 // STATUS_INVALID_DISPOSITION
            | 0xC000_008C..=0xC000_0096 // 数组越界、浮点、整数除零和溢出、特权指令
            | 0xC000_00FD // STATUS_STACK_OVERFLOW
            | 0xC000_013A // STATUS_CONTROL_C_EXIT
            | 0x8000_0001..=0x8000_0004 // 保护页、没对齐、断点、单步
    )
}

/// 告诉那个进程：建作业的没了的话，你要不要跟着结束。丢掉它就是不在作业里了
pub type Tie = Box<dyn Fn(bool) + Send + Sync>;

struct Member<P> {
    process: Arc<P>,
    tie: Tie,
    /// 作业被结束时它在里面：数个数、列单子时马上不算了（PL/job_ended 的 at_once、active），真走掉以前作业不收新的
    ended: bool,
}

/// 设的限额：JOBOBJECT_BASIC_LIMIT_INFORMATION 后面跟着扩展的几个，照程序给的原样留着
const BASIC_SIZE: usize = 64;
const EXTENDED_SIZE: usize = 144;

struct State<P> {
    members: Vec<Member<P>>,
    /// 一共进来过几个
    total: u32,
    /// 走了的用过多少 CPU
    gone: Times,
    limits: [u8; EXTENDED_SIZE],
    ui: u32,
    end_of_job: u32,
    port: Option<(Arc<Port>, u64)>,
    /// 没有句柄了
    closed: bool,
}

/// 一个作业
pub struct Job<P> {
    serial: u64,
    state: Mutex<State<P>>,
}

fn number(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

impl<P: Process> Job<P> {
    fn new() -> Job<P> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        // 刚建的（JB/fresh_limits）：普通优先级、调度类别 5，别的都是 0。优先级这里照 Win32 的数（NORMAL_PRIORITY_CLASS）：
        // 系统自己的 kernel32 会来回换，借来的 kernelbase 不换
        let mut limits = [0; EXTENDED_SIZE];
        limits[56] = 0x20;
        limits[60] = 5;
        let state = State {
            members: Vec::new(),
            total: 0,
            gone: Times::default(),
            limits,
            ui: 0,
            // JOB_OBJECT_TERMINATE_AT_END_OF_JOB
            end_of_job: 0,
            port: None,
            closed: false,
        };
        Job { serial: NEXT.fetch_add(1, Ordering::Relaxed), state: Mutex::new(state) }
    }
    /// 在这个进程里是第几个作业：别的进程说起它时用
    pub fn serial(&self) -> u64 {
        self.serial
    }
    fn state(&self) -> MutexGuard<'_, State<P>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 把进程放进来。已经结束的 C0000022（JB/assign_exited）；已经在里面的算成功、不多数（JB/assign_again）；
    /// 超过个数上限的 C0000044，它自己接着跑（JB/limit_second、_alive）。作业刚被结束、里面的还没走完的 C000010A，
    /// 走完了又收（PL/job_ended_just_now、job_ended_takes_new）：里面的正在开的子进程就是这样进不来的
    pub fn assign(&self, process: Arc<P>) -> Result<(), Status> {
        let id = process.id();
        let inside = |state: &State<P>| state.members.iter().any(|m| m.process.id() == id);
        if process.exit_code().is_some() {
            return Err(Status::ACCESS_DENIED);
        }
        if inside(&self.state()) {
            return Ok(());
        }
        // 告诉那边时不拿着锁。要不要跟着结束一起说：答完再补一条的话，这个进程正好夹在中间没了，那边就不知道要跟着（PL/job_owner_exits）
        let together = self.state().flags() & LIMIT_KILL_ON_JOB_CLOSE != 0;
        let tie = process.join_job(self.serial, together)?;
        let mut state = self.state();
        let limit = number(&state.limits, 40);
        // 和放进来在同一把锁里看：不会夹在 [`Job::terminate`] 抄名单的后面
        let ending = state.members.iter().any(|m| m.ended && m.process.exit_code().is_none());
        let full = state.flags() & LIMIT_ACTIVE_PROCESS != 0 && state.staying().count() >= limit as usize;
        let refused = match () {
            _ if inside(&state) => Some(Ok(())),
            _ if ending => Some(Err(Status::PROCESS_IS_TERMINATING)),
            _ if full => Some(Err(Status::QUOTA_EXCEEDED)),
            _ => None,
        };
        if let Some(answer) = refused {
            // 这一次不算：丢掉 `tie` 是断开，先收回「跟着结束」（PL/job_full）
            tie(false);
            return answer;
        }
        tie(state.flags() & LIMIT_KILL_ON_JOB_CLOSE != 0);
        state.members.push(Member { process, tie, ended: false });
        state.total += 1;
        state.tell(NEW_PROCESS, id);
        Ok(())
    }

    /// 里面的一个进程开了子进程，进不进来：说了要出去的（CREATE_BREAKAWAY_FROM_JOB），作业准才行，不准 C0000022（JB/break_no）；
    /// 作业说了悄悄出去的，不进来也不出错（JB/break_silent）。别的都进来
    pub fn admit(&self, process: Arc<P>, breakaway: bool) -> Result<(), Status> {
        // 先拿出来再看：放进来时还要锁
        let flags = self.state().flags();
        match flags {
            flags if flags & LIMIT_SILENT_BREAKAWAY_OK != 0 => Ok(()),
            flags if breakaway && flags & LIMIT_BREAKAWAY_OK != 0 => Ok(()),
            _ if breakaway => Err(Status::ACCESS_DENIED),
            _ => self.assign(process),
        }
    }

    pub fn contains(&self, process: &P) -> bool {
        self.state().members.iter().any(|m| m.process.id() == process.id())
    }

    /// 有进程结束了：走了的拿出来，告诉完成端口（JB/message_*：先说这个走了，再说一个都不剩）。答这个作业还有没有用
    pub fn settle(&self) -> bool {
        let mut state = self.state();
        let mut gone = Vec::new();
        let mut i = 0;
        while i < state.members.len() {
            let Some(code) = state.members[i].process.exit_code() else {
                i += 1;
                continue;
            };
            let member = state.members.remove(i);
            let times = member.process.times().unwrap_or_default();
            state.gone.kernel += times.kernel;
            state.gone.user += times.user;
            state.tell(if abnormal(code) { ABNORMAL_EXIT_PROCESS } else { EXIT_PROCESS }, member.process.id());
            if state.members.is_empty() {
                state.tell(ACTIVE_PROCESS_ZERO, 0);
            }
            gone.push(member);
        }
        let useful = !state.closed || !state.members.is_empty();
        drop(state);
        // 放开锁以后才丢
        drop(gone);
        useful
    }

    /// 里面的都结束，退出码是 `code`（JB/terminate_code）。这个进程自己也在里面的，最后结束，不再回来
    pub fn terminate(&self, code: u32) {
        let note = |member: &mut Member<P>| {
            member.ended = true;
            Arc::clone(&member.process)
        };
        let mut all: Vec<Arc<P>> = self.state().members.iter_mut().map(note).collect();
        all.sort_by_key(|process| process.is_this_process());
        for process in all {
            // 正好自己结束了的不管
            let _ = process.end(code);
        }
    }

    /// 查一类：要多少字节、答案。长度不对 C0000004、什么都不写（JB/query_*）；没有这一类 C0000003
    pub fn query(&self, class: u32, length: u32) -> Result<Vec<u8>, Status> {
        let state = self.state();
        let exactly = |size: usize| if length as usize == size { Ok(()) } else { Err(Status::INFO_LENGTH_MISMATCH) };
        Ok(match class {
            CPU_RATE => cpu_rate(length)?,
            ACCOUNTING => exactly(48).map(|()| state.accounting())?,
            // 后面的 IO_COUNTERS 没数，是 0
            ACCOUNTING_AND_IO => exactly(96).map(|()| [state.accounting(), vec![0; 48]].concat())?,
            LIMITS => exactly(BASIC_SIZE).map(|()| state.limits[..BASIC_SIZE].to_vec())?,
            // 里面的 IO_COUNTERS、用过最多多少内存也没数
            EXTENDED_LIMITS => exactly(EXTENDED_SIZE).map(|()| state.limits.to_vec())?,
            UI => exactly(4).map(|()| state.ui.to_le_bytes().to_vec())?,
            END_OF_JOB => exactly(4).map(|()| state.end_of_job.to_le_bytes().to_vec())?,
            PROCESS_LIST => {
                // 至少放得下一个号；放不下全部的照放，两个个数说得清（文档「JOBOBJECT_BASIC_PROCESS_ID_LIST」）
                if length < 16 {
                    return Err(Status::INFO_LENGTH_MISMATCH);
                }
                let room = (length as usize - 8) / 8;
                let ids: Vec<u64> = state.staying().take(room).map(|m| m.process.id().into()).collect();
                let mut out = (state.staying().count() as u32).to_le_bytes().to_vec();
                out.extend((ids.len() as u32).to_le_bytes());
                out.extend(ids.iter().flat_map(|id| id.to_le_bytes()));
                out
            }
            0 | PORT => return Err(Status::INVALID_INFO_CLASS),
            SECURITY_LIMITS..=LAST_CLASS => return Err(Status::NOT_IMPLEMENTED),
            _ => return Err(Status::INVALID_INFO_CLASS),
        })
    }

    /// 查进程号的单子时放不下全部
    pub fn list_is_short(&self, class: u32, length: u32) -> bool {
        class == PROCESS_LIST && (length as usize - 8) / 8 < self.state().staying().count()
    }

    /// 设一类（完成端口的是 [`Job::set_port`]）。`Ok` 里是只记着、不照着办的限额
    pub fn set(&self, class: u32, given: &[u8]) -> Result<u32, Status> {
        let exactly = |size: usize| if given.len() == size { Ok(()) } else { Err(Status::INFO_LENGTH_MISMATCH) };
        match class {
            LIMITS => exactly(BASIC_SIZE)?,
            EXTENDED_LIMITS => exactly(EXTENDED_SIZE)?,
            UI => {
                exactly(4)?;
                self.state().ui = number(given, 0);
                return Ok(number(given, 0));
            }
            END_OF_JOB => {
                exactly(4)?;
                // 只有 JOB_OBJECT_TERMINATE_AT_END_OF_JOB、JOB_OBJECT_POST_AT_END_OF_JOB（JB/end_2）
                let end = number(given, 0);
                if end > 1 {
                    return Err(Status::INVALID_PARAMETER);
                }
                self.state().end_of_job = end;
                return Ok(0);
            }
            0 | ACCOUNTING | PROCESS_LIST | ACCOUNTING_AND_IO => return Err(Status::INVALID_INFO_CLASS),
            _ if class <= LAST_CLASS => return Err(Status::NOT_IMPLEMENTED),
            _ => return Err(Status::INVALID_INFO_CLASS),
        }
        let flags = number(given, 16);
        let known = if class == LIMITS { BASIC_LIMITS } else { ALL_LIMITS };
        // 优先级两种写法都认：Win32 的（借来的 kernelbase 照原样给）和 NT 的 1 到 6
        let priority = matches!(number(given, 56), 1..=6 | 0x20 | 0x40 | 0x80 | 0x100 | 0x4000 | 0x8000);
        if flags & !known != 0
            || flags & LIMIT_PRIORITY_CLASS != 0 && !priority
            || flags & LIMIT_JOB_TIME != 0 && flags & LIMIT_PRESERVE_JOB_TIME != 0
            || flags & LIMIT_SUBSET_AFFINITY != 0 && flags & LIMIT_AFFINITY == 0
        {
            return Err(Status::INVALID_PARAMETER);
        }
        // 工作集的上下限要 SeIncreaseBasePriority（JB/set_1）
        if flags & LIMIT_WORKINGSET != 0 {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        let mut state = self.state();
        if class == EXTENDED_LIMITS {
            state.limits.copy_from_slice(given);
        } else {
            state.limits[..BASIC_SIZE].copy_from_slice(given);
        }
        for member in &state.members {
            (member.tie)(flags & LIMIT_KILL_ON_JOB_CLOSE != 0);
        }
        Ok(flags & !KEPT)
    }

    /// 以后有进程进来、走了都告诉这个端口。已经有一个的 C000000D（JB/port_again）；空的是不要了（文档：Windows 8 起可以）
    pub fn set_port(&self, port: Option<(Arc<Port>, u64)>) -> Result<(), Status> {
        let mut state = self.state();
        if state.port.is_some() && port.is_some() {
            return Err(Status::INVALID_PARAMETER);
        }
        state.port = port;
        Ok(())
    }

    /// 最后一个句柄关了。说了「关了就结束」的，里面的都结束，退出码 0（JB/close_last）；没说的接着跑（JB/close_plain）
    fn close(&self) {
        let kill = {
            let mut state = self.state();
            state.closed = true;
            state.flags() & LIMIT_KILL_ON_JOB_CLOSE != 0
        };
        if kill {
            self.terminate(0);
        }
    }
}

impl<P: Process> State<P> {
    fn flags(&self) -> u32 {
        number(&self.limits, 16)
    }
    /// 里面的，作业被结束时在的不算了
    fn staying(&self) -> impl Iterator<Item = &Member<P>> {
        self.members.iter().filter(|member| !member.ended)
    }
    /// 文档「JOBOBJECT_ASSOCIATE_COMPLETION_PORT」：键是程序给的，传了多少字节那一格是哪种，OVERLAPPED 那一格是进程号
    fn tell(&self, what: u32, id: u32) {
        if let Some((port, key)) = &self.port {
            port.post(Packet { key: *key, value: id.into(), status: Status::SUCCESS, information: what.into() });
        }
    }
    /// JOBOBJECT_BASIC_ACCOUNTING_INFORMATION。因为超限被结束的没有过；缺页没数
    fn accounting(&self) -> Vec<u8> {
        let mut used = self.gone;
        for times in self.members.iter().filter_map(|m| m.process.times()) {
            used.kernel += times.kernel;
            used.user += times.user;
        }
        let times = [used.user, used.kernel, used.user, used.kernel];
        let counts = [0, self.total, self.staying().count() as u32, 0];
        let mut out: Vec<u8> = times.iter().flat_map(|t| t.to_le_bytes()).collect();
        out.extend(counts.iter().flat_map(|c| c.to_le_bytes()));
        out
    }
}

/// 句柄指着的作业：这个丢掉了就是最后一个句柄关了。作业本身还在，直到里面的进程都走了（文档「Job Objects」）
pub struct Held<P: Process> {
    pub job: Arc<Job<P>>,
    pub(crate) security: Secured,
}

impl<P: Process> Held<P> {
    pub fn new() -> Held<P> {
        let job = Arc::new(Job::new());
        P::keep_job(&job);
        Held { job, security: Secured::default() }
    }
}

impl<P: Process> Default for Held<P> {
    fn default() -> Self {
        Held::new()
    }
}

impl<P: Process> Drop for Held<P> {
    fn drop(&mut self) {
        self.job.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32};

    /// 假进程：号、退出码、那边听到的「跟着结束」
    #[derive(Default)]
    struct Fake {
        id: u32,
        code: Mutex<Option<u32>>,
        /// 叫它结束，要过一会儿才走
        slow: bool,
        kill: Arc<AtomicBool>,
        /// 进来的那一下就听到的
        told: AtomicBool,
        joined: AtomicU32,
    }
    fn fake(id: u32) -> Arc<Fake> {
        Arc::new(Fake { id, ..Fake::default() })
    }
    impl Process for Fake {
        fn is_this_process(&self) -> bool {
            false
        }
        fn id(&self) -> u32 {
            self.id
        }
        fn exit_code(&self) -> Option<u32> {
            *self.code.lock().unwrap()
        }
        fn end(&self, code: u32) -> Result<(), Status> {
            if !self.slow {
                self.code.lock().unwrap().get_or_insert(code);
            }
            Ok(())
        }
        fn times(&self) -> Option<Times> {
            Some(Times { kernel: 1, user: 10, ..Times::default() })
        }
        fn join_job(&self, _: u64, together: bool) -> Result<Tie, Status> {
            self.joined.fetch_add(1, Ordering::Relaxed);
            let kill = Arc::clone(&self.kill);
            kill.store(together, Ordering::Relaxed);
            self.told.store(together, Ordering::Relaxed);
            Ok(Box::new(move |on| kill.store(on, Ordering::Relaxed)))
        }
    }
    fn extended(flags: u32, active: u32) -> [u8; EXTENDED_SIZE] {
        let mut out = [0; EXTENDED_SIZE];
        out[16..20].copy_from_slice(&flags.to_le_bytes());
        out[40..44].copy_from_slice(&active.to_le_bytes());
        out
    }
    /// (一共、还在、单子)
    fn counts(job: &Job<Fake>) -> (u32, u32, Vec<u8>) {
        let a = job.query(ACCOUNTING, 48).unwrap();
        (number(&a, 36), number(&a, 40), job.query(PROCESS_LIST, 8 + 8 * 4).unwrap())
    }

    /// JB/one、message_*、after_quit、assign_exited、assign_again
    #[test]
    fn processes_come_and_go_and_the_port_hears() {
        let held = Held::<Fake>::new();
        let (job, port) = (&held.job, Arc::new(Port::default()));
        job.set_port(Some((Arc::clone(&port), 0x77))).unwrap();
        assert_eq!(job.set_port(Some((Arc::clone(&port), 1))), Err(Status::INVALID_PARAMETER));
        let one = fake(8);
        job.assign(Arc::clone(&one)).unwrap();
        job.assign(Arc::clone(&one)).unwrap();
        assert_eq!(one.joined.load(Ordering::Relaxed), 1);
        assert_eq!(counts(job), (1, 1, [&[1, 0, 0, 0, 1, 0, 0, 0][..], &8u64.to_le_bytes()].concat()));
        assert!(job.contains(&one) && !job.contains(&fake(12)));
        one.end(7).unwrap();
        assert!(job.settle());
        assert_eq!(counts(job), (1, 0, vec![0; 8]));
        let heard: Vec<_> = port.take(9).iter().map(|p| (p.information, p.value, p.key)).collect();
        assert_eq!(heard, [(6, 8, 0x77), (7, 8, 0x77), (4, 0, 0x77)]);
        assert_eq!(job.assign(one), Err(Status::ACCESS_DENIED));
        // 用过的 CPU 走了也算
        assert_eq!(job.query(ACCOUNTING, 48).unwrap()[..16], [10u64.to_le_bytes(), 1u64.to_le_bytes()].concat());
        let two = fake(16);
        job.assign(Arc::clone(&two)).unwrap();
        two.end(0xC000_0005).unwrap();
        job.settle();
        assert_eq!(port.take(9)[1].information, 8, "没接住的异常");
    }

    /// JB/limit_*、break_*
    #[test]
    fn limits_decide_who_may_come_in() {
        let held = Held::<Fake>::new();
        let job = &held.job;
        assert_eq!(job.set(EXTENDED_LIMITS, &extended(LIMIT_ACTIVE_PROCESS, 1)), Ok(0));
        job.assign(fake(4)).unwrap();
        assert_eq!(job.assign(fake(8)), Err(Status::QUOTA_EXCEEDED));
        assert_eq!(job.admit(fake(8), false), Err(Status::QUOTA_EXCEEDED));
        assert_eq!(job.admit(fake(8), true), Err(Status::ACCESS_DENIED));
        job.set(EXTENDED_LIMITS, &extended(LIMIT_BREAKAWAY_OK, 0)).unwrap();
        job.admit(fake(8), true).unwrap();
        assert_eq!(counts(job).0, 1);
        job.admit(fake(8), false).unwrap();
        assert_eq!(counts(job).0, 2);
        job.set(EXTENDED_LIMITS, &extended(LIMIT_SILENT_BREAKAWAY_OK, 0)).unwrap();
        job.admit(fake(12), false).unwrap();
        assert_eq!(counts(job).0, 2);
    }

    /// PL/job_ended、job_ended_just_now、job_ended_takes_new：结束作业的时候里面的正在开子进程，新开的进不来；
    /// 名单马上就空了，等里面的都走掉，放新的照样行
    #[test]
    fn nothing_slips_into_a_job_that_is_being_ended() {
        let held = Held::<Fake>::new();
        let job = &held.job;
        job.set(EXTENDED_LIMITS, &extended(LIMIT_KILL_ON_JOB_CLOSE, 0)).unwrap();
        let (quick, slow) = (fake(4), Arc::new(Fake { id: 8, slow: true, ..Fake::default() }));
        job.assign(Arc::clone(&quick)).unwrap();
        job.assign(Arc::clone(&slow)).unwrap();
        job.terminate(9);
        assert_eq!((quick.exit_code(), slow.exit_code()), (Some(9), None));
        assert_eq!(counts(job), (2, 0, vec![0; 8]));
        assert!(!job.list_is_short(PROCESS_LIST, 16));
        let late = fake(12);
        assert_eq!(job.admit(Arc::clone(&late), false), Err(Status::PROCESS_IS_TERMINATING));
        assert_eq!(job.assign(Arc::clone(&late)), Err(Status::PROCESS_IS_TERMINATING));
        assert_eq!((late.exit_code(), late.kill.load(Ordering::Relaxed)), (None, false), "它自己接着跑");
        slow.code.lock().unwrap().get_or_insert(9);
        job.assign(Arc::clone(&late)).unwrap();
        assert!(job.settle());
        assert_eq!((late.exit_code(), counts(job).1), (None, 1));
    }

    /// PL/job_owner_exits：进来的那一下就知道要跟着结束。PL/job_full：满了没进来的，不跟着
    #[test]
    fn a_newcomer_knows_at_once_whether_to_end_together() {
        let held = Held::<Fake>::new();
        held.job.set(EXTENDED_LIMITS, &extended(LIMIT_KILL_ON_JOB_CLOSE | LIMIT_ACTIVE_PROCESS, 1)).unwrap();
        let (one, two) = (fake(4), fake(8));
        held.job.assign(Arc::clone(&one)).unwrap();
        assert!(one.told.load(Ordering::Relaxed) && one.kill.load(Ordering::Relaxed));
        assert_eq!(held.job.assign(Arc::clone(&two)), Err(Status::QUOTA_EXCEEDED));
        assert!(!two.kill.load(Ordering::Relaxed), "没进来的收回了");
        drop(held);
        assert_eq!((one.exit_code(), two.exit_code()), (Some(0), None));
    }

    /// JB/close_plain、close_last、terminate_code
    #[test]
    fn closing_the_last_handle_ends_them_only_when_asked() {
        let one = fake(4);
        let held = Held::<Fake>::new();
        held.job.assign(Arc::clone(&one)).unwrap();
        assert!(!one.kill.load(Ordering::Relaxed));
        let job = Arc::clone(&held.job);
        drop(held);
        assert_eq!(one.exit_code(), None);
        assert!(job.settle(), "里面还有人，作业还在");
        job.terminate(34);
        assert_eq!(one.exit_code(), Some(34));
        assert!(!job.settle());

        let (two, held) = (fake(8), Held::<Fake>::new());
        held.job.assign(Arc::clone(&two)).unwrap();
        assert_eq!(
            held.job.set(EXTENDED_LIMITS, &extended(LIMIT_KILL_ON_JOB_CLOSE | 0x200, 0)),
            Ok(0x200),
            "内存的只记着"
        );
        assert!(two.kill.load(Ordering::Relaxed), "那边知道了");
        drop(held);
        assert_eq!(two.exit_code(), Some(0));
    }

    /// JB/query_*、set_*、fresh_limits
    #[test]
    fn classes_and_lengths_answer_like_windows() {
        let held = Held::<Fake>::new();
        let job = &held.job;
        let query = |class, length| job.query(class, length).map(|b| b.len());
        for (class, size) in [(1, 48), (2, 64), (4, 4), (6, 4), (8, 96), (9, 144), (15, 8)] {
            assert_eq!(query(class, size), Ok(size as usize));
            assert_eq!(query(class, size - 1), Err(Status::INFO_LENGTH_MISMATCH));
            assert_eq!(query(class, size + 1), Err(Status::INFO_LENGTH_MISMATCH));
        }
        assert_eq!((query(3, 16), query(3, 8)), (Ok(8), Err(Status::INFO_LENGTH_MISMATCH)));
        for class in [0, 7, 99] {
            assert_eq!(query(class, 8), Err(Status::INVALID_INFO_CLASS));
        }
        let fresh = job.query(9, 144).unwrap();
        assert_eq!((number(&fresh, 16), number(&fresh, 40), number(&fresh, 56), number(&fresh, 60)), (0, 0, 32, 5));
        let set = |class, given: &[u8]| job.set(class, given).map(drop);
        for (flags, extended_ok, basic_ok) in [
            (0x2000, true, false),
            (0x8000, false, false),
            (0x800, true, false),
            (8, true, true),
            (0x4000, false, false),
        ] {
            let given = extended(flags, 3);
            let want = |ok: bool| if ok { Ok(()) } else { Err(Status::INVALID_PARAMETER) };
            assert_eq!(set(9, &given), want(extended_ok), "{flags:x}");
            assert_eq!(set(2, &given[..64]), want(basic_ok), "{flags:x}");
        }
        assert_eq!(set(9, &extended(1, 0)), Err(Status::PRIVILEGE_NOT_HELD));
        assert_eq!(set(9, &[0; 143]), Err(Status::INFO_LENGTH_MISMATCH));
        assert_eq!(
            (set(1, &[0; 48]), set(99, &[0; 48])),
            (Err(Status::INVALID_INFO_CLASS), Err(Status::INVALID_INFO_CLASS))
        );
        assert_eq!((set(6, &[1, 0, 0, 0]), set(6, &[2, 0, 0, 0])), (Ok(()), Err(Status::INVALID_PARAMETER)));
        set(4, &[0xff, 0, 0, 0]).unwrap();
        assert_eq!(job.query(4, 4).unwrap(), [0xff, 0, 0, 0]);
    }
}
