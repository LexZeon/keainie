//! 等一个东西触发（NtWaitForSingleObject，ADR 0179），同时等几个（NtWaitForMultipleObjects，[`many`]）。
//!
//! 依据：文档「ZwWaitForSingleObject function (ntifs.h)」「NtWaitForSingleObject function (winternl.h)」，
//! 和真 Windows 的答案（第二十七批，`tools/nt-answers/q_wait.h`，Server 2022、2025 和 32 位答得一样）：
//! 1. 先读超时：放超时的地方不能读就是 C0000005，句柄不对、没有权限时也先说它；
//! 2. 再看句柄：不对 C0000008；
//! 3. 再看权限：没有 SYNCHRONIZE C0000022；
//! 4. 最后看触发没有：事件照它自己的；文件、管道一直是触发的；自己这个进程、这条线程没有；
//!    section、目录不能等，真 Windows 一律答 C0000022（目录再开一个要了 SYNCHRONIZE 的句柄照样是这个）。
//!
//! 宿主在睡以前记代数、醒来重新看（ADR 0194、0333）。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::mutant::{Basic, MUTANT_QUERY_STATE};
use crate::process::Process;
use crate::pulse::Watch;
use crate::thread::Thread;
use crate::timer::Alarms;
use crate::{Host, Memory, Mutant, Object, Semaphore, Status, Taken, SEMAPHORE_MODIFY_STATE, SEMAPHORE_QUERY_STATE};

/// 文档「Synchronization Object Security and Access Rights」：等要这个权限
pub const SYNCHRONIZE: u32 = 0x10_0000;

/// 等的结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// 马上有了：等到了（[`Status::SUCCESS`]）、超时是 0 或者早就过了（[`Status::TIMEOUT`]）、出错
    Done(Status),
    /// 没触发，最多再等这么久，过了就答 [`Status::TIMEOUT`]
    Sleep(Duration),
    /// 没触发，没有超时
    Forever,
}

/// `timeout_at` 是程序放 LARGE_INTEGER 的地方，0 是一直等；`now` 读现在的时间，和 NtQuerySystemTime 一样从 1601 年算起、100 纳秒为单位。
/// 只有超时是正数（到哪个时刻）、又真要等时才读：一直等、已经触发、从现在起多久都用不上（ADR 0205）。
pub fn wait_for_single<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    handle: Handle,
    timeout_at: u64,
    now: impl FnOnce() -> u64,
) -> Wait {
    let timeout = match timeout_at {
        0 => None,
        at => match memory.read_i64(at) {
            Some(value) => Some(value),
            None => return Wait::Done(Status::ACCESS_VIOLATION),
        },
    };
    match signaled(handles, handle) {
        Ok(Got::Yes) => Wait::Done(Status::SUCCESS),
        Ok(Got::Abandoned) => Wait::Done(Status::ABANDONED),
        Ok(Got::No) => match timeout {
            None => Wait::Forever,
            Some(value) => left(value, now).map_or(Wait::Done(Status::TIMEOUT), Wait::Sleep),
        },
        Err(status) => Wait::Done(status),
    }
}

/// 文档「WaitForSingleObject」、NtPulseEvent/two_waiters_auto：等一个事件或信号量，一直等，不接 APC。
/// 触发时当场归了它的（ADR 0400）不用再查。再查时 None 还没等到，Some(true) 拿到了，Some(false) 是脉冲放行，没有用掉 SetEvent 的点名。
pub fn until_signaled(
    mut seen: u64,
    key: usize,
    mut check: impl FnMut() -> Option<bool>,
    nobody: impl Fn(u64) -> bool,
) -> Status {
    let mut waiting = Waiting::default();
    loop {
        // 第一次的代数在宿主查对象以前记下。不变就直接睡，少查一次脉冲账和对象。
        if nobody(seen) {
            return Status::NOT_IMPLEMENTED;
        }
        if waiting.sleep(seen, None, &[key], Mode::Any).is_some() {
            return Status::SUCCESS;
        }
        seen = generation();
        if let Some(taken) = check() {
            if taken {
                waiting.taken(key);
            }
            return Status::SUCCESS;
        }
    }
}

/// 等的是还没触发的计时器时，什么时候醒来再看：它下一次到点（ADR 0292）。别的东西、句柄不对答 `None`：
/// 它们变了有人叫（[`changed`]），计时器到点没人叫，等的线程自己按时醒。
/// 不内联：只在没等到、要睡的时候调，内联进宿主的等待会把那个函数撑大，等已经触发的事件慢 2%（成对 24 轮 1.022，排布对照 0.997）
#[inline(never)]
pub fn due<H: Host>(handles: &Handles<Object<H>>, handle: Handle, alarms: &mut Alarms) -> Option<Instant> {
    match handles.get(handle).ok()?.object {
        Object::Timer(timer) => alarms.due(&timer),
        Object::Completion(port) => alarms.port(&port),
        _ => None,
    }
}

