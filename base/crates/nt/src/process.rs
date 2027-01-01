// SPDX-License-Identifier: LGPL-2.1-or-later
//! 结束程序：`NtTerminateProcess`；打开进程 `NtOpenProcess`、列进程（`NtQuerySystemInformation` 第 5 类），v5-21。

use crate::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::{Host, Object, Status};
use std::sync::{Mutex, OnceLock, PoisonError};

/// 文档「Process Security and Access Rights」。
pub const PROCESS_TERMINATE: u32 = 0x1;

/// 往里头建线程（文档「CreateRemoteThread」）
pub const PROCESS_CREATE_THREAD: u32 = 0x2;
pub const PROCESS_VM_OPERATION: u32 = 0x8;
pub const PROCESS_VM_READ: u32 = 0x10;
pub const PROCESS_DUP_HANDLE: u32 = 0x40;
pub const PROCESS_QUERY_INFORMATION: u32 = 0x400;
pub const PROCESS_SUSPEND_RESUME: u32 = 0x800;
pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

/// 程序看到的进程号：Mac 的进程号乘 4（ADR 0196）。
/// - 真 Windows 的进程号不是 0、是 4 的倍数（`q_info.h` 的 `pid_by_four`），和线程号用同一套号（线程号跳过它，[`crate::thread`]）；
/// - 乘 4 以后，同时跑的几个底座程序各不相同：程序常拿进程号起临时文件夹、管道的名字，不用另开一个发号的进程；
/// - Mac 的进程号是 `pid_t`，实际不到十万，乘 4 放得进 32 位；万一放不下，只留低 32 位里 4 的倍数，再不行给 4。
pub fn this_id() -> u32 {
    id_from_mac(std::process::id())
}
/// Mac 进程号是 `mac` 的底座进程，程序看到的进程号
pub fn id_from_mac(mac: u32) -> u32 {
    match mac.wrapping_mul(4) {
        0 => 4,
        id => id,
    }
}

/// 反过来：程序看到的进程号是 `id` 的底座进程，Mac 的进程号
pub fn mac_from_id(id: u32) -> u32 {
    id / 4
}

/// 开进程要的权限（文档「Process Security and Access Rights」），指定父进程时查它（文档「UpdateProcThreadAttribute」的
/// PROC_THREAD_ATTRIBUTE_PARENT_PROCESS）
pub const PROCESS_CREATE_PROCESS: u32 = 0x80;

static PARENT: OnceLock<u32> = OnceLock::new();

/// 谁开的这个进程（文档「PROCESS_BASIC_INFORMATION」的 InheritedFromUniqueProcessId）。父进程没了以后还是它的号
/// （真 Windows：parent.c 的 `orphan`）。不是底座进程开的，是 Mac 上开它的那个：打开它答没有这个进程，和父进程已经没了一样
pub fn parent_id() -> u32 {
    *PARENT.get_or_init(|| id_from_mac(std::os::unix::process::parent_id()))
}
/// 底座进程开的：开它的那边说是谁。要在程序跑起来以前说
pub fn set_parent_id(id: u32) {
    let _ = PARENT.set(id);
}

/// 一个进程的四个时间，Windows 的系统时间、100 纳秒为单位
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Times {
    pub created: u64,
    pub exited: u64,
    pub kernel: u64,
    pub user: u64,
}

