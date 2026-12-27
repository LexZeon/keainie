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
//! 底座现在只有一条 Windows 线程，读写也都做完才返回：等的时候没有谁能把没触发的东西触发。
//! 所以没触发的就等到超时为止（[`Wait::Sleep`]），一直等的还没做（[`Wait::Forever`]），以后有了别的线程再换成真的等。

use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::mutant::{Basic, MUTANT_QUERY_STATE};
use crate::process::Process;
use crate::pulse::Watch;
use crate::thread::Thread;
use crate::{Host, Memory, Mutant, Object, Semaphore, Status, Taken, SEMAPHORE_MODIFY_STATE, SEMAPHORE_QUERY_STATE};

/// 文档「Synchronization Object Security and Access Rights」：等要这个权限
pub const SYNCHRONIZE: u32 = 0x10_0000;

/// 等的结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// 马上有了：等到了（[`Status::SUCCESS`]）、超时是 0 或者早就过了（[`Status::TIMEOUT`]）、出错
    Done(Status),
    /// 没触发，也没有谁会触发：等这么久，然后答 [`Status::TIMEOUT`]
    Sleep(Duration),
    /// 没触发，又要一直等：还没做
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

/// 等的是还没触发的计时器时，什么时候醒来再看：它下一次到点（ADR 0292）。别的东西、句柄不对答 `None`：
/// 它们变了有人叫（[`changed`]），计时器到点没人叫，等的线程自己按时醒。
/// 不内联：只在没等到、要睡的时候调，内联进宿主的等待会把那个函数撑大，等已经触发的事件慢 2%（成对 24 轮 1.022，排布对照 0.997）
#[inline(never)]
pub fn due<H: Host>(handles: &Handles<Object<H>>, handle: Handle) -> Option<Instant> {
    match handles.get(handle).ok()?.object {
        Object::Timer(timer) => timer.due(),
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
        Object::Process(_) | Object::Job(_) => true,
        // 文档「Console Input Buffer」：终端在进程外面。ptyscreen.c 的单线程客户也能一直等键。
        Object::File(f) => {
            matches!(f.kind(), crate::file::Kind::Stream(crate::file::Stream::Console(crate::console::End::Input)))
        }
        _ => false,
    }
}