/// 这样东西别的进程触发得了：几个进程共用的事件、信号量、互斥体，别的进程自己，作业。等它们的，就算这个进程里只剩一条线程，
/// 也不是「没有谁能触发」（Python 的 multiprocessing 子进程就这样等父进程放信号量）
/// 和 due 一样，确认要睡下去才查，别把这个分支放进已触发的等待。
#[inline(never)]
pub fn from_elsewhere<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> bool {
    handles.get(handle).is_ok_and(|opened| set_elsewhere(&opened.object))
}

fn set_elsewhere<H: Host>(object: &Object<H>) -> bool {
    match object {
        Object::Event(e) => e.is_shared(),
        Object::Semaphore(s) => s.is_shared(),
        Object::Mutant(m) => m.is_shared(),
        // 调试对象里的事都是别的进程来的
        Object::Process(_) | Object::Job(_) | Object::Debug(_) => true,
        // 文档「Console Input Buffer」：终端在进程外面。ptyscreen.c 的单线程客户也能一直等键。
        Object::File(f) => {
            matches!(f.kind(), crate::file::Kind::Stream(crate::file::Stream::Console(crate::console::End::Input)))
        }
        _ => false,
    }
}

/// 等这个句柄时睡着等什么（[`wait_for_change_on`]）：变了会用 [`changed_at`] 说自己的那几种（事件、信号量、互斥体、计时器、
/// 完成端口）是它自己；线程、进程结束时叫醒所有人（[`changed`]），也只记自己，别的东西变了不用陪着醒。
/// 不能等的、句柄不对的是空的（什么变了都醒）
pub fn key<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Vec<usize> {
    handles.get(handle).ok().and_then(|opened| object_key(&opened.object)).into_iter().collect()
}

fn object_key<H: Host>(object: &Object<H>) -> Option<usize> {
    match object {
        Object::Event(e) => Some(key_of(&**e)),
        Object::Semaphore(s) => Some(key_of(&**s)),
        Object::Mutant(m) => Some(key_of(&**m)),
        Object::Timer(t) => Some(key_of(&**t)),
        Object::Completion(c) => Some(key_of(&**c)),
        Object::File(f) => Some(key_of(&**f.signal())),
        Object::Thread(t) => Some(key_of(&**t)),
        Object::Process(p) => Some(key_of(&**p)),
        Object::Job(j) => Some(key_of(&**j)),
        Object::Debug(d) => Some(key_of(&**d)),
        Object::Port(port) => port.end().bell().map(|bell| key_of(&**bell)),
        _ => None,
    }
}

/// 等的是事件：睡下以前登记，脉冲才放行得了它（[`crate::pulse`]）。别的东西是空的
pub fn watch<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Watch {
    Watch::new(match handles.get(handle) {
        Ok(Opened { object: Object::Event(event), .. }) => Some((0, event)).into_iter(),
        _ => None.into_iter(),
    })
}

/// 正等着别的进程结束的线程，等的是哪几个（程序看到的进程号）。停环境时看：开它的那个停在这儿等它，它不走那个也走不了（ADR 0320）
static AWAITED: Mutex<BTreeMap<u64, Vec<u32>>> = Mutex::new(BTreeMap::new());

/// 线程 `thread` 正等着的进程
pub fn awaited(thread: u64) -> Vec<u32> {
    let awaited = AWAITED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    awaited.get(&thread).cloned().unwrap_or_default()
}

/// 拿着它就是还在等
#[derive(Debug)]
pub struct Awaiting(u64);

impl Awaiting {
    fn new(ids: Vec<u32>) -> Awaiting {
        let me = Thread::current().map_or(0, |thread| thread.id());
        AWAITED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(me, ids);
        Awaiting(me)
    }
}

impl Drop for Awaiting {
    fn drop(&mut self) {
        AWAITED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&self.0);
    }
}

fn another_process<H: Host>(object: &Object<H>) -> Option<u32> {
    match object {
        Object::Process(process) if !process.is_this_process() => Some(process.id()),
        _ => None,
    }
}

/// 要睡下去等这个句柄了：是别的进程就记下来
pub fn awaiting<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Option<Awaiting> {
    another_process(&handles.get(handle).ok()?.object).map(|id| Awaiting::new(vec![id]))
}