/// 句柄指着的一个进程。
pub trait Process {
    fn is_this_process(&self) -> bool;
    /// 进程号（程序看到的，[`this_id`] 的那种）。
    fn id(&self) -> u32 {
        this_id()
    }
    /// 谁开的它（[`parent_id`]）
    fn parent(&self) -> u32 {
        parent_id()
    }
    /// 结束了的退出码；还在跑、或者不知道的是 `None`（ADR 0211：子进程结束时由那边交回完整的 32 位）。
    fn exit_code(&self) -> Option<u32> {
        None
    }
    /// 它怎么跑（优先级类别、处理器掩码这些）：在跑的问它自己，结束了的、问不到的（正在结束）是最后知道的样子。
    /// 这个进程自己的在 [`crate::tuning::PROCESS`]
    fn look(&self) -> crate::tuning::Look {
        crate::tuning::Look::NEW
    }
    /// 结束了的进程换了类别（[`crate::tuning::Look::with_class`]）：记在这个对象上
    fn keep_look(&self, look: crate::tuning::Look) {
        let _ = look;
    }
    /// 结束了的进程一共用过多少；还在跑的问它自己，是 `None`
    fn spent(&self) -> Option<crate::info::Spent> {
        None
    }
    /// 启动时的映像（Windows 的路径）。不知道的、这个进程自己的是 `None`，后者由调用方另外知道
    fn image(&self) -> Option<String> {
        None
    }
    /// 进程号是 `id` 的别的进程的映像（查系统的第 88 类）。没有这个进程的是 `None`
    fn image_by_id(id: u32) -> Option<String>
    where
        Self: Sized,
    {
        let _ = id;
        None
    }
    /// 它的 PEB 在它那边的哪个地址（别的进程，ADR 0211）；这个进程自己的由调用方另外知道。
    fn peb(&self) -> u64 {
        0
    }
    /// 指着这个进程自己的：复制当前进程的伪句柄时用（ADR 0171）。给不了的（测试里只用别的进程的）是 `None`，复制时答没做
    fn this() -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
    /// 它什么时候开始、什么时候结束的（还在跑是 0）、用了多少内核和用户 CPU 时间（文档「GetProcessTimes」）。
    /// 这个进程自己的由调用方另外知道；问不到的是 `None`
    fn times(&self) -> Option<Times> {
        None
    }
    /// 进程号是 `id` 的别的进程（`NtOpenProcess`）。没有这个进程、打不开别的进程的（测试）是 `None`
    fn by_id(id: u32) -> Option<Self>
    where
        Self: Sized,
    {
        let _ = id;
        None
    }
    /// 它进了这个进程的第 `job` 个作业（[`crate::job::Job::serial`]）：告诉它自己。`together`：建作业的没了它要不要跟着结束。
    /// 答的那个用来以后改这一条，丢掉就是不在里面了
    fn join_job(&self, job: u64, together: bool) -> Result<crate::job::Tie, Status> {
        let _ = (job, together);
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 它的令牌现在的样子（照抄的一份，`NtOpenProcessToken` 打开别的进程的）
    fn token(&self) -> Result<crate::token::Token, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 它这个对象的描述符放在哪；`None` 是这里没有地方放
    fn security(&self) -> Option<&crate::security::Secured> {
        None
    }
    /// 它在不在随便哪个作业里（文档「IsProcessInJob」的 JobHandle 是空的）
    fn in_a_job(&self) -> Result<bool, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    /// 文档「QueryInformationJobObject」：空句柄问当前进程最里层的作业。
    fn current_job(_class: u32, _length: u32) -> Result<(Vec<u8>, bool), Status> {
        Err(Status::INVALID_HANDLE)
    }
    /// 新建了一个作业：句柄都关了、里面还有进程时，要有人拿着它
    fn keep_job(job: &std::sync::Arc<crate::job::Job<Self>>)
    where
        Self: Sized,
    {
        let _ = job;
    }
    /// 结束别的进程，退出码是 `code`。已经结束的返回 [`Status::PROCESS_IS_TERMINATING`]，退出码不变。
    fn end(&self, code: u32) -> Result<(), Status>;
}

/// 正在运行的这个进程能对自己做的事。
pub trait ThisProcess {
    /// 结束别的线程，退出码都是 `code`；等它们都结束了才返回。
    fn end_other_threads(&self, code: u32);
    fn exit(&self, code: u32) -> !;
}

/// 这个进程收尾收到哪一步了。
#[derive(Debug, Default)]
pub struct Ending {
    /// 结束了别的线程的：退出码、是哪条线程做的
    others_ended_with: Mutex<Option<(u32, u64)>>,
}
impl Ending {
    /// 别的线程都算结束了以后，线程 `thread` 还是自己走到了头：它的退出码。真 Windows 上那一刻它就没了，退出码是那时给的
    /// （chromium/xthread.c 的 `given_while_exiting`：ExitProcess(66) 时刚开跑的线程也是 66；宿主还叫不停它们，借来的 ntdll 看到进程
    /// 在收尾就让它带着 0 结束）。没到那一步的、做这件事的那条线程自己是 None
    pub fn code_of(&self, thread: u64) -> Option<u32> {
        let ended = self.others_ended_with.lock().unwrap_or_else(PoisonError::into_inner);
        ended.filter(|&(_, by)| by != thread).map(|(code, _)| code)
    }

