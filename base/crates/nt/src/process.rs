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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: u32,
    /// 谁开的它（文档「PROCESSENTRY32」的 th32ParentProcessID）
    pub parent: u32,
    /// 文件名（不带文件夹），UTF-16；空闲进程是空的
    pub name: Vec<u16>,
    /// 它的线程号
    pub threads: Vec<u64>,
}

/// 文档「NtQuerySystemInformation」：SystemProcessInformation 是 5。
pub const SYSTEM_PROCESS_INFORMATION: u32 = 5;
/// 文档里 SYSTEM_PROCESS_INFORMATION 的大小（64 位）
const ENTRY: usize = 0x100;
/// 跟在后面的每个线程（文档没写，Wine 的头文件当线索：0x50 字节，ClientId 在第 0x28 字节；真 Windows 的 `process_own threads_follow=1`）
const THREAD: usize = 0x50;

/// 第 5 类的答案，放在程序的 `at` 那里（名字的指针要指进去）。一条进程：固定的 0x100 字节，后面是线程一格一格，再后面是名字（带结尾的 0），
/// 每条从 8 的倍数开始（`process_walk aligned8=1`），最后一条的 NextEntryOffset 是 0。头一条是空闲进程（`process_first`：进程号 0、没有名字）。
pub fn process_list(at: u64, processes: &[Listed]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut last = 0;
    for p in processes {
        let start = out.len();
        last = start;
        let name_at = start + ENTRY + THREAD * p.threads.len();
        let name_bytes = if p.name.is_empty() { 0 } else { 2 * p.name.len() + 2 };
        let size = (name_at + name_bytes).next_multiple_of(8) - start;
        out.resize(start + size, 0);
        let entry = &mut out[start..];
        entry[0..4].copy_from_slice(&(size as u32).to_le_bytes());
        entry[4..8].copy_from_slice(&(p.threads.len() as u32).to_le_bytes());
        if !p.name.is_empty() {
            let length = (2 * p.name.len()) as u16;
            entry[0x38..0x3a].copy_from_slice(&length.to_le_bytes());
            entry[0x3a..0x3c].copy_from_slice(&(length + 2).to_le_bytes());
            entry[0x40..0x48].copy_from_slice(&(at + name_at as u64).to_le_bytes());
            for (i, c) in p.name.iter().enumerate() {
                let o = name_at - start + 2 * i;
                entry[o..o + 2].copy_from_slice(&c.to_le_bytes());
            }
        }
        entry[0x50..0x58].copy_from_slice(&u64::from(p.id).to_le_bytes());
        // 文档里紧跟在进程号后面的 Reserved2；kernel32 拿它填 th32ParentProcessID（parent.c 的 `listed=1`）
        entry[0x58..0x60].copy_from_slice(&u64::from(p.parent).to_le_bytes());
        for (i, &thread) in p.threads.iter().enumerate() {
            let o = ENTRY + THREAD * i + 0x28;
            entry[o..o + 8].copy_from_slice(&u64::from(p.id).to_le_bytes());
            entry[o + 8..o + 16].copy_from_slice(&thread.to_le_bytes());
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
        let all = [
            super::Listed { id: 0, parent: 0, name: vec![], threads: vec![0, 0] },
            super::Listed {
                id: 400,
                parent: 396,
                name: "a.exe".encode_utf16().collect(),
                threads: vec![404, 408, 412],
            },
        ];
        let out = super::process_list(at, &all);
        let u32_at = |o: usize| u32::from_le_bytes(out[o..o + 4].try_into().unwrap());
        let u64_at = |o: usize| u64::from_le_bytes(out[o..o + 8].try_into().unwrap());
        let first = u32_at(0) as usize;
        assert_eq!(first, 0x100 + 2 * 0x50);
        assert_eq!((u32_at(4), u64_at(0x40), u64_at(0x50)), (2, 0, 0));
        assert_eq!(first % 8, 0);
        // 第二条是最后一条
        assert_eq!((u32_at(first), u32_at(first + 4), u64_at(first + 0x50)), (0, 3, 400));
        assert_eq!(&out[first + 0x38..first + 0x3c], &[10, 0, 12, 0]);
        let name = (u64_at(first + 0x40) - at) as usize;
        assert_eq!(name, first + 0x100 + 3 * 0x50);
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