/// 两个醒来的时刻里早的那个，`None` 是没有
pub fn earlier(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// 触发了没有。自动重置的事件等到了就复原（文档「EVENT_TYPE」，/auto_set）。
fn signaled<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Result<Got, Status> {
    match handle {
        // 伪句柄什么权限都有；自己这个进程、这条线程还在跑，没触发（/current_process、/current_thread）
        CURRENT_PROCESS | CURRENT_THREAD => Ok(Got::No),
        handle => ready(&waitable(handles, handle)?, true),
    }
}

/// 查一个真句柄能不能拿来等：不对 C0000008，没有 SYNCHRONIZE C0000022。
fn waitable<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Result<Object<H>, Status> {
    let opened = handles.get(handle)?;
    if opened.access & SYNCHRONIZE == 0 {
        return Err(Status::ACCESS_DENIED);
    }
    Ok(opened.object)
}

/// 等的一个东西现在的样子
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Got {
    /// 没触发
    No,
    /// 触发了（`take` 时拿到了）
    Yes,
    /// 拿到的是被放弃的互斥体（答 0x80，[`Status::ABANDONED`]）
    Abandoned,
}

impl From<bool> for Got {
    fn from(yes: bool) -> Got {
        if yes {
            Got::Yes
        } else {
            Got::No
        }
    }
}

/// 触发了没有；`take` 时自动重置的事件等到了就复原，信号量减一，互斥体归调用的线程。不能等的东西答 C0000022。
fn ready<H: Host>(object: &Object<H>, take: bool) -> Result<Got, Status> {
    match object {
        Object::Event(event) if take => Ok(event.take().into()),
        Object::Event(event) => Ok(event.is_set().into()),
        // 信号量计数大于 0 就算触发，等到一次减 1（文档「Semaphore Objects」，/semaphore_twice_then_empty）
        Object::Semaphore(semaphore) if take => Ok(semaphore.take().into()),
        Object::Semaphore(semaphore) => Ok(semaphore.available().into()),
        // 互斥体没人拥有、或者就是调用的线程拥有，算触发（文档「Mutex Objects」，/mutant_recursive、/mutant_held_elsewhere）
        Object::Mutant(mutant) if take => Ok(match mutant.take() {
            None => Got::No,
            Some(false) => Got::Yes,
            Some(true) => Got::Abandoned,
        }),
        Object::Mutant(mutant) => Ok(mutant.ready().into()),
        Object::Timer(timer) => Ok(timer_ready(timer, take).into()),
        // IO 完成端口有包时算触发，等到了也不拿走包（IoCompletion/wait_on_port_full、wait_on_port_empty）
        Object::Completion(port) => Ok((!port.is_empty()).into()),
        // 同步、异步打开的，读过没读过，管道的两端，都是马上等到（/file_*、/pipe_*）；有读写挂着时不算（Net/over_handle）
        Object::File(file) => Ok(file.signal().is_set().into()),
        Object::Process(process) if process.is_this_process() => Ok(Got::No),
        Object::Thread(thread) if Thread::current().is_some_and(|me| Arc::ptr_eq(&me, thread)) => Ok(Got::No),
        // 线程结束了就算触发，一直是（文档「WaitForSingleObject」，ADR 0194）
        Object::Thread(thread) => Ok(thread.exit_code().is_some().into()),
        // 别的进程结束了就算触发，一直是（文档「WaitForSingleObject」；子进程，ADR 0211）
        Object::Process(process) => Ok(process.exit_code().is_some().into()),
        // 作业能等，超了时间上限才触发（文档「Job Objects」），那个限额没做：总是没有（JB/job_wait_running、job_wait_empty）
        Object::Job(_) => Ok(Got::No),
        // 等它的一律马上等到（waitpacket2.c 的 `wait packet`）
        Object::WaitPacket(_) => Ok(Got::Yes),
        Object::Debug(port) => Ok(port.is_set().into()),
        // 有信才触发的是一个信号量，别的一直触发着（twenty/alpc4.c 的 `two letters`、`accepted`）
        Object::Port(port) => Ok(port.end().bell().is_none_or(|b| if take { b.take() } else { b.available() }).into()),
        // 不能等的（/section、/directory、/directory_synchronize、NtCreateDirectoryObject/wait、NtAllocateReserveObject/wait）；链接没问过
        // 窗口站、桌面能不能等没问过，先和这些一样
        Object::Section(_)
        | Object::Directory(_)
        | Object::Link(_)
        | Object::Reserve(_)
        | Object::Token(_)
        | Object::Key(_)
        | Object::User(_)
        // 键控事件能不能等没问过，先和这些一样
        | Object::Keyed(_)
        | Object::InputSink(_)
        | Object::Dxgk(_) => Err(Status::ACCESS_DENIED),
    }
}

/// 计时器到点了算触发；自动的等到一次就复原（文档「Waitable Timer Objects」，ADR 0292）。不内联：读钟、加锁的代码放进 [`ready`]，
/// 等已经触发的事件慢 3%（成对 16 轮 1.033，排布对照 0.996）
#[inline(never)]
fn timer_ready(timer: &crate::timer::Timer, take: bool) -> bool {
    if take {
        timer.take(Instant::now())
    } else {
        timer.is_set(Instant::now())
    }
}

/// 文档「WaitForMultipleObjects」：最多等这么多个（MAXIMUM_WAIT_OBJECTS）
pub const MAXIMUM_WAIT_OBJECTS: u32 = 64;
/// 等的方式（WAIT_TYPE）：0 是全都要，1 是任意一个。认的依据是真 Windows 的 /any_second_set、/all_one_set
pub const WAIT_ALL: u32 = 0;
pub const WAIT_ANY: u32 = 1;

/// 同时等的几个东西，句柄都查过了（[`many`]）。拿着东西本身：等的时候句柄被关了照样等。
pub struct Many<H: Host> {
    objects: Vec<Object<H>>,
    all: bool,
    /// 超时（程序给的 LARGE_INTEGER，算法和 [`wait_for_single`] 一样），`None` 是一直等
    pub timeout: Option<i64>,
}

/// `NtWaitForMultipleObjects` 的 5 个参数里的 4 个：几个、句柄表在哪、等的方式、放超时的地方（能不能被叫醒，底座还没有 APC，不管）。
///
/// 依据：文档「WaitForMultipleObjects function (synchapi.h)」「Wait Functions」，和真 Windows 的答案
/// （第四十五批，`tools/nt-answers/q_waitmany.h`，Server 2022、2025，64 位、32 位四份一模一样）：
/// 1. 0 个、超过 64 个：C00000EF（/count_zero、/count_65）；
/// 2. 方式不是 0、1：C00000F1（/bad_type）；
/// 3. 句柄表、放超时的地方读不了：C0000005（/null_list、/bad_timeout）；
/// 4. 表里每个句柄都要对：有一个不对、是空的，前面的触发了也答 C0000008（/bad_handle_*、/null_handle_any）；
///    伪句柄在这里也不认，和等一个时不一样（/current_process、/current_thread）；没有 SYNCHRONIZE C0000022（/no_synchronize）；
/// 5. 全都要的，表里同一个句柄或者同一个东西两次：C0000030；任意一个的照样等（/same_handle_*、/same_object_*）。
///
/// 几样同时不对时先说哪个没问过，照上面的顺序。真要等的在 [`Many::check`]。
pub fn many<H: Host>(
    handles: &Handles<Object<H>>,
    memory: &impl Memory,
    count: u32,
    list_at: u64,
    wait_type: u32,
    timeout_at: u64,
) -> Result<Many<H>, Status> {
    if count == 0 || count > MAXIMUM_WAIT_OBJECTS {
        return Err(Status::INVALID_PARAMETER_1);
    }
    let all = match wait_type {
        WAIT_ALL => true,
        WAIT_ANY => false,
        _ => return Err(Status::INVALID_PARAMETER_3),
    };
    let mut list = vec![0u8; count as usize * 8];
    if !memory.read(list_at, &mut list) {
        return Err(Status::ACCESS_VIOLATION);
    }
    let timeout = match timeout_at {
        0 => None,
        at => Some(memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)?),
    };
    let mut objects: Vec<Object<H>> = Vec::with_capacity(count as usize);
    for raw in list.as_chunks::<8>().0 {
        let handle = Handle::from_le_bytes(*raw);
        let object = match handle {
            CURRENT_PROCESS | CURRENT_THREAD => return Err(Status::INVALID_HANDLE),
            handle => waitable(handles, handle)?,
        };
        // 全都要的里头不能有完成端口，当它是不对的句柄（twenty/waitpacket3.c 的 `all …`）
        if all && matches!(object, Object::Completion(_)) {
            return Err(Status::INVALID_HANDLE);
        }
        // section、目录这些不能等的，和等一个时一样答 C0000022（这里没单问过）
        ready(&object, false)?;
        if all && objects.iter().any(|seen| seen.same(&object)) {
            return Err(Status::INVALID_PARAMETER_MIX);
        }
        objects.push(object);
    }
    Ok(Many { objects, all, timeout })
}