    /// 别的线程都结束了，只剩收尾的这一条：新的线程开不出来了（真 Windows 的 `Exiting/new_thread`）
    pub fn begun(&self) -> bool {
        self.others_ended_with.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }
}

/// `NtTerminateProcess`。文档「ZwTerminateProcess function (ntddk.h)」。结束的是自己时不返回。
///
/// 句柄是 NULL 时文档只说可以不给。真 Windows 上（NtTerminateProcess/null_*）：第一次结束别的线程，自己接着跑；
/// 第二次连自己也结束，整个进程的退出码是**第一次**给的。
pub fn terminate<H: Host>(
    handles: &Handles<Object<H>>,
    ending: &Ending,
    this: &impl ThisProcess,
    process: Handle,
    code: u32,
) -> Status {
    match process {
        0 => {
            // 先记下再动手，不拿着锁：别的线程可能正好也走到这里
            let first = {
                let mut ended = ending.others_ended_with.lock().unwrap_or_else(PoisonError::into_inner);
                let first = ended.map(|(first, _)| first);
                ended.get_or_insert((code, crate::thread::Thread::current().map_or(0, |me| me.id())));
                first
            };
            match first {
                Some(first) => this.exit(first),
                None => this.end_other_threads(code),
            }
            Status::SUCCESS
        }
        CURRENT_PROCESS => this.exit(code),
        CURRENT_THREAD => Status::OBJECT_TYPE_MISMATCH,
        handle => match handles.get(handle) {
            Err(status) => status,
            // 先看权限，再看是不是已经结束（NtTerminateProcess/already_exited_no_access）
            Ok(Opened { object: Object::Process(_), access }) if access & PROCESS_TERMINATE == 0 => {
                Status::ACCESS_DENIED
            }
            Ok(Opened { object: Object::Process(p), .. }) if p.is_this_process() => this.exit(code),
            Ok(Opened { object: Object::Process(p), .. }) => p.end(code).err().unwrap_or(Status::SUCCESS),
            Ok(_) => Status::OBJECT_TYPE_MISMATCH,
        },
    }
}

/// 句柄是不是指着这个进程，`access` 里的权限有没有一个。
///
/// 动别的进程的内存还没做，返回 [`Status::NOT_IMPLEMENTED`]。
pub fn check_is_this<H: Host>(handles: &Handles<Object<H>>, process: Handle, access: u32) -> Result<(), Status> {
    match which(handles, process, access)? {
        None => Ok(()),
        Some(_) => Err(Status::NOT_IMPLEMENTED),
    }
}

/// 句柄指着哪个进程：这个进程自己是 `None`，别的进程（子进程，ADR 0211）是它。权限不够、不是进程的错误和 [`check_is_this`] 一样。
pub fn which<H: Host>(
    handles: &Handles<Object<H>>,
    process: Handle,
    access: u32,
) -> Result<Option<std::sync::Arc<H::Process>>, Status> {
    match process {
        CURRENT_PROCESS => Ok(None),
        CURRENT_THREAD => Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            Opened { object: Object::Process(_), access: has } if has & access == 0 => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Process(p), .. } if p.is_this_process() => Ok(None),
            Opened { object: Object::Process(p), .. } => Ok(Some(p)),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
}

/// `NtOpenProcess` 打开哪个进程（文档「NtOpenProcess」：CLIENT_ID 和 OBJECT_ATTRIBUTES 里的名字二选一）。真 Windows（`q_process.h`）：
/// - 两样都不给、两样都给都答 C0000030（`no_cid_no_name`、`cid_and_name`）；只给名字的还没做；
/// - 进程号不存在、是 0（空闲进程，打不开）答 C000000B（`no_such_pid`、`pid_zero`）；
/// - 进程号对、线程号不是这个进程的线程也答 C000000B（`self_wrong_thread`），线程号是 0 不看；
/// - 这里只管这个进程自己（别的进程由调用方先按进程号找，[`Process::by_id`]，找不到才来这里答 C000000B）；`thread_here` 问这个线程号是不是这个进程的。
pub fn open_target(
    client: Option<(u64, u64)>,
    named: bool,
    this: u32,
    thread_here: impl Fn(u64) -> bool,
) -> Result<(), Status> {
    match (client, named) {
        (None, false) | (Some(_), true) => Err(Status::INVALID_PARAMETER_MIX),
        (None, true) => Err(Status::NOT_IMPLEMENTED),
        (Some((process, _)), false) if process != u64::from(this) => Err(Status::INVALID_CID),
        (Some((_, thread)), false) if thread != 0 && !thread_here(thread) => Err(Status::INVALID_CID),
        _ => Ok(()),
    }
}

/// 打开进程给的权限：什么都不要答 C0000022（`self_no_access`），MAXIMUM_ALLOWED 给全部权限（`self_maximum_allowed`），
/// 能查的也能有限地查（chromium/sdbits.c 的 `open_process`）。
pub fn open_access(access: u32) -> Result<u32, Status> {
    match access {
        0 => Err(Status::ACCESS_DENIED),
        a => Ok(crate::security::PROCESS.opened(a)),
    }
}

/// 列进程时的一个进程。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    pub id: u32,
    /// 谁开的它（文档「PROCESSENTRY32」的 th32ParentProcessID）
    pub parent: u32,
    /// 文件名（不带文件夹），UTF-16；空闲进程是空的
    pub name: Vec<u16>,
    pub threads: Vec<ListedThread>,
    pub figures: Figures,
}