/// 等这个句柄时睡着等什么（[`wait_for_change_on`]）：变了会用 [`changed_at`] 说自己的那几种（事件、信号量、互斥体、计时器、
/// 完成端口）是它自己；别的、句柄不对的是空的（什么变了都醒）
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
        | Object::Keyed(_) => Err(Status::ACCESS_DENIED),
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
    /// 等的几个里最早到点的计时器（[`due`]）：醒来再看
    pub fn due(&self) -> Option<Instant> {
        self.objects
            .iter()
            .filter_map(|object| match object {
                Object::Timer(timer) => timer.due(),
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

/// 有东西变了（事件触发、线程结束）就加一，等着的线程都叫醒（ADR 0194）。一个 Mac 进程里只有一个 Windows 进程，所以是全局的。
/// 等的人先记下 [`generation`]，再查等的东西，没触发才 [`wait_for_change`]：查完到睡下之间变了也不会错过。
/// `sleeping` 是正在用自己的 [`Sleeper`] 睡的（ADR 0268），变了一个个叫醒；用条件变量睡的由 `CHANGED` 叫醒。
/// 每个睡着的带着它等的那几样东西（[`key_of`]，空的是什么变了都要叫）：[`changed_at`] 只叫等这一样的（v5-25）
struct Changes {
    generation: u64,
    sleeping: Vec<(Arc<dyn Sleeper>, Vec<usize>)>,
}

static CHANGES: Mutex<Changes> = Mutex::new(Changes { generation: 0, sleeping: Vec::new() });
static CHANGED: Condvar = Condvar::new();

fn changes() -> std::sync::MutexGuard<'static, Changes> {
    CHANGES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 等着的线程怎么睡、怎么被叫醒（ADR 0268）。底座在 Mac 上给的是每条线程一个 kqueue：定时器不合并，
/// 1 毫秒的超时比条件变量准（条件变量的超时 macOS 会推迟）。没给就用条件变量。
pub trait Sleeper: Send + Sync {
    /// 睡到被 [`Sleeper::wake`] 叫醒或者到了 `until`（`None` 是一直睡）。可以早回来，调用的人会再查
    fn sleep(&self, until: Option<Instant>);
    /// 叫醒正在睡的；还没睡下的，下一次睡马上回来
    fn wake(&self);
}

/// 每条线程问它要自己的 [`Sleeper`]（[`use_sleeper`]）
pub type ThisThread = fn() -> Option<Arc<dyn Sleeper>>;

static SLEEPER: OnceLock<ThisThread> = OnceLock::new();

/// 底座启动时给：每条线程问它要自己的 [`Sleeper`]，答 `None` 的照旧用条件变量。只认第一次给的
pub fn use_sleeper(this_thread: ThisThread) {
    let _ = SLEEPER.set(this_thread);
}

/// 有东西变了，说不清是哪样（线程结束、文件读完、消息队列……）：睡着的都叫醒
pub fn changed() {
    let mut changes = changes();
    changes.generation += 1;
    wake(&changes.sleeping, None);
    drop(changes);
    CHANGED.notify_all();
}

/// `key`（[`key_of`]）这一样东西变了：只叫醒等它的和什么都等的。
///
/// 依据是量的数（v5-25）：osu! 几十条线程在等，每秒设计时器、触发事件几千次，每次全部叫醒，醒来的都去抢 `CHANGES` 这把锁，
/// 8 个核都花在抢锁上。代数照样加一：等别的东西的线程查完到睡下之间变了，回来再查一遍，不会漏
pub fn changed_at(key: usize) {
    #[cfg(test)]
    LAST_CHANGED.set(Some(key));
    let mut changes = changes();
    changes.generation += 1;
    wake(&changes.sleeping, Some(key));
    drop(changes);
    CHANGED.notify_all();
}

/// 哪条线程的消息队列有新东西了：只叫醒什么都等的（MsgWaitForMultipleObjectsEx 是这样睡的）。光等句柄的不看消息，
/// 不用起来查一遍再睡
pub fn queue_changed() {
    static QUEUES: u8 = 0;
    changed_at(key_of(&QUEUES));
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

/// 叫醒名单上等 `key` 的（`None` 是全都叫）
fn wake(sleeping: &[(Arc<dyn Sleeper>, Vec<usize>)], key: Option<usize>) {
    for (sleeper, keys) in sleeping {
        if key.is_none_or(|key| keys.is_empty() || keys.contains(&key)) {
            sleeper.wake();
        }
    }
}

pub fn generation() -> u64 {
    changes().generation
}

/// 这条线程自己的 [`Sleeper`]（底座启动时给了 [`use_sleeper`] 的话）。按线程号等提醒用（ADR 0293）
pub fn this_sleeper() -> Option<Arc<dyn Sleeper>> {
    SLEEPER.get().and_then(|this_thread| this_thread())
}

/// 等到 [`generation`] 不再是 `seen`，或者到了 `until`。什么变了都醒
pub fn wait_for_change(seen: u64, until: Option<Instant>) {
    wait_for_change_on(seen, until, &[]);
}

/// 和 [`wait_for_change`] 一样，只是睡着时只有 `keys` 里的东西变了（[`changed_at`]）或者说不清什么变了（[`changed`]）才醒；
/// 空的是什么变了都醒
pub fn wait_for_change_on(seen: u64, until: Option<Instant>, keys: &[usize]) {
    if let Some(me) = SLEEPER.get().and_then(|this_thread| this_thread()) {
        return wait_with(seen, until, &me, keys);
    }
    let mut now = changes();
    while now.generation == seen {
        now = match until {
            None => CHANGED.wait(now).unwrap_or_else(std::sync::PoisonError::into_inner),
            Some(until) => {
                let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { return };
                CHANGED.wait_timeout(now, left).unwrap_or_else(std::sync::PoisonError::into_inner).0
            }
        };
    }
}

/// 用 `me` 睡：查过没变、没到时间才挂到 `sleeping` 上（和查在同一把锁里，查完到睡下之间变了，`me` 已经被叫过，睡下马上回来），
/// 醒了摘下来再查
fn wait_with(seen: u64, until: Option<Instant>, me: &Arc<dyn Sleeper>, keys: &[usize]) {
    loop {
        {
            let mut changes = changes();
            if changes.generation != seen || until.is_some_and(|until| Instant::now() >= until) {
                return;
            }
            changes.sleeping.push((me.clone(), keys.to_vec()));
        }
        me.sleep(until);
        changes().sleeping.retain(|(other, _)| !Arc::ptr_eq(other, me));
    }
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
    if interval_at == 0 {
        /// 一直：够长、换算成纳秒又不溢出的
        const FOREVER: Duration = Duration::from_secs(100 * 365 * 86_400);
        return Ok(Delay::Sleep(FOREVER));
    }
    if !interval_at.is_multiple_of(4) {
        return Err(Status::DATATYPE_MISALIGNMENT);
    }
    match memory.read_i64(interval_at).ok_or(Status::ACCESS_VIOLATION)? {
        0 => Ok(Delay::Yield),
        value => Ok(Delay::Sleep(left(value, now).unwrap_or_default())),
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

    /// 测试用的「睡和叫醒」：里面是条件变量，记着叫醒过几次
    #[derive(Default)]
    struct Fake {
        woken: Mutex<bool>,
        bell: Condvar,
        wakes: std::sync::atomic::AtomicUsize,
    }

    impl Sleeper for Fake {
        fn sleep(&self, until: Option<Instant>) {
            let mut woken = self.woken.lock().unwrap();
            while !*woken {
                woken = match until {
                    None => self.bell.wait(woken).unwrap(),
                    Some(until) => {
                        let Some(left) = until.checked_duration_since(Instant::now()) else { break };
                        self.bell.wait_timeout(woken, left).unwrap().0
                    }
                };
            }
            *woken = false;
        }

        fn wake(&self) {
            self.wakes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            *self.woken.lock().unwrap() = true;
            self.bell.notify_all();
        }
    }

    /// 底座给了自己的「睡和叫醒」时（ADR 0268）：有变化叫醒它；睡下以前就变了的不会漏；到时间回来、不早回；回来以后不再挂着
    #[test]
    fn a_given_sleeper_is_woken_by_changes_and_by_its_deadline() {
        let fake = Arc::new(Fake::default());
        let me: Arc<dyn Sleeper> = fake.clone();
        let seen = generation();
        let waiter = {
            let me = me.clone();
            std::thread::spawn(move || wait_with(seen, None, &me, &[]))
        };
        while fake.wakes.load(std::sync::atomic::Ordering::Relaxed) == 0 && !waiter.is_finished() {
            changed();
            std::thread::sleep(Duration::from_millis(5));
        }
        waiter.join().unwrap();
        // 已经变过了：不睡，马上回来
        wait_with(seen, None, &me, &[]);
        // 到时间回来、不早回（别的测试也在调 changed()：真的变过了就算它对）
        let (started, now) = (Instant::now(), generation());
        wait_with(now, Some(started + Duration::from_millis(30)), &me, &[]);
        assert!(started.elapsed() >= Duration::from_millis(30) || generation() != now);
        // 回来以后名单里没有它：别人的变化不再叫它
        assert_eq!(Arc::strong_count(&fake), 2, "名单里还挂着");
        let before = fake.wakes.load(std::sync::atomic::Ordering::Relaxed);
        changed();
        assert_eq!(fake.wakes.load(std::sync::atomic::Ordering::Relaxed), before);
    }

    /// 只等某几样东西的，别的东西变了不叫它；说不清是什么变了的（[`changed`]）、等什么都算的照样叫（v5-25：osu! 几十条线程
    /// 每次都被全部叫醒，8 个核都在抢锁）
    #[test]
    fn only_those_waiting_on_what_changed_are_woken() {
        let (a, b) = (Arc::new(Fake::default()), Arc::new(Fake::default()));
        let any = Arc::new(Fake::default());
        let sleeping: Vec<(Arc<dyn Sleeper>, Vec<usize>)> =
            vec![(a.clone(), vec![10, 20]), (b.clone(), vec![30]), (any.clone(), Vec::new())];
        let wakes = |f: &Fake| f.wakes.load(std::sync::atomic::Ordering::Relaxed);
        wake(&sleeping, Some(20));
        assert_eq!((wakes(&a), wakes(&b), wakes(&any)), (1, 0, 1));
        wake(&sleeping, Some(40));
        assert_eq!((wakes(&a), wakes(&b), wakes(&any)), (1, 0, 2));
        wake(&sleeping, None);
        assert_eq!((wakes(&a), wakes(&b), wakes(&any)), (2, 1, 3));
    }

    /// 睡下时挂在名单上的是它等的那几样。别的测试也在调 changed() 会叫醒它，所以它醒了就再睡，直到这边看到为止
    #[test]
    fn a_sleeper_hangs_on_with_what_it_waits_for() {
        let me: Arc<dyn Sleeper> = Arc::new(Fake::default());
        let mine = key_of(&*Box::new(0u8));
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let waiter = {
            let (me, done) = (me.clone(), done.clone());
            std::thread::spawn(move || {
                while !done.load(std::sync::atomic::Ordering::Acquire) {
                    wait_with(generation(), Some(Instant::now() + Duration::from_millis(50)), &me, &[mine]);
                }
            })
        };
        let hung = loop {
            let found =
                changes().sleeping.iter().find(|(other, _)| Arc::ptr_eq(other, &me)).map(|(_, keys)| keys.clone());
            if let Some(keys) = found {
                break keys;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        done.store(true, std::sync::atomic::Ordering::Release);
        waiter.join().unwrap();
        assert_eq!(hung, vec![mine]);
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
        // 消息队列的是同一个，不是上面哪一样的
        queue_changed();
        let queues = last();
        queue_changed();
        assert!(queues.is_some() && queues == last() && queues != Some(key_of(&*port)));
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