impl<H: Host> Many<H> {
    /// /all_not_reserved：全都要的只能起来一起试，不能占一份。
    pub fn mode(&self) -> Mode {
        if self.all {
            Mode::Observe
        } else {
            Mode::Any
        }
    }
    /// /any_abandoned_second：被放弃的互斥体加过 0x80。只有等任意一个的才会被点名。
    pub fn taken(&self, waiting: &mut Waiting<'_>, status: u32) {
        if !self.all {
            if let Some(key) = self.objects.get((status & !Status::ABANDONED.0) as usize).and_then(object_key) {
                waiting.taken(key);
            }
        }
    }
    /// 触发时当场归了这条线程的是 `key`（[`Waiting::sleep`]）：答要答的状态。同一样给了两次的答前面那个
    pub fn given(&self, key: usize) -> u32 {
        self.objects.iter().position(|object| object_key(object) == Some(key)).unwrap_or_default() as u32
    }
    /// 睡着时等什么（[`key`]）：有一个说不清的就是空的（什么变了都醒）
    pub fn keys(&self) -> Vec<usize> {
        self.objects.iter().map(object_key).collect::<Option<Vec<_>>>().unwrap_or_default()
    }
    /// 等的还是 `marks` 这几样（[`Many::marks`]）
    pub fn is(&self, marks: &[crate::queue::Mark]) -> bool {
        let at = |object: &Object<H>| match object {
            Object::Event(event) => Arc::as_ptr(event).cast::<()>(),
            Object::Semaphore(semaphore) => Arc::as_ptr(semaphore).cast(),
            Object::Mutant(mutant) => Arc::as_ptr(mutant).cast(),
            Object::Timer(timer) => Arc::as_ptr(timer).cast(),
            _ => std::ptr::null(),
        };
        self.objects.len() == marks.len() && self.objects.iter().zip(marks).all(|(o, m)| at(o) == m.as_ptr().cast())
    }