/// 它的一条线程：号、从哪跑起、TEB 在哪，时间（100 纳秒），现在的和基本的优先级，在跑没有、停着没有
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListedThread {
    pub id: u64,
    pub start: u64,
    pub teb: u64,
    pub created: u64,
    pub kernel: u64,
    pub user: u64,
    pub priority: i32,
    pub base: i32,
    pub running: bool,
    pub suspended: bool,
}

impl ListedThread {
    pub fn to_words(self) -> [u64; 8] {
        let small = u64::from(self.priority as u8)
            | u64::from(self.base as u8) << 8
            | u64::from(self.running) << 16
            | u64::from(self.suspended) << 17;
        [self.id, self.start, self.teb, self.created, self.kernel, self.user, small, 0]
    }

    pub fn from_words([id, start, teb, created, kernel, user, small, _]: [u64; 8]) -> ListedThread {
        let (priority, base) = ((small as u8).into(), ((small >> 8) as u8).into());
        let (running, suspended) = (small >> 16 & 1 != 0, small >> 17 & 1 != 0);
        ListedThread { id, start, teb, created, kernel, user, priority, base, running, suspended }
    }
}

/// 一个进程用了多少（任务管理器一类的整张表都靠它）：时间是 100 纳秒，`sequence` 是它的次序号，
/// 进程号会再用，认是不是同一个靠次序号
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Figures {
    pub created: u64,
    pub kernel: u64,
    pub user: u64,
    pub cycles: u64,
    pub sequence: u64,
    pub switches: u64,
    pub priority: u32,
    pub handles: u32,
    pub usage: crate::info::Usage,
    /// [`crate::traffic::Traffic::counters`]
    pub traffic: [u64; 6],
}

impl Figures {
    pub const WORDS: usize = 18;

    pub fn to_words(self) -> [u64; Self::WORDS] {
        let (u, [a, b, c, d, e, f]) = (self.usage, self.traffic);
        let small = u64::from(self.priority) << 32 | u64::from(self.handles);
        let Figures { created, kernel, user, cycles, sequence, switches, .. } = self;
        let times = [created, kernel, user, cycles, sequence, switches, small];
        let [t0, t1, t2, t3, t4, t5, t6] = times;
        let memory = [u.reserved, u.reserved_peak, u.resident, u.resident_peak, u.faults];
        let [m0, m1, m2, m3, m4] = memory;
        [t0, t1, t2, t3, t4, t5, t6, m0, m1, m2, m3, m4, a, b, c, d, e, f]
    }

    pub fn from_words(w: [u64; Self::WORDS]) -> Figures {
        let [created, kernel, user, cycles, sequence, switches, small, m0, m1, m2, m3, m4, a, b, c, d, e, f] = w;
        let usage = crate::info::Usage { reserved: m0, reserved_peak: m1, resident: m2, resident_peak: m3, faults: m4 };
        let (priority, handles) = ((small >> 32) as u32, small as u32);
        let traffic = [a, b, c, d, e, f];
        Figures { created, kernel, user, cycles, sequence, switches, priority, handles, usage, traffic }
    }
}