    /// 要睡下去等了：里面有别的进程的记下来（[`awaited`]）
    pub fn awaiting(&self) -> Option<Awaiting> {
        let ids: Vec<u32> = self.objects.iter().filter_map(another_process).collect();
        (!ids.is_empty()).then(|| Awaiting::new(ids))
    }

    /// 等的是哪几样，消息循环认是不是同样的几个用（[`crate::queue::Queue::sleep_at`]）。有线程、进程、文件的是在等事情做完，答 None
    pub fn marks(&self) -> Option<Vec<crate::queue::Mark>> {
        fn mark<T: Send + Sync + 'static>(thing: &Arc<T>) -> crate::queue::Mark {
            Arc::<T>::downgrade(thing)
        }
        self.objects
            .iter()
            .map(|object| match object {
                Object::Event(event) => Some(mark(event)),
                Object::Semaphore(semaphore) => Some(mark(semaphore)),
                Object::Mutant(mutant) => Some(mark(mutant)),
                Object::Timer(timer) => Some(mark(timer)),
                _ => None,
            })
            .collect()
    }
    /// 等的里面有没有别的进程触发得了的（[`from_elsewhere`]）
    pub fn from_elsewhere(&self) -> bool {
        self.objects.iter().any(set_elsewhere)
    }
    /// ADR 0333：只有任意一个、每一项都有键的才轮流看钟。
    pub fn alarm(&self, alarms: &mut Alarms) -> Option<Instant> {
        if self.all || self.objects.iter().any(|o| object_key(o).is_none()) {
            return self.due();
        }
        self.objects
            .iter()
            .filter_map(|object| match object {
                Object::Timer(timer) => alarms.due(timer),
                Object::Completion(port) => alarms.port(port),
                _ => None,
            })
            .min()
    }
    /// 等的几个里最早到点的计时器（[`due`]）：醒来再看
    pub fn due(&self) -> Option<Instant> {
        self.objects
            .iter()
            .filter_map(|object| match object {
                Object::Timer(timer) => timer.due(),
                Object::Completion(port) => port.next_timer(),
                _ => None,
            })
            .min()
    }
    /// 等到了没有：等到了答要答的状态（任意一个的答触发了的最小的号，全都要的答 0；拿到被放弃的互斥体时加 0x80，
    /// 任意一个是 0x80 加第几个、全都要是 0x80，/any_abandoned_second、/all_abandoned_second），没有是 `None`。
    ///
    /// 任意一个的：从前往后看，只拿走答的那一个（/any_auto_both、/any_auto_second）。
    /// 全都要的：全都触发了才一起拿走自动重置的，差一个就一个也不拿（文档「Wait Functions」，/all_auto_partial）。
    /// 看和拿在同一次上锁里（[`Event::take_together`]），不会拿了又放回去：等着的时候别人拿得到其中触发了的（/all_not_reserved），
    /// 两条线程反着次序全都要也一轮一轮都等得到（/all_reverse_rounds；顾问审 4ed0b0a，ADR 0179「后来」）。
    pub fn check(&self) -> Option<u32> {
        if !self.all {
            return self.objects.iter().enumerate().find_map(|(i, object)| match ready(object, true) {
                Ok(Got::Yes) => Some(i as u32),
                Ok(Got::Abandoned) => Some(Status::ABANDONED.0 + i as u32),
                _ => None,
            });
        }
        self.take_all(None)
    }

    /// 全都要的：全都触发了才一起拿。`pulsed` 是刚被脉冲放行的那一个，当它触发了、也不用拿
    fn take_all(&self, pulsed: Option<usize>) -> Option<u32> {
        let objects = || self.objects.iter().enumerate().filter(|(i, _)| Some(*i) != pulsed).map(|(_, o)| o);
        // 到点了的先归排着的等待完成包。门锁上以后就不能再做了
        for object in objects() {
            if let Object::Timer(timer) = object {
                timer.deliver(Instant::now());
            }
        }
        let taking: Vec<Taken> = objects()
            .filter_map(|object| match object {
                Object::Event(event) => Some(Taken::Event(event)),
                Object::Semaphore(semaphore) => Some(Taken::Semaphore(semaphore)),
                Object::Mutant(mutant) => Some(Taken::Mutant(mutant)),
                Object::Timer(timer) => Some(Taken::Timer(timer)),
                _ => None,
            })
            .collect();
        let all_ready = || objects().all(|object| matches!(ready(object, false), Ok(Got::Yes | Got::Abandoned)));
        crate::take_together(&taking, all_ready).map(|abandoned| if abandoned { Status::ABANDONED.0 } else { 0 })
    }

    /// 睡下以前登记等的事件，脉冲才放行得了它（[`crate::pulse`]）
    pub fn watch(&self) -> Watch {
        Watch::new(self.objects.iter().enumerate().filter_map(|(i, object)| match object {
            Object::Event(event) => Some((i, Arc::clone(event))),
            _ => None,
        }))
    }
    /// 登记以后有没有被脉冲放行，放行了答什么和 [`Many::check`] 一样；全都要的，脉冲那一下别的也都触发着才行
    pub fn check_pulse(&self, watch: &mut Watch) -> Option<u32> {
        let mut answer = 0;
        let released = watch.released(|index| {
            let got = if self.all { self.take_all(Some(index)) } else { Some(index as u32) };
            answer = got.unwrap_or(0);
            got.is_some()
        });
        released.map(|_| answer)
    }
}

/// 睡的结果（[`delay`]）
/// `NtSetEvent`：触发事件，返回原来触发了没有（文档「ZwSetEvent」）。要 EVENT_MODIFY_STATE（文档「Synchronization Object Security
/// and Access Rights」）；不是事件的是 C0000024。
pub fn set_event<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Result<bool, Status> {
    change_event(handles, handle, crate::Event::set)
}

/// `NtResetEvent`、`NtClearEvent`：复原，返回原来触发了没有（文档「ZwClearEvent」、「ResetEvent」）。权限、句柄不对时和
/// [`set_event`] 一样（第五十批，ADR 0247）
pub fn reset_event<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Result<bool, Status> {
    change_event(handles, handle, crate::Event::reset)
}

/// `NtPulseEvent`：触发一下马上复原，返回原来触发了没有。权限、句柄不对时和 [`set_event`] 一样
/// （NtPulseEvent/no_modify_access、bad_handle、process_handle）
pub fn pulse_event<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Result<bool, Status> {
    change_event(handles, handle, crate::Event::pulse)
}

fn change_event<H: Host>(
    handles: &Handles<Object<H>>,
    handle: Handle,
    change: impl FnOnce(&crate::Event) -> bool,
) -> Result<bool, Status> {
    event_to_set(handles, handle).map(|event| change(&event))
}

/// 句柄指着的事件，要能触发它（EVENT_MODIFY_STATE）
pub fn event_to_set<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Result<Arc<crate::Event>, Status> {
    use crate::file::EVENT_MODIFY_STATE;
    match handle {
        CURRENT_PROCESS | CURRENT_THREAD => Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            Opened { object: Object::Event(_), access } if access & EVENT_MODIFY_STATE == 0 => {
                Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Event(event), .. } => Ok(event),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
}

/// `NtReleaseSemaphore`：放几个，返回原来的计数（第四十六批，规矩在 [`Semaphore::release`]）。
/// 要 SEMAPHORE_MODIFY_STATE（/sync_only）；不是信号量的 C0000024。别的线程放也行，信号量没有拥有者（/other_thread）。
/// 权限不够又放 0 个先答哪个没问过，这里先看句柄
pub fn release_semaphore<H: Host>(handles: &Handles<Object<H>>, handle: Handle, n: u32) -> Result<i32, Status> {
    semaphore(handles, handle, SEMAPHORE_MODIFY_STATE)?.release(n)
}

/// `NtQuerySemaphore` 的第 0 类（SemaphoreBasicInformation）：现在的计数、上限，各 4 个字节。
/// 要 SEMAPHORE_QUERY_STATE（/sync_only）；别的类 C0000003（/other_class）；长度不是正好 8 是 C0000004，多了也不行（/short、/long）
pub fn query_semaphore<H: Host>(
    handles: &Handles<Object<H>>,
    handle: Handle,
    class: u32,
    length: u32,
) -> Result<[u8; 8], Status> {
    let semaphore = semaphore(handles, handle, SEMAPHORE_QUERY_STATE)?;
    if class != 0 {
        return Err(Status::INVALID_INFO_CLASS);
    }
    if length != 8 {
        return Err(Status::INFO_LENGTH_MISMATCH);
    }
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&semaphore.count().to_le_bytes());
    out[4..].copy_from_slice(&semaphore.max().to_le_bytes());
    Ok(out)
}