/// 文档「NtQuerySystemInformation」：SystemProcessInformation 是 5。
pub const SYSTEM_PROCESS_INFORMATION: u32 = 5;
/// 同一张表，每条线程多几格
pub const SYSTEM_EXTENDED_PROCESS_INFORMATION: u32 = 57;
/// 文档里 SYSTEM_PROCESS_INFORMATION 的大小（64 位）
const ENTRY: usize = 0x100;
/// 跟在后面的每个线程（文档没写，Wine 的头文件当线索：0x50 字节，ClientId 在第 0x28 字节；真 Windows 的 `process_own threads_follow=1`）
const THREAD: usize = 0x50;
/// 第 57 类的：后面多了栈的头尾、程序给的起点、TEB（proctable.c 的 `extended`）
const THREAD_EXTENDED: usize = 0x88;
/// 线程后面、名字前面还有一段：切换了几回（0x28）、共享内存的承诺量（0x158）、作业号（0x160）、次序号（0x168）。
/// 认是不是同一个进程的软件读次序号；没有这段，它读到的是后面的名字（proctable.c、procjob.c，2022、2025 一样）。
/// 承诺量和作业号没有记，空着
const MORE: usize = 0x170;

/// 第 5 类的答案，放在程序的 `at` 那里（名字的指针要指进去）。一条进程：固定的 0x100 字节，后面是线程一格一格，再后面是名字（带结尾的 0），
/// 每条从 8 的倍数开始（`process_walk aligned8=1`），最后一条的 NextEntryOffset 是 0。头一条是空闲进程（`process_first`：进程号 0、没有名字）。
pub fn process_list(at: u64, processes: &[Listed], extended: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut last = 0;
    let each = if extended { THREAD_EXTENDED } else { THREAD };
    for p in processes {
        let start = out.len();
        last = start;
        let more_at = ENTRY + each * p.threads.len();
        let name_at = start + more_at + MORE;
        let name_bytes = if p.name.is_empty() { 0 } else { 2 * p.name.len() + 2 };
        let size = (name_at + name_bytes).next_multiple_of(8) - start;
        out.resize(start + size, 0);
        let entry = &mut out[start..];
        let mut long = |o: usize, value: u64| entry[o..o + 8].copy_from_slice(&value.to_le_bytes());
        let (f, count) = (&p.figures, p.threads.len() as u64);
        long(0, size as u64 | count << 32);
        // 自己一个人用的内存、同时有过几条线程（高 32 位）
        long(0x08, f.usage.resident);
        long(0x10, count << 32);
        for (i, value) in [f.cycles, f.created, f.user, f.kernel].into_iter().enumerate() {
            long(0x18 + 8 * i, value);
        }
        if !p.name.is_empty() {
            let length = (2 * p.name.len()) as u64;
            long(0x38, length | (length + 2) << 16);
            long(0x40, at + name_at as u64);
        }
        long(0x48, f.priority.into());
        long(0x50, p.id.into());
        // 文档里紧跟在进程号后面的 Reserved2；kernel32 拿它填 th32ParentProcessID（parent.c 的 `listed=1`）
        long(0x58, p.parent.into());
        // 系统自己的两个（空闲、System）在第 0 个会话
        let session = if p.id > 4 { crate::names::SESSION } else { 0 };
        long(0x60, u64::from(f.handles) | u64::from(session) << 32);
        long(0x68, if extended { p.id.into() } else { 0 });
        let u = &f.usage;
        let memory = [u.reserved_peak, u.reserved, u.faults.min(u32::MAX.into()), u.resident_peak, u.resident];
        // 分页池、不分页池的四格没有；后三格是提交了多少、最多时多少、自己一个人用的
        let memory = memory.into_iter().chain([0; 4]).chain([u.resident, u.resident_peak, u.resident]);
        for (i, value) in memory.chain(f.traffic).enumerate() {
            long(0x70 + 8 * i, value);
        }
        for (i, t) in p.threads.iter().enumerate() {
            let o = ENTRY + each * i;
            // 线程的状态：在跑 2、等着 5；等什么：停着的 5、等别的 6（公开的 KTHREAD_STATE、KWAIT_REASON 编号，winternl.h）
            let (state, reason) = if t.running { (2, 0) } else { (5, if t.suspended { 5 } else { 6 }) };
            let values = [t.kernel, t.user, t.created, 0, t.start, p.id.into(), t.id];
            for (i, value) in values.into_iter().enumerate() {
                long(o + 8 * i, value);
            }
            long(o + 0x38, u64::from(t.priority as u32) | u64::from(t.base as u32) << 32);
            long(o + 0x40, state << 32);
            long(o + 0x48, reason);
            if extended {
                long(o + 0x60, t.start);
                long(o + 0x68, t.teb);
            }
        }
        long(more_at + 0x28, f.switches);
        long(more_at + 0x168, f.sequence);
        for (i, c) in p.name.iter().enumerate() {
            let o = name_at - start + 2 * i;
            entry[o..o + 2].copy_from_slice(&c.to_le_bytes());
        }
    }
    if !out.is_empty() {
        out[last..last + 4].copy_from_slice(&0u32.to_le_bytes());
    }
    out
}