fn semaphore<H: Host>(handles: &Handles<Object<H>>, handle: Handle, need: u32) -> Result<Arc<Semaphore>, Status> {
    match handle {
        CURRENT_PROCESS | CURRENT_THREAD => Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            Opened { object: Object::Semaphore(_), access } if access & need == 0 => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Semaphore(semaphore), .. } => Ok(semaphore),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
}

/// `NtReleaseMutant`：放一次，答原来的计数（规矩在 [`Mutant::release`]）。不是互斥体的 C0000024。
/// 要什么权限没问过（文档说 MUTEX_MODIFY_STATE 是留着以后用的），这里不查
pub fn release_mutant<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Result<i32, Status> {
    mutant(handles, handle, 0)?.release()
}

/// `NtQueryMutant` 的第 0 类（MutantBasicInformation）：计数 4 个字节、是不是调用的线程拥有 1 个、被放弃了没有 1 个，一共 8 个。
/// 要 MUTANT_QUERY_STATE（/sync_only）；别的类 C0000003（/other_class）；长度不是正好 8 是 C0000004（/short、/long）
pub fn query_mutant<H: Host>(
    handles: &Handles<Object<H>>,
    handle: Handle,
    class: u32,
    length: u32,
) -> Result<[u8; 8], Status> {
    let mutant = mutant(handles, handle, MUTANT_QUERY_STATE)?;
    if class != 0 {
        return Err(Status::INVALID_INFO_CLASS);
    }
    if length != 8 {
        return Err(Status::INFO_LENGTH_MISMATCH);
    }
    let Basic { count, mine, abandoned } = mutant.basic();
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&count.to_le_bytes());
    out[4] = mine.into();
    out[5] = abandoned.into();
    Ok(out)
}