/// 停环境、注销时由系统结束的程序，退出码是这个（DBG_TERMINATE_PROCESS）。来源是几份第三方报告，不是微软文档，注销在 CI 上问不到：
/// <https://github.com/herdrdev/herdr/issues/5013>、MATLAB Answers 234870。
/// 不能是 0：开它的程序见 0 就当它做成了，去删原件
pub const ENDED_WITH_SESSION: u32 = 0x4001_0004;

/// Windows 的退出码有 32 位，Mac 的只有 8 位。截短以后不能把失败变成成功：低 8 位正好是 0 的（比如 0xC0001200）算 1。
/// [`ENDED_WITH_SESSION`] 除外：是人要它停，从 Mac 上开它的（`keainie run`）不当它失败；`start /wait` 把孩子的退出码带出来的也一样
pub fn mac_exit_code(code: u32) -> u8 {
    match code as u8 {
        _ if code == ENDED_WITH_SESSION => 0,
        0 if code != 0 => 1,
        low => low,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn process_ids_are_nonzero_multiples_of_four() {
        for mac in [1, 2, 99_999, 0x4000_0000, 0x4000_0001] {
            let id = super::id_from_mac(mac);
            assert!(id != 0 && id.is_multiple_of(4), "{mac} → {id}");
        }
        assert_eq!(super::id_from_mac(500), 2000);
        assert_eq!(super::this_id(), std::process::id() * 4);
    }

    use crate::Status;

    /// 别的线程都算结束了以后才走到头的，退出码是那时给的；做这件事的那条线程、还没到那一步的照自己的
    #[test]
    fn threads_that_outlive_their_end_get_its_code() {
        let ending = super::Ending::default();
        assert_eq!(ending.code_of(8), None);
        *ending.others_ended_with.lock().unwrap() = Some((66, 4));
        assert_eq!((ending.code_of(8), ending.code_of(4)), (Some(66), None));
    }

    // 真 Windows 的 NtOpenProcess/*（q_process.h）
    #[test]
    fn opening_a_process_like_windows() {
        let here = |t: u64| t == 12;
        assert_eq!(super::open_target(Some((400, 0)), false, 400, here), Ok(()));
        assert_eq!(super::open_target(Some((400, 12)), false, 400, here), Ok(()));
        assert_eq!(super::open_target(Some((400, 0x7fff_fff0)), false, 400, here), Err(Status::INVALID_CID));
        assert_eq!(super::open_target(Some((0x7fff_fff0, 0)), false, 400, here), Err(Status::INVALID_CID));
        assert_eq!(super::open_target(Some((0, 0)), false, 400, here), Err(Status::INVALID_CID));
        assert_eq!(super::open_target(None, false, 400, here), Err(Status::INVALID_PARAMETER_MIX));
        assert_eq!(super::open_target(Some((400, 0)), true, 400, here), Err(Status::INVALID_PARAMETER_MIX));
        assert_eq!(super::open_access(0), Err(Status::ACCESS_DENIED));
        assert_eq!(super::open_access(0x0200_0000), Ok(crate::duplicate::PROCESS_ALL_ACCESS));
        for (asked, given) in [(0x1000, 0x1000), (0x200, 0x2200), (0x400, 0x1400), (0x8000_0000, 0x2_1410)] {
            assert_eq!(super::open_access(asked), Ok(given));
        }
    }

    // 真 Windows 的 NtQuerySystemInformation/process_*：一条接一条、8 的倍数、名字在线程后面带结尾的 0、指针指进放答案的地方
    #[test]
    fn process_list_entries_follow_each_other() {
        let at = 0x10_0000;
        let usage = crate::info::Usage { reserved: 11, reserved_peak: 12, resident: 13, resident_peak: 14, faults: 15 };
        let traffic = [21, 22, 23, 24, 25, 26];
        let times = super::Figures {
            created: 1,
            kernel: 2,
            user: 3,
            cycles: 4,
            sequence: 5,
            switches: 6,
            ..Default::default()
        };
        let figures = super::Figures { priority: 8, handles: 9, usage, traffic, ..times };
        assert_eq!(super::Figures::from_words(figures.to_words()), figures);
        let thread =
            super::ListedThread { id: 404, priority: 10, base: 8, suspended: true, teb: 7, ..Default::default() };
        assert_eq!(super::ListedThread::from_words(thread.to_words()), thread);
        let all = [
            super::Listed { threads: vec![super::ListedThread::default(); 2], ..Default::default() },
            super::Listed {
                id: 400,
                parent: 396,
                name: "a.exe".encode_utf16().collect(),
                threads: [404, 408, 412].map(|id| super::ListedThread { id, base: 8, ..Default::default() }).into(),
                figures,
            },
        ];
        let out = super::process_list(at, &all, false);
        let u32_at = |o: usize| u32::from_le_bytes(out[o..o + 4].try_into().unwrap());
        let u64_at = |o: usize| u64::from_le_bytes(out[o..o + 8].try_into().unwrap());
        let first = u32_at(0) as usize;
        assert_eq!(first, 0x100 + 2 * 0x50 + 0x170);
        assert_eq!((u32_at(4), u64_at(0x40), u64_at(0x50)), (2, 0, 0));
        assert_eq!(first % 8, 0);
        // 第二条是最后一条
        assert_eq!((u32_at(first), u32_at(first + 4), u64_at(first + 0x50)), (0, 3, 400));
        assert_eq!(&out[first + 0x38..first + 0x3c], &[10, 0, 12, 0]);
        let name = (u64_at(first + 0x40) - at) as usize;
        assert_eq!(name, first + 0x100 + 3 * 0x50 + 0x170);
        // 各栏在哪（proctable.c 的 `five`）
        let fields = [0x18, 0x20, 0x28, 0x30, 0x48, 0x58].map(|o| u64_at(first + o));
        assert_eq!(fields, [4, 1, 3, 2, 8, 396]);
        assert_eq!((u32_at(first + 0x60), u32_at(first + 0x64)), (9, crate::names::SESSION));
        let memory = [0x70, 0x78, 0x80, 0x88, 0x90, 0xb8, 0xc0, 0xc8].map(|o| u64_at(first + o));
        assert_eq!(memory, [12, 11, 15, 14, 13, 13, 14, 13]);
        assert_eq!([0xd0, 0xd8, 0xe0, 0xe8, 0xf0, 0xf8].map(|o| u64_at(first + o)), traffic);
        assert_eq!((u64_at(name - 0x170 + 0x28), u64_at(name - 8)), (6, 5));
        let wide = super::process_list(at, &all, true);
        assert_eq!(wide.len() - out.len(), 5 * 0x38);
        assert_eq!(&out[name..name + 12], &[b'a', 0, b'.', 0, b'e', 0, b'x', 0, b'e', 0, 0, 0]);
        for (i, thread) in [404u64, 408, 412].into_iter().enumerate() {
            assert_eq!(
                (u64_at(first + 0x100 + 0x50 * i + 0x28), u64_at(first + 0x100 + 0x50 * i + 0x30)),
                (400, thread)
            );
        }
        assert_eq!(out.len() % 8, 0);
        assert!(out.len() >= name + 12);
    }

    #[test]
    fn a_failure_never_looks_like_success_on_the_mac() {
        for (windows, mac) in
            [(0, 0), (3, 3), (0x1234, 0x34), (0xC000_0005, 5), (0x100, 1), (0xC000_1200, 1), (0x4001_0004, 0)]
        {
            assert_eq!(super::mac_exit_code(windows), mac, "{windows:#x}");
        }
    }
}