fn mutant<H: Host>(handles: &Handles<Object<H>>, handle: Handle, need: u32) -> Result<Arc<Mutant>, Status> {
    match handle {
        CURRENT_PROCESS | CURRENT_THREAD => Err(Status::OBJECT_TYPE_MISMATCH),
        handle => match handles.get(handle)? {
            Opened { object: Object::Mutant(_), access } if need != 0 && access & need == 0 => {
                Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Mutant(mutant), .. } => Ok(mutant),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
}

mod packet;
mod sleep;
pub(crate) use packet::{clocks_of, fire_all, waits_for, Clocked, Core, Ride};
pub use packet::{WaitPacket, WAIT_PACKET_USE};
pub use sleep::*;

/// 一条线程的消息队列的记号，跟等的东西放在一起用（[`wait_for_change_on`]）。东西的记号是地址，按 8 对齐，不会是单数
pub fn queue_key(thread: u64) -> usize {
    (thread as usize) << 4 | 1
}
/// `thread` 的消息队列有新东西了，或者它发的消息有回答了：只叫醒它。别的线程不看它的队列，不用起来查一遍再睡
pub fn queue_changed(thread: u64) {
    changed_at(queue_key(thread));
}

// 测试看这条线程最近一次 [`changed_at`] 说的是哪样（每条线程各记各的，别的测试调了不碍事）
#[cfg(test)]
thread_local! {
    static LAST_CHANGED: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// 一样东西的记号：它在内存里的地址（东西都放在 `Arc` 里，活着时不挪）
pub fn key_of<T>(thing: &T) -> usize {
    std::ptr::from_ref(thing).cast::<()>() as usize
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delay {
    /// 睡 0：让一下就回来，答 [`Status::NO_YIELD_PERFORMED`]
    Yield,
    /// 睡这么久再回来，答 [`Status::SUCCESS`]；早就过了的时刻是 0
    Sleep(Duration),
}

/// 让这条线程睡一会儿（NtDelayExecution，kernel32 的 Sleep、SleepEx 用它，ADR 0181）。`interval_at` 是程序放 LARGE_INTEGER 的地方。
///
/// 依据：文档「KeDelayExecutionThread」（睡多久的算法和等的超时一样）、「SleepEx」（0 是让出这一次的时间片，没有别的线程要跑就马上回来），
/// 和真 Windows 的答案（第二十九批，`tools/nt-answers/q_delay.h`，Server 2022、2025 和 32 位答得一样）：
/// 1. 地址不是 4 的倍数：80000002（没对齐），能不能读都不看（/bad_interval 是 1、/misaligned_by_1）；只差 8 的倍数的照样睡（/misaligned_by_4）；
/// 2. 读不了：C0000005（/top_page_interval）；
/// 3. 0：40000024（没让出去，/zero）；很短的、早就过了的时刻：0。
///
/// 地址是 0 的一直睡：借来的 kernelbase 把 INFINITE 换成空指针（Window/apc_infinite）。能被叫醒的由宿主叫醒。
/// `now` 和 [`wait_for_single`] 的一样，只有睡到哪个时刻时才读（ADR 0205）。
pub fn delay(memory: &impl Memory, interval_at: u64, now: impl FnOnce() -> u64) -> Result<Delay, Status> {
    interval(memory, interval_at, now).map(|(delay, _)| delay)
}

/// 微软 SleepEx、WaitForSingleObject。只读一次程序的参数，绝对时刻留给醒来以后重算。
pub fn interval(
    memory: &impl Memory,
    interval_at: u64,
    now: impl FnOnce() -> u64,
) -> Result<(Delay, Option<i64>), Status> {
    if interval_at == 0 {
        /// 一直：够长、换算成纳秒又不溢出的
        const FOREVER: Duration = Duration::from_secs(100 * 365 * 86_400);
        return Ok((Delay::Sleep(FOREVER), None));
    }
    if !interval_at.is_multiple_of(4) {
        return Err(Status::DATATYPE_MISALIGNMENT);
    }
    match memory.read_i64(interval_at).ok_or(Status::ACCESS_VIOLATION)? {
        0 => Ok((Delay::Yield, None)),
        value => Ok((Delay::Sleep(left(value, now).unwrap_or_default()), (value > 0).then_some(value))),
    }
}

/// 超时还剩多久；0 或者已经过了是 `None`。负数是从现在起多久，正数是到哪个时刻：只有正数才读 `now`。
pub fn left(value: i64, now: impl FnOnce() -> u64) -> Option<Duration> {
    let ticks = match value {
        0 => 0,
        ..0 => value.unsigned_abs(),
        _ => (value as u64).saturating_sub(now()),
    };
    (ticks > 0).then(|| Duration::from_nanos(ticks.saturating_mul(100)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_wakes_whoever_waits_and_a_deadline_ends_the_wait() {
        let seen = generation();
        let waiter = std::thread::spawn(move || wait_for_change(seen, None));
        std::thread::sleep(Duration::from_millis(20));
        changed();
        waiter.join().unwrap();
        // 已经变过了：马上回来
        wait_for_change(seen, None);
        // 到时间回来、不早回（别的测试也在调 changed()：真的变过了就算它对）
        let (started, now) = (Instant::now(), generation());
        wait_for_change(now, Some(started + Duration::from_millis(30)));
        assert!(started.elapsed() >= Duration::from_millis(30) || generation() != now);
    }

    /// 事件、信号量、互斥体、计时器、完成端口变了时说的是自己（[`changed_at`]），和等的人挂的（[`key_of`] 放在 `Arc` 里的它）是同一个
    #[test]
    fn what_changes_names_itself() {
        let last = || LAST_CHANGED.take();
        let event = Arc::new(crate::Event::new(false, false));
        event.set();
        assert_eq!(last(), Some(key_of(&*event)));
        let semaphore = Arc::new(Semaphore::new(0, 5).unwrap());
        semaphore.release(1).unwrap();
        assert_eq!(last(), Some(key_of(&*semaphore)));
        let mutant = Mutant::new(true);
        mutant.release().unwrap();
        assert_eq!(last(), Some(key_of(&*mutant)));
        let timer = Arc::new(crate::timer::Timer::new(false));
        timer.set(Instant::now() + Duration::from_secs(60), None, Instant::now());
        assert_eq!(last(), Some(key_of(&*timer)));
        let port = Arc::new(crate::completion::Port::default());
        port.post(crate::completion::Packet { key: 1, value: 2, status: Status::SUCCESS, information: 3 });
        assert_eq!(last(), Some(key_of(&*port)));
        // 消息队列的每条线程一个，和哪样东西的地址都不会一样
        queue_changed(0x80000);
        assert_eq!(last(), Some(queue_key(0x80000)));
        assert!(queue_key(0x80000) != queue_key(0x80004) && queue_key(0x80000) % 8 == 1);
    }

    #[test]
    fn timeouts_count_in_hundreds_of_nanoseconds() {
        let now = 1_000_000;
        let clock = || now;
        // 0 和负数（从现在起多久）用不上现在几点：读了就算错（ADR 0205）
        let never = || -> u64 { panic!("用不上现在的时间") };
        assert_eq!(left(0, never), None);
        assert_eq!(left(-1, never), Some(Duration::from_nanos(100)));
        assert_eq!(left(-10_000, never), Some(Duration::from_millis(1)));
        // 正数是时刻：早就过了的、正好是现在的不等，以后的等到那时
        assert_eq!(left(1, clock), None);
        assert_eq!(left(now as i64, clock), None);
        assert_eq!(left(now as i64 + 30, clock), Some(Duration::from_nanos(3000)));
        // 最长的一段：不溢出
        assert_eq!(left(i64::MIN, never), Some(Duration::from_nanos(u64::MAX)));
    }
}
