// SPDX-License-Identifier: LGPL-2.1-or-later
//! 线程：句柄指着的线程，和查它（`NtQueryInformationThread`，ADR 0150）；开了以后挂起、恢复、结束（ADR 0194）。

use std::cell::RefCell;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use crate::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::info::Answer;
use crate::{Host, Object, Status};

thread_local!(static CURRENT: RefCell<Option<Arc<Thread>>> = const { RefCell::new(None) });

/// 按线程号找线程（[`Thread::register`]）
static BY_ID: Mutex<std::collections::BTreeMap<u64, std::sync::Weak<Thread>>> =
    Mutex::new(std::collections::BTreeMap::new());

/// 这边开的子进程里还没放它跑的主线程（[`Thread::keep_gate`]）
static GATES: Mutex<Vec<std::sync::Weak<Thread>>> = Mutex::new(Vec::new());

/// 文档「Thread Security and Access Rights」。
pub const THREAD_TERMINATE: u32 = 0x1;
/// 「挂起」里连带的那一样，只能恢复
pub const THREAD_RESUME: u32 = 0x1000;
pub const THREAD_SUSPEND_RESUME: u32 = 0x2;
/// 读、改寄存器要的权限（文档「Thread Security and Access Rights」）
pub const THREAD_GET_CONTEXT: u32 = 0x8;
pub const THREAD_SET_CONTEXT: u32 = 0x10;
pub const THREAD_QUERY_INFORMATION: u32 = 0x40;
pub const THREAD_QUERY_LIMITED_INFORMATION: u32 = 0x800;
pub const THREAD_ALL_ACCESS: u32 = 0x1f_ffff;

/// 查什么。编号见 mingw-w64 的 winternl.h：0 是基本信息（`THREAD_BASIC_INFORMATION`，0x30 字节），9 是起始地址（一个指针），
/// 12 是是不是最后一条线程（4 个字节，Wine 的 include/winternl.h 里的 ThreadAmILastThread），16 是有没有没做完的读写（4 个字节）。
pub const THREAD_BASIC_INFORMATION: u32 = 0;
pub const THREAD_START_ADDRESS: u32 = 9;
pub const THREAD_AM_I_LAST: u32 = 12;
pub const THREAD_IS_IO_PENDING: u32 = 16;

/// 还在跑的线程的退出码（文档「GetExitCodeThread」）
pub const STILL_ACTIVE: u32 = 0x103;

/// 线程号从这里开始，每条加 4（真 Windows 的线程号都是 4 的倍数，不是 0）。不能是 0：Wine 的临界区拿线程号认主人，
/// 0 是「没人拿着」（dlls/ntdll/sync.c 的 RtlEnterCriticalSection）
///
/// 这是没人发号时（测试）的。真 Windows 上线程号整个系统不重（文档「GetCurrentThreadId」），几个底座进程的要向同一处一批批地要
/// （[`ids_from`]）：别的进程拿着窗口的线程号来列窗口、投递消息（tools/nt-answers/firefox/xwin.c 的 `enum_thread`、`post_thread`）
static IDS: Mutex<Ids> = Mutex::new(Ids { next: 0x104, end: u64::MAX });
/// 一批号从哪开始；答 None 是要不到
static MORE_IDS: OnceLock<fn() -> Option<u64>> = OnceLock::new();
/// 一批几个
pub const IDS_AT_ONCE: u64 = 64;

/// 手上的一批线程号
struct Ids {
    next: u64,
    end: u64,
}
/// 开始跑了、还没结束的线程有几条（[`Thread::started`]、[`Thread::exit`]）
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// 一条线程。
#[derive(Debug)]
pub struct Thread {
    /// 程序开它时给的起始地址（文档「CreateThread」的 lpStartAddress）
    start: u64,
    /// 线程号（`GetCurrentThreadId`）
    id: u64,
    /// 在哪个进程里（`GetProcessIdOfThread`）：这个进程的是 [`crate::process::this_id`]，子进程的主线程是子进程的（ADR 0211）
    process: u32,
    state: Mutex<State>,
    /// 挂起的线程在这里等恢复
    resumed: Condvar,
    /// 别的进程里的线程：还没放它跑的怎么放，跑着的靠什么等它结束。两样放一处：这个对象一变大，GetKeyState 就慢 12%
    elsewhere: Mutex<Option<Elsewhere>>,
    /// 按线程号的提醒（NtAlertThreadByThreadId，ADR 0293）
    alert: crate::alert::Alert,
    /// 排给这条线程的调用（NtQueueApcThread）
    apcs: crate::apc::Queue,
    /// 这条线程在哪几把键上登记过监看（[`Thread::watches`]）
    watching: Mutex<Vec<std::sync::Weak<crate::registry::Key>>>,
    /// 什么时候建的（Windows 的系统时间，查线程第 1 类，文档「GetThreadTimes」）
    created: u64,
    /// 线程名（第 38 类，文档「SetThreadDescription」）
    name: Mutex<Vec<u16>>,
    /// 优先级、处理器掩码这些（[`crate::tuning`]）
    tuning: crate::tuning::Tuning,
    /// 冒充着谁（设线程第 5 类，文档「SetThreadToken」）
    token: Mutex<Option<Arc<crate::token::Token>>>,
    /// 线程这个对象的描述符
    pub(crate) security: crate::security::Secured,
    /// 宿主记下的、跑它的那条 Mac 线程（取 CPU 时间用；0 是不知道）
    host: AtomicU64,
    /// 回程序以前要停一停：挂起着（[`SUSPENDED`]），或者停在系统调用里时别人换过寄存器、恢复了还没回去（[`CHANGED`]）。
    /// 系统调用回去以前看一眼，不用拿锁
    pending: AtomicU8,
    /// 要它结束时它正在宿主的库里，什么时候出来说不准（[`Thread::goes_away`]）
    away: AtomicBool,
    /// 挂起时停在系统调用里：这次系统调用的参数从哪里起（宿主照它找回到哪、栈顶在哪）。还不知道停在哪、停在别处的是
    /// [`UNTOLD`]、[`LOOK`]、[`AGAIN`]
    call_at: AtomicU64,
    /// 停在系统调用里时它的 x87 和 MXCSR（[`crate::context::X87`]），别的线程问不到，自己先放在这里
    call_x87: [AtomicU64; 20],
    stopped: Condvar,
    /// 别的进程等着它结束（[`Thread::watched_from_elsewhere`]）
    watched: AtomicBool,
    /// 等东西时睡在哪（[`Thread::sleeps_with`]）
    sleeper: OnceLock<Weak<dyn crate::wait::Sleeper>>,
}

/// 别的进程在等的线程结束了，去说一声：线程号、退出码
static TELL: OnceLock<fn(u64, u32)> = OnceLock::new();
pub fn tell_elsewhere(how: fn(u64, u32)) {
    let _ = TELL.set(how);
}

/// 别的进程里一条开着的线程，交过来的人说的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct About {
    /// 在哪个进程里
    pub process: u32,
    pub id: u64,
    pub start: u64,
    pub teb: u64,
    /// 什么时候建的
    pub created: u64,
    /// 已经结束了的，退出码
    pub over: Option<u32>,
}

/// 子进程的主线程，它装好时说的（[`Thread::elsewhere`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Main {
    pub process: u32,
    pub id: u64,
    pub start: u64,
    pub teb: u64,
}

/// [`Thread::call_at`] 里不是地址的几种（地址都比它们大）：还没说停在哪；停在程序代码里、结束了，拿着锁看；
/// 正好在进出系统调用的几条指令里，没停，过一下再叫它停（[`Thread::not_here`]）
const UNTOLD: u64 = 0;
const LOOK: u64 = 1;
const AGAIN: u64 = 2;

/// [`Thread::pending`] 的三位
pub const SUSPENDED: u8 = 1;
const CHANGED: u8 = 2;
pub const SPECIAL: u8 = 4;
/// 别的线程要它结束（[`Thread::doom`]）：不再回程序，停着的也不用恢复
const DOOMED: u8 = 8;

type Registers = Box<[u8; crate::context::SIZE]>;

/// 停下来的线程的寄存器。和挂起次数在同一把锁里：恢复了又挂起的，要么还停着、交出来的照样作数，要么已经走了、再停一回
#[derive(Debug, Default)]
struct Stop {
    /// 停在程序代码里时交出来的（[`Thread::stop_in_program`]），有就是正停着
    saved: Option<Registers>,
    /// 别人换过的（[`Thread::want`]）：恢复时照它接着跑，还停着的再取也是它
    wanted: Option<Registers>,
    /// 还没进 Windows 的线程要从哪起（[`Thread::begin_with`]）
    first: Option<Registers>,
    /// 32 位程序停在系统调用里的：浮点那两组已经放进 64 位栈顶那一块了，以后取、换都在那里（[`Thread::first_narrow_float`]）
    narrow_float: bool,
}

impl Stop {
    /// 停在系统调用里时别人动过，回去以前要收拾
    fn changed(&self) -> bool {
        self.wanted.is_some() || self.narrow_float
    }
}

enum Elsewhere {
    /// 子进程的主线程（ADR 0211）：恢复到 0 时叫一次，让它那边开始跑
    Gate(Run),
    /// 交过来的（[`Thread::handed_over`]）：等它结束用的东西（宿主的连接），对象没了跟着放掉
    Tie(#[allow(dead_code)] Box<dyn Send>),
}

/// 放行时做的事；给它的是这条线程这时冒充着的令牌，那边一开始就穿着（`TK/child_thread_token`）
pub type Run = Box<dyn FnOnce(Option<Arc<crate::token::Token>>) + Send>;

impl Elsewhere {
    fn is_gate(&self) -> bool {
        matches!(self, Elsewhere::Gate(_))
    }
}

impl std::fmt::Debug for Elsewhere {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.is_gate() { "Gate" } else { "Tie" })
    }
}

#[derive(Debug, Default)]
struct State {
    /// 挂起了几次（文档「SuspendThread」「ResumeThread」）
    suspended: u32,
    /// 文档「QueueUserAPC2」：不能被叫醒的等待也要在回程序以前跑这一队。和挂起共用一把锁，互不清掉对方的标记。
    special: std::collections::VecDeque<(crate::apc::Apc, bool, Option<crate::reserve::InUse>)>,
    /// 正有几处在取、换它的寄存器（[`Thread::hold`]）。也要它停着，可是程序看不见：不算进上面那个数里，挂起满 127 次的照样取得到
    /// （tools/nt-answers/stopping.c 的 `full`）
    held: u32,
    /// 结束了的退出码
    exit: Option<u32>,
    /// 线程数据块在哪
    teb: u64,
    /// 拥有的互斥体（拿到时记、放完时去掉），结束时一个个放弃（ADR 0216）
    owned: Vec<Owned>,
    stop: Stop,
    /// 别的线程要它结束，用什么退出码（[`Thread::doom`]）
    doomed: Option<u32>,
    /// 调试寄存器 Dr0～Dr3、Dr6、Dr7：只记着给再取的看，处理器里没有真设
    debug: [u64; 6],
}

impl State {
    /// 不能跑程序的代码：挂起着，或者有人在取、换它的寄存器
    fn halted(&self) -> bool {
        self.suspended > 0 || self.held > 0
    }
    /// 该停在这里等：要它结束的不停，走出去结束
    fn waits(&self) -> bool {
        self.halted() && self.doomed.is_none()
    }
}

/// 线程拥有着的一个互斥体
enum Owned {
    /// 只在这个进程里的：句柄都关了就没人等得到它了，跟着没
    Here(std::sync::Weak<crate::Mutant>),
    /// 几个进程共用的：这边的句柄都关了，别的进程可能还在等，要拿着它到线程结束，才放弃得了（PL/mutex_named_other_process）
    Shared(Arc<crate::Mutant>),
}

/// 两份是不是表里的同一项。少见（交过来的和按名字开的混着用），不放进常走的那条路
#[cold]
fn same_record(one: &crate::Mutant, other: &crate::Mutant) -> bool {
    one.in_table().is_some_and(|there| other.in_table() == Some(there))
}

impl std::fmt::Debug for Owned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Owned")
    }
}

impl Owned {
    fn get(&self) -> Option<Arc<crate::Mutant>> {
        match self {
            Owned::Here(mutant) => mutant.upgrade(),
            Owned::Shared(mutant) => Some(Arc::clone(mutant)),
        }
    }
    /// 记着的是不是它。共用的看表里是不是同一项：这个进程里可能有几份，拿的时候用一个句柄、放的时候用另一个
    /// （tools/nt-answers/names.c 的 `twice_given`）
    fn is(&self, mutant: &crate::Mutant) -> bool {
        match self {
            Owned::Here(here) => std::ptr::eq(here.as_ptr(), mutant),
            Owned::Shared(shared) => std::ptr::eq(Arc::as_ptr(shared), mutant) || same_record(shared, mutant),
        }
    }
}

/// 以后线程号一批批地向 `more` 要：它答一批（[`IDS_AT_ONCE`] 个，隔 4）从哪开始。要在开头一条线程以前
pub fn ids_from(more: fn() -> Option<u64>) {
    let _ = MORE_IDS.set(more);
    let mut ids = IDS.lock().unwrap_or_else(PoisonError::into_inner);
    ids.end = ids.next;
}

/// 下一个线程号：跳过进程号（真 Windows 的进程号和线程号是同一套号，不会重，ADR 0196）。
fn next_id() -> u64 {
    let mut ids = IDS.lock().unwrap_or_else(PoisonError::into_inner);
    take_id(&mut ids, crate::process::this_id().into(), || MORE_IDS.get().and_then(|more| more()))
}
fn take_id(ids: &mut Ids, skip: u64, more: impl Fn() -> Option<u64>) -> u64 {
    loop {
        if ids.next == ids.end {
            // 要不到的接着往后数：可能和别的进程的重，自己的不重
            (ids.next, ids.end) = more().map_or((ids.next, u64::MAX), |first| (first, first + 4 * IDS_AT_ONCE));
        }
        let id = ids.next;
        ids.next += 4;
        if id != skip {
            return id;
        }
    }
}

impl Thread {
    /// 已经在跑的线程（主线程）：给一个新的线程号。
    pub fn new(start: u64) -> Thread {
        Thread::suspended(start, 0)
    }
    /// 新开的线程：先挂起 `times` 次，[`Thread::resume`] 到 0 才跑（`NtCreateThreadEx` 带 CREATE_SUSPENDED 时是 1）。
    pub fn suspended(start: u64, times: u32) -> Thread {
        let created = crate::info::system_time(std::time::SystemTime::now());
        let about = About { process: crate::process::this_id(), id: next_id(), start, teb: 0, created, over: None };
        Thread::made(about, times, None)
    }
    fn made(about: About, times: u32, elsewhere: Option<Elsewhere>) -> Thread {
        let About { process, id, start, teb, created, over } = about;
        Thread {
            start,
            id,
            process,
            state: Mutex::new(State { suspended: times, teb, exit: over, ..State::default() }),
            resumed: Condvar::new(),
            elsewhere: Mutex::new(elsewhere),
            alert: crate::alert::Alert::default(),
            apcs: crate::apc::Queue::default(),
            watching: Mutex::default(),
            created,
            name: Mutex::default(),
            tuning: crate::tuning::Tuning::default(),
            token: Mutex::default(),
            security: crate::security::Secured::default(),
            host: AtomicU64::new(0),
            pending: AtomicU8::new(if times > 0 { SUSPENDED } else { 0 }),
            away: AtomicBool::new(false),
            call_at: AtomicU64::new(0),
            call_x87: Default::default(),
            stopped: Condvar::new(),
            watched: AtomicBool::new(false),
            sleeper: OnceLock::new(),
        }
    }
    /// 别的进程里的线程（子进程的主线程，ADR 0211）：进程号、线程号是那边给的，挂起一次；恢复到 0 时叫 `run`（只叫一次）。
    /// 它不算这个进程「还有几条在跑」（[`Thread::last`]），结束由 [`Thread::ended_elsewhere`] 记。
    pub fn elsewhere(main: Main, run: Run) -> Thread {
        let created = crate::info::system_time(std::time::SystemTime::now());
        let Main { process, id, start, teb } = main;
        let about = About { process, id, start, teb, created, over: None };
        Thread::made(about, 1, Some(Elsewhere::Gate(run)))
    }
    /// 记下这条还没放它跑的主线程，好按进程找到它（[`Thread::gate_of`]）
    pub fn keep_gate(self: &Arc<Self>) {
        let mut gates = GATES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        gates.retain(|gate| gate.strong_count() > 0);
        gates.push(Arc::downgrade(self));
    }
    /// `process` 的主线程，要是这边开的、还没放它跑。挂起次数记在这边，整个进程挂起、恢复时要算上它（twenty/pausing.c 的 `early`）
    pub fn gate_of(process: u32) -> Option<Arc<Thread>> {
        let gates = GATES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let found =
            gates.iter().filter_map(std::sync::Weak::upgrade).find(|t| t.process == process && !t.is_out_of_reach());
        found.filter(|t| t.exit_code().is_none())
    }
    /// 别的进程里开着的线程，它的句柄交过来了（文档「DuplicateHandle」）。等得到它结束，问得到号和退出码；
    /// 结束了由 [`Thread::ended_elsewhere`] 记，`tie` 是等着它的东西，对象没了跟着放掉
    pub fn handed_over(about: About, tie: Box<dyn Send>) -> Thread {
        Thread::made(about, 0, Some(Elsewhere::Tie(tie)))
    }
    /// 交给别的进程时说的
    pub fn about(&self) -> About {
        let state = self.state();
        About {
            process: self.process,
            id: self.id,
            start: self.start,
            teb: state.teb,
            created: self.created,
            over: state.exit,
        }
    }
    /// 有别的进程等着它：结束时去说一声（[`tell_elsewhere`]）。已经结束了的答退出码，那一声可能说过了，也可能没有
    pub fn watched_from_elsewhere(&self) -> Option<u32> {
        self.watched.store(true, Ordering::SeqCst);
        self.exit_code()
    }
    /// 在别的进程里跑着：这边叫不停它，也没法替它做事。还没放它跑的（[`Thread::elsewhere`]）不算
    pub fn is_out_of_reach(&self) -> bool {
        self.process != crate::process::this_id() && !self.gated().as_ref().is_some_and(Elsewhere::is_gate)
    }
    fn gated(&self) -> MutexGuard<'_, Option<Elsewhere>> {
        self.elsewhere.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// 冒充着的令牌；没冒充的 None
    pub fn impersonating(&self) -> Option<Arc<crate::token::Token>> {
        self.token.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
    /// 冒充 `token`，None 是不冒充了。别的进程里的线程只有还没放它跑的行（放行时一起交过去），跑着的答没做
    pub fn impersonate(&self, token: Option<Arc<crate::token::Token>>) -> Result<(), Status> {
        if self.runs_abroad() {
            return Err(Status::NOT_IMPLEMENTED);
        }
        *self.token.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = token;
        Ok(())
    }
    /// 别的进程里的线程结束了：记下退出码（只记第一次），等它的醒过来。不动这个进程「还有几条在跑」。
    /// 还没放它跑的，放行用的东西（ADR 0211 是通道）这时就放掉，之后恢复也不会再叫（Codex T-224）。
    pub fn ended_elsewhere(&self, code: u32) {
        {
            let mut state = self.state();
            if state.exit.is_some() {
                return;
            }
            state.special.clear();
            self.pending.fetch_and(!SPECIAL, Ordering::Release);
            state.exit = Some(code);
        }
        drop(self.gated().take_if(|e| e.is_gate()));
        // 一起结束的进程先轮到，再轮到它的线程（waitpacket2.c 的 `child keys`、`thread tied first`）
        crate::wait::changed();
        crate::wait::everyone(crate::wait::key_of(self));
    }
    pub fn start(&self) -> u64 {
        self.start
    }
    pub fn id(&self) -> u64 {
        self.id
    }
    /// 在别的进程里、还没结束的：它的寄存器在那边，要取、要换得到那边去
    pub fn is_abroad(&self) -> bool {
        self.process != crate::process::this_id() && self.exit_code().is_none()
    }
    /// 同上，而且已经放它跑了：挂起、恢复也得到那边去（还没放的，次数记在这边，减到 0 才放）
    pub fn runs_abroad(&self) -> bool {
        self.is_out_of_reach() && self.exit_code().is_none()
    }
    /// 在哪个进程里（列进程时按进程分线程，NtQuerySystemInformation 第 5 类）
    pub fn process(&self) -> u32 {
        self.process
    }
    /// 这条线程的提醒（ADR 0293）
    pub fn alert(&self) -> &crate::alert::Alert {
        &self.alert
    }
    /// 排给这条线程的调用
    pub fn apcs(&self) -> &crate::apc::Queue {
        &self.apcs
    }
    /// 什么时候建的（Windows 的系统时间）
    pub fn created(&self) -> u64 {
        self.created
    }
    pub fn name(&self) -> Vec<u16> {
        self.name.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
    pub fn set_name(&self, name: Vec<u16>) {
        *self.name.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = name;
    }
    /// 优先级、处理器掩码这些
    pub fn tuning(&self) -> &crate::tuning::Tuning {
        &self.tuning
    }
    /// 挂起了几次（查线程第 35 类）
    pub fn suspend_count(&self) -> u32 {
        self.state().suspended
    }
    /// 宿主记下跑它的 Mac 线程（开始跑时记一次）
    pub fn set_host(&self, host: u64) {
        self.host.store(host, Ordering::Relaxed);
    }
    pub fn host(&self) -> u64 {
        self.host.load(Ordering::Relaxed)
    }
    /// 登记过的、还没结束的线程，按线程号
    pub fn all() -> Vec<Arc<Thread>> {
        let by_id = BY_ID.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        by_id.values().filter_map(std::sync::Weak::upgrade).filter(|t| t.exit_code().is_none()).collect()
    }
    /// 登记过的、还没结束的线程里，线程号比 `after` 大的头一条（`after` 是 None 从头找）。线程号是开的先后，
    /// 所以头一条是主线程（真 Windows 的 NtGetNextThread/first）
    pub fn next_after(after: Option<u64>) -> Option<Arc<Thread>> {
        let by_id = BY_ID.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let from = after.map_or(0, |id| id + 1);
        by_id.range(from..).filter_map(|(_, t)| t.upgrade()).find(|t| t.exit_code().is_none())
    }
    /// 登记进按线程号找的表（[`Thread::by_id`]）：这个进程里底座开的线程建好就登记。表里记弱引用，最后一个引用没了就找不到；
    /// 顺手扫掉已经没了的
    pub fn register(self: &Arc<Self>) {
        let mut by_id = BY_ID.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        by_id.retain(|_, thread| thread.strong_count() > 0);
        by_id.insert(self.id, Arc::downgrade(self));
    }
    /// 按线程号找这个进程里登记过的、还没结束的线程（NtAlertThreadByThreadId，ADR 0293）。
    /// 结束了的找不到（真 Windows 的 AlertByThreadId/exited_thread）：对象可能还有人拿着，看退出码，不看还在不在
    pub fn by_id(id: u64) -> Option<Arc<Thread>> {
        let thread = BY_ID.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&id)?.upgrade()?;
        thread.exit_code().is_none().then_some(thread)
    }
    /// 和 [`Thread::by_id`] 一样，结束了、还有人拿着的也算（NtOpenThread/exited_still_held）
    pub fn by_id_even_ended(id: u64) -> Option<Arc<Thread>> {
        BY_ID.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&id)?.upgrade()
    }
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn teb(&self) -> u64 {
        self.state().teb
    }
    pub fn set_teb(&self, teb: u64) {
        self.state().teb = teb;
    }
    /// 开始跑了：算进「还有几条在跑」，[`Thread::exit`] 时减掉。
    pub fn started(&self) {
        RUNNING.fetch_add(1, Ordering::AcqRel);
    }
    /// 是不是只剩这一条在跑（ThreadAmILastThread）
    pub fn last() -> bool {
        RUNNING.load(Ordering::Acquire) <= 1
    }
    /// 恢复一次，返回原来挂起了几次（文档「ResumeThread」：没挂起的返回 0，不变）。减到 0 就让它跑。
    pub fn resume(&self) -> u32 {
        let before = {
            let mut state = self.state();
            let before = state.suspended;
            state.suspended = before.saturating_sub(1);
            self.let_go(&state);
            before
        };
        // 别的进程里的线程：第一次减到 0 时放它跑。不拿着锁叫（那边可能要等通道）
        if before == 1 {
            self.open_gate();
        }
        before
    }
    /// 别的进程里还没放它跑的，放它跑；放过的、自己的线程不变
    pub fn open_gate(&self) {
        let gate = self.gated().take_if(|e| e.is_gate());
        if let Some(Elsewhere::Gate(run)) = gate {
            run(self.impersonating());
        }
    }
    /// 挂起一次，返回原来挂起了几次（文档「SuspendThread」）。已经结束的不能挂起（NtSuspendThread/exited）；
    /// 挂起了 127 次（文档「SuspendThread」的 MAXIMUM_SUSPEND_COUNT）的再挂起答 STATUS_SUSPEND_COUNT_EXCEEDED。
    /// 让那条线程真的停下来是宿主的事（[`Thread::stop_in_program`]、[`Thread::in_call`]）
    pub fn suspend(&self) -> Result<u32, Status> {
        let mut state = self.state();
        if state.exit.is_some() {
            return Err(Status::THREAD_IS_TERMINATING);
        }
        let before = state.suspended;
        if before >= 127 {
            return Err(Status::SUSPEND_COUNT_EXCEEDED);
        }
        let fresh = self.halt(&state);
        state.suspended = before + 1;
        drop(state);
        if fresh {
            self.step_aside();
        }
        Ok(before)
    }
    /// 它在等东西时睡在哪（[`crate::wait::Waiting`] 要睡以前说）
    pub(crate) fn sleeps_with(&self, sleeper: &Arc<dyn crate::wait::Sleeper>) {
        self.sleeper.get_or_init(|| Arc::downgrade(sleeper));
    }
    /// 刚被叫停：正在等的让出队（[`crate::wait::Sleeper::step_aside`]）
    fn step_aside(&self) {
        if let Some(sleeper) = self.sleeper.get().and_then(Weak::upgrade) {
            sleeper.step_aside();
        }
    }
    /// 等到一半被叫停的，停在这里等放开。停在系统调用里的寄存器照旧由信号说（[`Thread::in_call`]）
    pub(crate) fn rest(&self) {
        drop(self.wait_let_go(self.state()));
    }
    /// 要取、换它的寄存器：让它停着，做完叫 [`Thread::release`]。答是不是这一下才要它停（宿主要去叫它停）。已经结束的答错。
    /// 它结束自己要等都放开了（[`Thread::exit`]）：读到一半，它的数据块、栈不会没了
    pub fn hold(&self) -> Result<bool, Status> {
        let mut state = self.state();
        if state.exit.is_some() {
            return Err(Status::THREAD_IS_TERMINATING);
        }
        let fresh = self.halt(&state);
        state.held += 1;
        drop(state);
        if fresh {
            self.step_aside();
        }
        Ok(fresh)
    }
    /// [`Thread::hold`] 的做完了
    pub fn release(&self) {
        let mut state = self.state();
        state.held -= 1;
        self.let_go(&state);
    }
    /// 文档「QueueUserAPC2」：特殊调用也叫醒能被叫醒的等待，普通调用仍留在原队列。
    pub fn queue_special(&self, apc: crate::apc::Apc, data: bool, held: Option<crate::reserve::InUse>) -> bool {
        let mut state = self.state();
        if state.exit.is_some() {
            return false;
        }
        state.special.push_back((apc, data, held));
        self.pending.fetch_or(SPECIAL, Ordering::Release);
        drop(state);
        crate::wait::changed_at(self.apcs.key());
        true
    }

    pub fn has_special(&self) -> bool {
        self.pending.load(Ordering::Acquire) & SPECIAL != 0
    }

    pub fn take_special(&self) -> Option<(crate::apc::Apc, bool)> {
        if !self.has_special() {
            return None;
        }
        let mut state = self.state();
        let (apc, data, _) = state.special.pop_front()?;
        if state.special.is_empty() {
            self.pending.fetch_and(!SPECIAL, Ordering::Release);
        }
        Some((apc, data))
    }

    /// 只在拿着 state 的锁时改这几位。
    fn mark_stop(&self, state: &State, stop: u8) {
        let special = if state.special.is_empty() { 0 } else { SPECIAL };
        let doomed = if state.doomed.is_some() { DOOMED } else { 0 };
        self.pending.store(stop | special | doomed, Ordering::Release);
    }

    /// 要它停了（数还没加）：本来就要它停着的不动，答 false
    fn halt(&self, state: &State) -> bool {
        if state.halted() {
            return false;
        }
        self.call_at.store(UNTOLD, Ordering::Release);
        self.mark_stop(state, SUSPENDED);
        true
    }
    /// 数减过了：不用再停着的让它跑
    fn let_go(&self, state: &State) {
        if !state.halted() {
            // 停在系统调用里、换过寄存器的：那次调用可能还要等很久，等它回去那一刻才换（context.c 的 redirect_after）
            self.mark_stop(state, if state.stop.changed() { CHANGED } else { 0 });
            self.call_at.store(UNTOLD, Ordering::Release);
        }
        if state.held == 0 {
            self.resumed.notify_all();
        }
    }
    /// 回程序以前要不要停一停（不拿锁，系统调用回去以前看）：挂起着，或者停在系统调用里时别人换过寄存器
    pub fn pending(&self) -> bool {
        self.pending.load(Ordering::Acquire) != 0
    }
    /// 只看挂起着没有（不拿锁）
    pub fn is_suspended(&self) -> bool {
        self.pending.load(Ordering::Acquire) & SUSPENDED != 0
    }
    /// `pending` 那一格在哪：宿主回程序的最后几条指令自己看（不是 0 就先停一停）。线程活着时一直在
    pub fn pending_at(&self) -> *const u8 {
        self.pending.as_ptr()
    }
    /// 文档「TerminateThread」：别的线程要它结束。只记第一回的退出码；已经结束的答 false。
    ///
    /// 它自己来收尾：停着的、在等东西的叫起来，在跑程序代码的由宿主发信号（答 true 时去叫）。正在做 Mac 那边的活的
    /// （拿着锁、写着文件）做完这一步才走，不会断在半路
    pub fn doom(&self, code: u32) -> bool {
        let mut state = self.state();
        if state.exit.is_some() {
            return false;
        }
        state.doomed.get_or_insert(code);
        self.pending.fetch_or(DOOMED, Ordering::Release);
        self.resumed.notify_all();
        drop(state);
        self.step_aside();
        if let Some(sleeper) = self.sleeper.get().and_then(Weak::upgrade) {
            sleeper.wake();
        }
        self.alert.nudge();
        true
    }
    /// 要它结束了没有（不拿锁）
    pub fn is_doomed(&self) -> bool {
        self.pending.load(Ordering::Acquire) & DOOMED != 0
    }
    /// 要它结束，可它正在宿主的库里（在等声音、画面），出不来：它自己的信号处理里说，等它结束的不用等了
    pub fn goes_away(&self) {
        self.away.store(true, Ordering::Release);
    }
    pub fn is_away(&self) -> bool {
        self.away.load(Ordering::Acquire)
    }
    /// 要它结束的退出码
    pub fn doomed(&self) -> Option<u32> {
        if self.is_doomed() {
            self.state().doomed
        } else {
            None
        }
    }
    /// 等到不用再停着
    fn wait_let_go<'a>(&self, mut state: std::sync::MutexGuard<'a, State>) -> std::sync::MutexGuard<'a, State> {
        while state.waits() {
            state = self.resumed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        state
    }
    /// 等到恢复，拿走别人换过的寄存器。看挂起次数和拿走在同一把锁里：答了以后才又挂起的，会再停一回
    fn leave_stop(&self, state: std::sync::MutexGuard<'_, State>, left: impl FnOnce()) -> Option<Registers> {
        let mut state = self.wait_let_go(state);
        state.stop.saved = None;
        state.stop.narrow_float = false;
        self.mark_stop(&state, 0);
        let wanted = state.stop.wanted.take();
        if wanted.is_some() {
            left();
        }
        wanted
    }
    /// 挂起时停在程序代码里（宿主在这条线程自己的信号处理里叫）：交出寄存器，等到恢复，返回别人改过的（没改是 None）
    pub fn stop_in_program(&self, registers: Registers) -> Option<Registers> {
        self.stands_at(registers);
        self.stay()
    }
    /// 不再跑程序的代码了，停在 `registers`：等着它停的不用再等。接着一定叫 [`Thread::stay`]
    pub fn stands_at(&self, registers: Registers) {
        let mut state = self.state();
        state.stop.saved = Some(registers);
        self.tell(LOOK);
    }
    /// 等到恢复（没人要它停着的马上回来），返回别人改过的寄存器
    pub fn stay(&self) -> Option<Registers> {
        self.leave_stop(self.state(), || {})
    }
    /// 挂起时停在系统调用里：记下这次系统调用的参数从哪里起，和它这时的 x87、MXCSR。在信号处理里也叫，所以只动原子的那几格，
    /// 等的人自己看（[`Thread::wait_stopped`]）
    pub fn in_call(&self, at: u64, x87: &crate::context::X87) {
        for (kept, now) in self.call_x87.iter().zip(x87.as_flattened().as_chunks().0) {
            kept.store(u64::from_le_bytes(*now), Ordering::Relaxed);
        }
        self.call_at.store(at, Ordering::Release);
    }
    /// 叫它停的信号来时，正好在进出系统调用的几条指令里：寄存器说不清是程序的还是底座的。没停，接着走，走完这几条自己会停；
    /// 等着它停的要再叫一次（它可能进了一次等很久的调用）。在信号处理里叫
    pub fn not_here(&self) {
        let _ = self.call_at.compare_exchange(UNTOLD, AGAIN, Ordering::Release, Ordering::Relaxed);
    }
    /// 告诉等着的（拿着锁叫）
    fn tell(&self, what: u64) {
        self.call_at.store(what, Ordering::Release);
        self.stopped.notify_all();
    }
    /// 停在系统调用里的那次的参数从哪里起；不在、还不知道是 0
    pub fn call_at(&self) -> u64 {
        match self.call_at.load(Ordering::Acquire) {
            UNTOLD | LOOK | AGAIN => 0,
            at => at,
        }
    }
    /// 停在系统调用里时的 x87、MXCSR
    pub fn call_x87(&self) -> crate::context::X87 {
        let mut x87 = crate::context::X87::default();
        for (now, kept) in x87.as_flattened_mut().as_chunks_mut().0.iter_mut().zip(&self.call_x87) {
            *now = kept.load(Ordering::Relaxed).to_le_bytes();
        }
        x87
    }
    /// 停在系统调用里的：等到恢复，返回别人改过的寄存器（没改是 None）。改过的就不回到调用的地方了，在放开锁以前叫 `left`，
    /// 同 [`Thread::leave_call`]
    pub fn stop_in_call(&self, at: u64, x87: &crate::context::X87, left: impl FnOnce()) -> Option<Registers> {
        let mut state = self.state();
        loop {
            // 醒过来以前恢复了又挂起的，头一回说的已经擦掉，再说一回
            self.in_call(at, x87);
            self.stopped.notify_all();
            if !state.waits() {
                return self.leave_stop(state, left);
            }
            state = self.resumed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
    /// 参数从 `at` 起的这次系统调用不回到调用它的地方：NtContinue、NtCallbackReturn、答到一半先回程序跑回调。返回别人在它里面换过的
    /// 寄存器，算不算由叫的人定。
    ///
    /// 宿主叫它以前先闭口（挂起的信号来了不说停在哪），在 `left` 里改口，说新的地方。闭口以前说过的，等的人可能已经照 `at` 取走了
    /// 寄存器、正要换，先等到恢复；要是接着走，换的就用到别处去了（tools/nt-answers/stopping.c 的 `faulting_put_back`、
    /// `returning_put_back`）。先拿走换过的再改口：反过来的话，又来挂起它的照新地方来取，取到的还是在 `at` 里换过的那一份
    pub fn leave_call(&self, at: u64, left: impl FnOnce()) -> Option<Registers> {
        // 没有人要它停：以后才要的，信号来时已经改口了；正好在这两行中间来的没说，等的人会再叫一次
        if !self.pending() {
            left();
            return None;
        }
        let mut state = self.state();
        // 醒过来以前恢复了又挂起的，说过的已经擦掉：不用再等
        while state.waits() && self.call_at() == at {
            state = self.resumed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        state.stop.narrow_float = false;
        let wanted = state.stop.wanted.take();
        if !state.halted() {
            self.mark_stop(&state, 0);
        }
        left();
        wanted
    }
    /// 回到答了一半的系统调用里了：[`Thread::leave_call`] 出去时换过的，等它回去那一刻才用
    pub fn back_in_call(&self, wanted: Registers) {
        let mut state = self.state();
        state.stop.wanted.get_or_insert(wanted);
        if !state.halted() {
            self.mark_stop(&state, CHANGED);
        }
    }
    /// 等挂起的线程停下来，最多等 `most`：停在哪、寄存器。换过的（[`Thread::want`]）答换过的那一份；停在系统调用里、没换过的答 None，
    /// 宿主照 [`Thread::call_at`] 自己找；还没进 Windows 的答它要从哪起。
    ///
    /// `ask` 再叫它停一次（宿主发信号）：它说过「正好不在能停的地方」（[`Thread::not_here`]），或者好一会儿没动静，就叫。
    /// 等的时候结束了的答 STATUS_THREAD_IS_TERMINATING，没挂起、等满了答 STATUS_UNSUCCESSFUL
    pub fn wait_stopped(
        &self,
        most: std::time::Duration,
        mut ask: impl FnMut(),
    ) -> Result<(crate::context::Where, Option<Registers>), Status> {
        use crate::context::Where;
        use std::time::{Duration, Instant};
        // 停在系统调用里的只在信号里记一笔，叫不醒等的人。信号送到、记下这一笔二三十微秒，先转着看；机器忙着、轮不到它的，
        // 再睡一小会儿看一回，越睡越久
        const SPIN: Duration = Duration::from_micros(100);
        let mut from = None;
        let mut step = Duration::from_micros(50);
        loop {
            let state = self.state();
            if state.exit.is_some() {
                return Err(Status::THREAD_IS_TERMINATING);
            }
            if !state.halted() {
                return Err(Status::UNSUCCESSFUL);
            }
            let stop = &state.stop;
            if stop.first.is_some() {
                return Ok((Where::Call, stop.first.clone()));
            }
            if stop.saved.is_some() {
                return Ok((Where::Program, stop.wanted.as_ref().or(stop.saved.as_ref()).cloned()));
            }
            if self.call_at() != 0 {
                return Ok((Where::Call, stop.wanted.clone()));
            }
            // 早就停好了的不用看钟
            let from = *from.get_or_insert_with(Instant::now);
            let spent = from.elapsed();
            if spent >= most {
                return Err(Status::UNSUCCESSFUL);
            }
            if spent < SPIN {
                drop(state);
                while self.call_at.load(Ordering::Acquire) == UNTOLD && from.elapsed() < SPIN {
                    std::hint::spin_loop();
                }
            } else {
                drop(self.stopped.wait_timeout(state, step.min(most - spent)));
                step = (step * 2).min(Duration::from_millis(1));
                if self.call_at.load(Ordering::Acquire) == UNTOLD {
                    ask();
                }
            }
            if self.call_at.compare_exchange(AGAIN, UNTOLD, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                ask();
            }
        }
    }
    /// 别人改了停着的线程的寄存器（SetThreadContext）：恢复时照这一份接着跑
    pub fn want(&self, registers: [u8; crate::context::SIZE]) {
        let stop = &mut self.state().stop;
        match &mut stop.first {
            Some(first) => **first = registers,
            None => stop.wanted = Some(Box::new(registers)),
        }
    }
    /// 32 位程序停在系统调用里的，浮点那两组是不是还没放进 64 位栈顶那一块（答了是就算放了，叫的人这就去放）。以后取、换都在那里，
    /// 到它回去为止（context.c 的 32 位答案：换了再取是换过的，可是恢复以后没生效，自己的还在寄存器里）
    pub fn first_narrow_float(&self) -> bool {
        !std::mem::replace(&mut self.state().stop.narrow_float, true)
    }
    /// 调试寄存器 Dr0～Dr3、Dr6、Dr7：换成什么再取就是什么
    pub fn debug(&self) -> [u64; 6] {
        self.state().debug
    }
    pub fn set_debug(&self, registers: [u64; 6]) {
        self.state().debug = registers;
    }
    /// 新线程要从哪起、带什么参数（宿主在别的线程拿得到它以前叫）：还没跑就取它的寄存器的看见这个，换掉的（[`Thread::want`]）也是换这个
    pub fn begin_with(&self, registers: [u8; crate::context::SIZE]) {
        self.state().stop.first = Some(Box::new(registers));
    }
    /// 还没进 Windows 的，它要从哪起；进过了的是 None
    pub fn first(&self) -> Option<Box<[u8; crate::context::SIZE]>> {
        self.state().stop.first.clone()
    }
    /// 这就进 Windows：挂起着的先等到恢复，再把要从哪起抄进 `to`（没有这一份的不动它）。以后就没有这一份了
    pub fn begin(&self, to: &mut [u8; crate::context::SIZE]) {
        if let Some(first) = self.wait_let_go(self.state()).stop.first.take() {
            *to = *first;
        }
    }
    /// 挂起着就等到恢复。线程自己开始跑以前叫。
    pub fn wait_until_resumed(&self) {
        let mut state = self.state();
        while state.suspended > 0 && state.doomed.is_none() {
            state = self.resumed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
    /// 结束了：记下退出码，等它的都醒过来（[`crate::wait::changed`]）。只记第一次的。
    /// 返回是不是一条也不剩了（这时整个进程该结束，文档「Terminating a Thread」）。
    pub fn exit(&self, code: u32) -> bool {
        // 先放弃拥有的互斥体，再算结束：等这条线程结束的醒过来时，互斥体已经被放弃了
        let owned = {
            let mut state = self.state();
            if state.exit.is_some() {
                return false;
            }
            std::mem::take(&mut state.owned)
        };
        for mutant in owned.iter().filter_map(Owned::get) {
            mutant.abandon(self.id);
        }
        crate::power::forget(self.id);
        // 排给它的调用也在算结束以前清掉：等到它结束的醒过来时，装着调用的预留已经放开了
        self.apcs.close();
        let watching = std::mem::take(&mut *self.watching.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        for key in watching.iter().filter_map(std::sync::Weak::upgrade) {
            key.abandoned(self.id);
        }
        {
            let mut state = self.state();
            if state.exit.is_some() {
                return false;
            }
            // 正有人在取、换它的寄存器：等他做完，那几块内存才能没
            while state.held > 0 {
                state = self.resumed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            state.special.clear();
            self.pending.fetch_and(!SPECIAL, Ordering::Release);
            state.exit = Some(code);
            self.tell(LOOK);
        }
        if self.watched.load(Ordering::SeqCst) {
            if let Some(tell) = TELL.get() {
                tell(self.id, code);
            }
        }
        let before = RUNNING.fetch_sub(1, Ordering::AcqRel);
        // 只叫等它的。只剩一条时都叫：一直等的那条要重新判断还有没有谁能触发
        crate::wait::everyone(crate::wait::key_of(self));
        if before <= 2 {
            crate::wait::changed();
        }
        before == 1
    }
    /// 拿到了一个互斥体（[`crate::Mutant`]）：记下来，结束时放弃它
    pub(crate) fn owns(&self, mutant: &Arc<crate::Mutant>) {
        let shared = mutant.link().is_some();
        let owned = if shared { Owned::Shared(Arc::clone(mutant)) } else { Owned::Here(Arc::downgrade(mutant)) };
        self.state().owned.push(owned);
    }
    /// 拥有着的 `mutant` 搬到几个进程共用的地方了，以后记 `there`。没记着它的答 false：这条线程正在结束，名单已经拿走了
    pub(crate) fn moves(&self, mutant: &crate::Mutant, there: &Arc<crate::Mutant>) -> bool {
        let mut state = self.state();
        let found = state.owned.iter_mut().find(|owned| owned.is(mutant));
        found.map(|owned| *owned = Owned::Shared(Arc::clone(there))).is_some()
    }
    /// 这条线程在键 `key` 上登记了监看（[`crate::registry::OpenKey::watch`] 的 `owner` 是它）：结束时还等着的要响
    /// （[`crate::registry::Key::abandoned`]）
    pub fn watches(&self, key: &Arc<crate::registry::Key>) {
        let mut watching = self.watching.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let new = Arc::downgrade(key);
        // 一把键只记一回；没了的顺手扔掉
        watching.retain(|k| k.strong_count() != 0 && !k.ptr_eq(&new));
        watching.push(new);
    }
    /// 放完了一个互斥体：不记了
    pub(crate) fn disowns(&self, mutant: &crate::Mutant) {
        // 头一回拿才记（[`Thread::owns`]），所以最多一条。拿出来的等放开了锁再丢：最后一个丢掉时要去改共用的表
        let gone = {
            let mut state = self.state();
            let at = state.owned.iter().rposition(|owned| owned.is(mutant));
            at.map(|at| state.owned.remove(at))
        };
        drop(gone);
    }
    /// 结束了没有，结束了的退出码
    pub fn exit_code(&self) -> Option<u32> {
        self.state().exit
    }
    /// 让调用它的这条 Mac 线程当这个 Windows 线程（主线程、底座开的线程）：伪句柄 -2 指的就是它。
    /// 返回的东西丢了就换回原来的。
    pub fn enter(self: &Arc<Self>) -> Entered {
        Entered(CURRENT.replace(Some(self.clone())), PhantomData)
    }
    /// 文档「GetCurrentThreadId」。消息队列只要号，不用把 Arc 带出线程局部变量。宿主自己的线程仍用 0。
    pub fn current_id() -> u64 {
        CURRENT.with_borrow(|thread| thread.as_deref().map_or(0, Thread::id))
    }

    /// 这条 Mac 线程正在当的 Windows 线程；不是底座开的（比如测试自己的线程）时没有。
    pub fn current() -> Option<Arc<Thread>> {
        CURRENT.with_borrow(Option::clone)
    }
}

/// [`Thread::enter`] 给的：丢了就换回原来的。只能在同一条 Mac 线程上丢，所以不能送到别的线程。
#[must_use = "丢了就不再当这个线程了"]
pub struct Entered(Option<Arc<Thread>>, PhantomData<*const ()>);

impl Drop for Entered {
    fn drop(&mut self) {
        CURRENT.set(self.0.take());
    }
}

/// `NtQueryInformationThread` 查到的（tools/nt-answers/q_thread.h）。先看查什么，再看长度，最后看句柄：
/// 句柄关了、类别又不认识是 C0000003（/closed_bad_class），句柄关了、长度又不对是 C0000004（/closed_short）。
/// 长度不对不写实际要多大（/start_address_short_need）。
pub fn query<H: Host>(handles: &Handles<Object<H>>, thread: Handle, class: u32, length: u64) -> Result<Answer, Status> {
    let size = match class {
        THREAD_BASIC_INFORMATION => 0x30,
        THREAD_START_ADDRESS => 8,
        THREAD_AM_I_LAST | THREAD_IS_IO_PENDING => 4,
        _ => return Err(Status::INVALID_INFO_CLASS),
    };
    if length != size as u64 {
        return Err(Status::INFO_LENGTH_MISMATCH);
    }
    let thread = match thread {
        // 拿进程的伪句柄当线程：C0000024（/current_process）
        CURRENT_PROCESS => return Err(Status::OBJECT_TYPE_MISMATCH),
        CURRENT_THREAD if matches!(class, THREAD_IS_IO_PENDING | THREAD_AM_I_LAST) => None,
        // 这条 Mac 线程正在当的 Windows 线程：主线程从 exe 的入口开始跑（/start_address_current）。
        // 不是底座开的线程（测试自己的）不知道
        CURRENT_THREAD => Some(Thread::current().ok_or(Status::NOT_IMPLEMENTED)?),
        handle => match handles.get(handle)? {
            Opened { object: Object::Thread(thread), access } => {
                // 基本信息有限地查也行（文档「GetExitCodeThread」：THREAD_QUERY_INFORMATION 或 THREAD_QUERY_LIMITED_INFORMATION）；
                // 别的都要 THREAD_QUERY_INFORMATION，有限地查不够（/limited_access、/io_pending_limited_access）
                let needs = match class {
                    THREAD_BASIC_INFORMATION => THREAD_QUERY_INFORMATION | THREAD_QUERY_LIMITED_INFORMATION,
                    _ => THREAD_QUERY_INFORMATION,
                };
                if access & needs == 0 {
                    return Err(Status::ACCESS_DENIED);
                }
                Some(thread)
            }
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        },
    };
    if let (THREAD_BASIC_INFORMATION, Some(thread)) = (class, &thread) {
        return Ok(Answer { size, fields: basic(thread), need_when_wrong: false });
    }
    let value = match (class, thread) {
        (THREAD_START_ADDRESS, Some(thread)) => thread.start(),
        (THREAD_AM_I_LAST, _) => u64::from(Thread::last()),
        // 底座的读写都是做完才返回的，没有没做完的
        _ => 0,
    };
    Ok(Answer { size, fields: vec![(0, value, size)], need_when_wrong: false })
}

/// 句柄指着的线程，要有 `needs` 里的一种权限（`NtResumeThread` 要 THREAD_SUSPEND_RESUME，`NtTerminateThread` 要
/// THREAD_TERMINATE，文档「Thread Security and Access Rights」）。当前线程的伪句柄什么权限都有；进程的伪句柄不是线程。
pub fn target<H: Host>(handles: &Handles<Object<H>>, thread: Handle, needs: u32) -> Result<Arc<Thread>, Status> {
    match thread {
        CURRENT_PROCESS => Err(Status::OBJECT_TYPE_MISMATCH),
        CURRENT_THREAD => Thread::current().ok_or(Status::NOT_IMPLEMENTED),
        handle => match handles.get(handle)? {
            Opened { object: Object::Thread(_), access } if access & needs == 0 => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Thread(thread), .. } => Ok(thread),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        },
    }
}

/// `NtOpenThread` 打开哪条线程（文档「OpenThread」；CLIENT_ID 和名字二选一，同 [`crate::process::open_target`]）。
/// 真 Windows（tools/nt-answers/q_calls.h）：没给 CLIENT_ID、给了名字都是 C0000030（`no_cid`、`named`）；线程号低两位不看
/// （`tid_plus_1`）；进程号是 0 不看，给了就要对（`no_pid`、`wrong_pid`）；没有这条线程、结束了又没人拿着的 C000000B
/// （`no_such_tid`、`tid_zero`、`exited_closed`），结束了还有人拿着的打得开（`exited_still_held`）。
/// 别的进程的线程不在这里，也答 C000000B，宿主再去别处找
pub fn open_target(client: Option<(u64, u64)>, named: bool, this: u32) -> Result<Arc<Thread>, Status> {
    let (Some((process, id)), false) = (client, named) else { return Err(Status::INVALID_PARAMETER_MIX) };
    if process != 0 && process != u64::from(this) {
        return Err(Status::INVALID_CID);
    }
    Thread::by_id_even_ended(id & !3).filter(|thread| thread.process() == this).ok_or(Status::INVALID_CID)
}

/// 打开线程给的权限（文档「Thread Security and Access Rights」「Generic Access Rights」；数是真 Windows 的 `NtOpenThread/generic_*`、
/// `query`、`set`、`suspend`）：什么都不要答 C0000022（`no_access`，先找线程再看，`no_access_no_tid`）；通用权限换成线程的；
/// 有「查」「设」「挂起」的，连带给有限的那一样
pub fn open_access(access: u32) -> Result<u32, Status> {
    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    const GENERIC: [(u32, u32); 4] =
        [(0x8000_0000, 0x2_0048), (0x4000_0000, 0x2_0037), (0x2000_0000, 0x12_0800), (0x1000_0000, THREAD_ALL_ACCESS)];
    const THREAD_SET_INFORMATION: u32 = 0x20;
    const THREAD_SET_LIMITED_INFORMATION: u32 = 0x400;
    let mut given = access & !0xf000_0000;
    for (generic, specific) in GENERIC {
        if access & generic != 0 {
            given |= specific;
        }
    }
    if given & MAXIMUM_ALLOWED != 0 {
        given = THREAD_ALL_ACCESS;
    }
    // 真 Windows 的通用「执行」里也有 THREAD_RESUME
    if access & 0x2000_0000 != 0 {
        given |= THREAD_RESUME;
    }
    for (whole, limited) in [
        (THREAD_QUERY_INFORMATION, THREAD_QUERY_LIMITED_INFORMATION),
        (THREAD_SET_INFORMATION, THREAD_SET_LIMITED_INFORMATION),
        (THREAD_SUSPEND_RESUME, THREAD_RESUME),
    ] {
        if given & whole != 0 {
            given |= limited;
        }
    }
    if given == 0 {
        Err(Status::ACCESS_DENIED)
    } else {
        Ok(given)
    }
}

/// `THREAD_BASIC_INFORMATION`（Wine 的 include/winternl.h）：退出码、TEB、进程号和线程号、处理器掩码、优先级、基本优先级。
/// 进程号是它在的那个进程的（ADR 0196；子进程的主线程，ADR 0211）。处理器掩码、优先级见 [`crate::tuning`]。
fn basic(thread: &Thread) -> Vec<(usize, u64, usize)> {
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get()).min(64);
    let system = if processors == 64 { u64::MAX } else { (1u64 << processors) - 1 };
    let process = &crate::tuning::PROCESS;
    let mask = thread.tuning.affinity(process.affinity(system));
    vec![
        (0, u64::from(thread.exit_code().unwrap_or(STILL_ACTIVE)), 8),
        (0x08, thread.teb(), 8),
        (0x10, thread.process.into(), 8),
        (0x18, thread.id(), 8),
        (0x20, mask, 8),
        // 绝对优先级、相对类别的加减（tools/nt-answers/q_infoset.h 的 NtSetInformationThread/base_priority_*）
        (0x28, thread.tuning.priority(process) as u32 as u64, 4),
        (0x2c, thread.tuning.increment() as u32 as u64, 4),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NtOpenThread 的权限（真 Windows 的 `NtOpenThread/generic_*`、`query`、`set`、`suspend`、`all`、`maximum`、`no_access`）
    #[test]
    fn opening_a_thread_maps_the_access() {
        for (asked, given) in [
            (0x8000_0000, 0x2_0848),
            (0x4000_0000, 0x2_1437),
            (0x2000_0000, 0x12_1800),
            (0x1000_0000, 0x1f_ffff),
            (0x0200_0000, 0x1f_ffff),
            (0x40, 0x840),
            (0x20, 0x420),
            (0x2, 0x1002),
            (0x800, 0x800),
        ] {
            assert_eq!(open_access(asked), Ok(given), "{asked:x}");
        }
        assert_eq!(open_access(0), Err(Status::ACCESS_DENIED));
    }

    /// NtOpenThread 打开哪条（`tid_plus_1`、`no_pid`、`wrong_pid`、`no_cid`、`named`、`exited_closed`）
    #[test]
    fn opening_a_thread_finds_it_by_its_number() {
        let this = crate::process::this_id();
        let thread = Arc::new(Thread::new(0));
        thread.register();
        let id = thread.id();
        for (process, id) in [(this.into(), id), (0, id), (0, id + 3)] {
            assert!(open_target(Some((process, id)), false, this).is_ok_and(|t| Arc::ptr_eq(&t, &thread)));
        }
        let status = |client, named| open_target(client, named, this).err();
        assert_eq!(status(Some((u64::from(this) + 4, id)), false), Some(Status::INVALID_CID));
        assert_eq!(status(Some((0, 0)), false), Some(Status::INVALID_CID));
        assert_eq!(status(None, false), Some(Status::INVALID_PARAMETER_MIX));
        assert_eq!(status(Some((0, id)), true), Some(Status::INVALID_PARAMETER_MIX));
        drop(thread);
        assert_eq!(status(Some((0, id)), false), Some(Status::INVALID_CID));
    }

    /// q_suspend.h 在这一层的样子：挂起答的是原来几次；恢复到 0 才算不再挂起；结束了的不能挂起（NtSuspendThread/counts、exited）
    #[test]
    fn suspending_counts_and_refuses_ended_threads() {
        let t = Thread::new(0);
        assert!(!t.pending());
        assert_eq!(t.suspend(), Ok(0));
        assert_eq!(t.suspend(), Ok(1));
        assert!(t.pending());
        assert_eq!(t.resume(), 2);
        assert!(t.pending());
        assert_eq!(t.resume(), 1);
        assert!(!t.pending());
        assert_eq!(t.resume(), 0);
        t.started();
        t.exit(0);
        assert_eq!(t.suspend(), Err(Status::THREAD_IS_TERMINATING));
    }

    /// 文档「QueueUserAPC2」：特殊调用不等能被叫醒的等待，不能顺带取走普通调用。
    #[test]
    fn a_special_apc_survives_suspension_and_leaves_regular_ones_alone() {
        let t = Thread::new(0);
        let a = crate::apc::Apc { function: 1, arguments: [2, 3, 4] };
        t.apcs().push(a);
        assert!(t.queue_special(a, true, None));
        assert_eq!(t.suspend(), Ok(0));
        assert_eq!(t.resume(), 1);
        assert!(t.pending() && t.has_special() && !t.is_suspended());
        assert_eq!(t.take_special(), Some((a, true)));
        assert!(!t.pending());
        assert_eq!(t.apcs().pop(), Some(a));
    }

    /// 文档「SuspendThread」：最多挂起 MAXIMUM_SUSPEND_COUNT（127）次，再挂起答 STATUS_SUSPEND_COUNT_EXCEEDED，次数不变
    #[test]
    fn suspending_stops_at_127() {
        let t = Thread::new(0);
        for n in 0..127 {
            assert_eq!(t.suspend(), Ok(n));
        }
        assert_eq!(t.suspend(), Err(Status::SUSPEND_COUNT_EXCEEDED));
        assert_eq!(t.resume(), 127);
    }

    /// 刚建好还没跑的：取到的是它要从哪起，换掉的它照着起（bits.c 的 fresh_registers、fresh_changed）；进了 Windows 就没有这一份了，
    /// 再换的是恢复时要的
    #[test]
    fn a_thread_that_has_not_run_starts_from_what_was_set() {
        use crate::context::SIZE;
        let t = Thread::new(0);
        let begin = |from: u8| {
            let mut to = [from; SIZE];
            t.begin(&mut to);
            to
        };
        assert!(t.first().is_none());
        assert_eq!(begin(9), [9; SIZE], "没有这一份的不动它");
        t.begin_with([1; SIZE]);
        assert_eq!(t.first().as_deref(), Some(&[1; SIZE]));
        t.want([2; SIZE]);
        assert_eq!(t.first().as_deref(), Some(&[2; SIZE]));
        assert_eq!(begin(9), [2; SIZE]);
        assert!(t.first().is_none());
        assert_eq!(begin(9), [9; SIZE], "只交一次");
        t.want([3; SIZE]);
        assert!(t.first().is_none());
        assert_eq!(t.state().stop.wanted.as_deref(), Some(&[3; SIZE]));
    }

    /// 挂起别的线程：那条线程停下来报它停在哪、寄存器是什么；读的人等到它停下来；改过的寄存器恢复时交回去，只交一次
    #[test]
    fn a_stopped_thread_hands_over_its_registers() {
        use crate::context::{Where, SIZE};
        let t = Arc::new(Thread::new(0));
        assert_eq!(t.suspend(), Ok(0));
        // 还没停下来：等一会儿就答没有
        let asked = std::cell::Cell::new(0);
        let gave_up = t.wait_stopped(std::time::Duration::from_millis(20), || asked.set(asked.get() + 1));
        assert_eq!(gave_up, Err(Status::UNSUCCESSFUL));
        assert!(asked.get() > 0, "好一会儿没动静，再叫过它");
        let there = t.clone();
        let stopper = std::thread::spawn(move || {
            let mut registers = [0u8; SIZE];
            registers[0xf8] = 0x42;
            // 程序代码里停下：交出寄存器，等恢复，拿回改过的
            there.stop_in_program(Box::new(registers))
        });
        let now = || t.wait_stopped(std::time::Duration::from_secs(5), || {}).expect("停下来了");
        let (at, registers) = now();
        let mut registers = registers.expect("停在程序代码里的交得出来");
        assert_eq!(at, Where::Program);
        assert_eq!(registers[0xf8], 0x42);
        // 换过的，还停着再取就是换过的；再换一次，从换过的那份接着改（context.c 的 `busy_*_twice`）
        registers[0xf8] = 0x41;
        t.want(*registers);
        assert_eq!(now().1.unwrap()[0xf8], 0x41);
        registers[0xf8] = 0x43;
        t.want(*registers);
        assert_eq!(t.suspend(), Ok(1));
        assert_eq!(t.resume(), 2);
        assert_eq!(now().1.unwrap()[0xf8], 0x43, "挂起、恢复一层不丢");
        assert_eq!(t.resume(), 1);
        let back = stopper.join().unwrap().expect("改过");
        assert_eq!(back[0xf8], 0x43);
        // 恢复以后不算停着；再挂起停在系统调用里：报 Call 和进来的地方
        assert_eq!(t.wait_stopped(std::time::Duration::from_secs(5), || {}), Err(Status::UNSUCCESSFUL));
        assert_eq!(t.suspend(), Ok(0));
        let x87 = std::array::from_fn(|i| std::array::from_fn(|j| (16 * i + j) as u8));
        t.in_call(0x7000, &x87);
        let (at, registers) = t.wait_stopped(std::time::Duration::from_secs(1), || {}).expect("在系统调用里");
        assert_eq!((at, registers), (Where::Call, None));
        assert_eq!((t.call_at(), t.call_x87()), (0x7000, x87));
        assert_eq!(t.resume(), 1);
        assert_eq!(t.call_at(), 0);
        assert!(!t.pending());
    }

    /// 取寄存器时要它停着，和程序看得见的挂起次数分开记：满 127 次的照样要得到，SuspendThread、ResumeThread 答的数不变；
    /// 两样都没了才让它跑（stopping.c 的 `full`）
    #[test]
    fn holding_a_thread_does_not_show_in_the_suspend_count() {
        let t = Thread::new(0);
        assert_eq!((t.hold(), t.hold()), (Ok(true), Ok(false)), "只有头一个要去叫它停");
        assert!(t.is_suspended());
        assert_eq!((t.suspend(), t.resume(), t.resume()), (Ok(0), 1, 0));
        t.release();
        assert!(t.is_suspended(), "还有一处要它停着");
        t.release();
        assert!(!t.pending());
        for _ in 0..127 {
            t.suspend().unwrap();
        }
        assert_eq!(t.hold(), Ok(false));
        t.release();
        assert_eq!((t.is_suspended(), t.resume()), (true, 127));
    }

    /// 说过自己停在哪了的，还没去等也算停着，换得了它的寄存器；没人要它停着，去等也马上回来
    #[test]
    fn a_thread_that_says_where_it_stands_counts_as_stopped() {
        use crate::context::{Where, SIZE};
        let t = Thread::new(0);
        t.stands_at(Box::new([7; SIZE]));
        t.hold().unwrap();
        let most = std::time::Duration::ZERO;
        assert_eq!(t.wait_stopped(most, || panic!("不用再叫")), Ok((Where::Program, Some(Box::new([7; SIZE])))));
        t.release();
        assert_eq!(t.stay(), None);
        t.hold().unwrap();
        assert_eq!(t.wait_stopped(most, || {}), Err(Status::UNSUCCESSFUL), "走了，不算还停着");
        t.release();
    }

    /// 恢复了、可是还有人在取它的寄存器：接着停着，取完了才走，停在哪也还记着
    #[test]
    fn a_held_thread_stays_even_when_resumed() {
        use crate::context::{Where, SIZE};
        const SOON: std::time::Duration = std::time::Duration::from_secs(5);
        let t = Arc::new(Thread::new(0));
        t.suspend().unwrap();
        let there = t.clone();
        let stopper = std::thread::spawn(move || there.stop_in_program(Box::new([7; SIZE])));
        t.wait_stopped(SOON, || {}).unwrap();
        t.hold().unwrap();
        assert_eq!(t.resume(), 1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(!stopper.is_finished());
        assert_eq!(t.wait_stopped(SOON, || {}).unwrap(), (Where::Program, Some(Box::new([7; SIZE]))));
        t.release();
        assert_eq!(stopper.join().unwrap(), None);
    }

    /// 结束自己的要等取寄存器的做完；做完以后再要的答已经结束了，正等着它停的马上知道
    #[test]
    fn a_thread_ends_only_after_everyone_let_go() {
        let t = Arc::new(Thread::new(0));
        t.started();
        t.hold().unwrap();
        let there = t.clone();
        let ending = std::thread::spawn(move || there.exit(5));
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(t.exit_code(), None);
        t.release();
        ending.join().unwrap();
        assert_eq!((t.exit_code(), t.hold()), (Some(5), Err(Status::THREAD_IS_TERMINATING)));
        // 挂起着的结束了：等它停的不白等
        let t = Arc::new(Thread::new(0));
        t.started();
        t.suspend().unwrap();
        let there = t.clone();
        let ending = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            there.exit(5)
        });
        let from = std::time::Instant::now();
        let most = std::time::Duration::from_secs(60);
        assert_eq!(t.wait_stopped(most, || {}), Err(Status::THREAD_IS_TERMINATING));
        assert!(from.elapsed() < most / 2);
        ending.join().unwrap();
    }

    /// 恢复了又马上挂起，停着的线程还没醒过来：停在哪要再说一回，不然等它停的人一直等不到
    #[test]
    fn stopping_again_before_it_wakes_is_told_again() {
        use crate::context::{Where, X87};
        const SOON: std::time::Duration = std::time::Duration::from_secs(5);
        let t = Arc::new(Thread::new(0));
        t.suspend().unwrap();
        let there = t.clone();
        let stopped = std::thread::spawn(move || there.stop_in_call(0x7000, &X87::default(), || {}));
        for _ in 0..200 {
            assert_eq!(t.wait_stopped(SOON, || {}), Ok((Where::Call, None)));
            // 两样连着，中间不放锁：它一定来不及醒
            let mut state = t.state();
            state.suspended = 0;
            t.let_go(&state);
            t.halt(&state);
            state.suspended = 1;
        }
        t.resume();
        assert_eq!(stopped.join().unwrap(), None);
        // 要离开这次调用的，说过的擦掉了就不再等
        t.suspend().unwrap();
        t.in_call(0x7000, &X87::default());
        let there = t.clone();
        let leaving = std::thread::spawn(move || there.leave_call(0x7000, || {}));
        std::thread::sleep(std::time::Duration::from_millis(20));
        {
            let mut state = t.state();
            state.suspended = 0;
            t.let_go(&state);
            t.halt(&state);
            state.suspended = 1;
        }
        assert_eq!(leaving.join().unwrap(), None);
    }

    /// 不回到原处的调用（NtContinue 这类）：说过停在它里面的，等取的人做完再走，换的交回来（叫的人扔掉）；没说过的不等，
    /// 走到新地方再停
    #[test]
    fn a_call_that_does_not_return_is_left_before_its_registers_are_used() {
        use crate::context::{SIZE, X87};
        let t = Arc::new(Thread::new(0));
        t.hold().unwrap();
        assert_eq!(t.leave_call(0x7000, || {}), None, "没说过：不等");
        assert!(t.pending());
        t.in_call(0x7000, &X87::default());
        let there = t.clone();
        let leaving = std::thread::spawn(move || there.leave_call(0x7000, || {}));
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(!leaving.is_finished(), "说过：等到放开");
        t.want([3; SIZE]);
        t.release();
        assert_eq!(leaving.join().unwrap().as_deref(), Some(&[3; SIZE]));
        assert!(!t.pending());
    }

    /// 离开调用的时候又有人来取：改口以前等到放开，放开了马上又挂起的，照新地方取，取不到在旧地方换过的那一份
    /// （stopping.c 的 `returning_put_back`：取到了就把里面那次的寄存器放回外面那次，回调白白又回去一遍，没完没了地出 C0000258）
    #[test]
    fn registers_changed_in_a_call_that_was_left_are_not_seen_at_the_next_place() {
        use crate::context::{Where, SIZE, X87};
        for _ in 0..200 {
            let t = Arc::new(Thread::new(0));
            t.suspend().unwrap();
            t.in_call(0x7000, &X87::default());
            let there = t.clone();
            // 改口以后信号才到的，说的是新地方
            let leaving =
                std::thread::spawn(move || there.leave_call(0x7000, || there.in_call(0x8000, &X87::default())));
            std::thread::sleep(std::time::Duration::from_micros(200));
            assert_eq!(t.call_at(), 0x7000, "放开以前不改口");
            t.want([4; SIZE]);
            {
                // 两样连着，中间不放锁：它一定来不及醒
                let mut state = t.state();
                state.suspended = 0;
                t.let_go(&state);
                t.halt(&state);
                state.suspended = 1;
            }
            assert_eq!(t.wait_stopped(std::time::Duration::from_secs(5), || {}), Ok((Where::Call, None)));
            assert_eq!(t.call_at(), 0x8000);
            assert_eq!(leaving.join().unwrap().as_deref(), Some(&[4; SIZE]));
        }
    }

    /// 信号来时正在进出系统调用的几条指令里：没停，等的人再叫一次；再叫时停在调用里了，就答停在哪
    #[test]
    fn a_thread_between_places_is_asked_again() {
        use crate::context::{Where, X87};
        let t = Thread::new(0);
        t.suspend().unwrap();
        t.not_here();
        let asked = std::cell::Cell::new(0);
        let ask = || {
            asked.set(asked.get() + 1);
            if asked.get() < 3 {
                t.not_here();
            } else {
                t.in_call(0x7000, &X87::default());
            }
        };
        assert_eq!(t.wait_stopped(std::time::Duration::from_secs(5), ask), Ok((Where::Call, None)));
        assert_eq!((t.call_at(), asked.get()), (0x7000, 3));
        t.not_here();
        assert_eq!(t.call_at(), 0x7000, "说过停在哪的，不改口");
    }

    /// 停在系统调用里时换了寄存器：恢复了、那次调用还没答完，换的一直留着（再挂起来取得到），回去那一刻才拿走，只拿一次
    /// （context.c 的 `redirect_before`、`redirect_after`、`asleep_again_*`）
    #[test]
    fn registers_changed_in_a_call_wait_until_it_returns() {
        use crate::context::{Where, SIZE, X87};
        const SOON: std::time::Duration = std::time::Duration::from_secs(1);
        let t = Thread::new(0);
        assert_eq!(t.suspend(), Ok(0));
        t.in_call(0x7000, &X87::default());
        t.want([5; SIZE]);
        assert_eq!(t.resume(), 1);
        // 没挂起着，可是回去以前要停一停
        assert!(t.pending() && !t.is_suspended());
        assert_eq!(t.suspend(), Ok(0));
        assert!(t.is_suspended());
        t.in_call(0x7000, &X87::default());
        assert_eq!(t.wait_stopped(SOON, || {}).unwrap(), (Where::Call, Some(Box::new([5; SIZE]))));
        assert_eq!(t.resume(), 1);
        // 中途回程序跑回调的，先收着，回来了还它
        let mut said = 0x7000;
        let aside = t.leave_call(0x7000, || said = 0).expect("换过");
        assert_eq!((said, t.pending(), t.leave_call(0x7000, || {})), (0, false, None));
        t.back_in_call(aside);
        assert!(t.pending() && !t.is_suspended());
        assert_eq!(t.stop_in_call(0x7000, &X87::default(), || {}).as_deref(), Some(&[5; SIZE]));
        assert!(!t.pending());
        assert_eq!(t.stop_in_call(0x7000, &X87::default(), || {}), None);
    }

    /// 32 位的停在系统调用里：浮点只放进那一块一次，到它回去为止；下一次调用重新放
    #[test]
    fn the_narrow_float_is_laid_down_once_per_call() {
        use crate::context::X87;
        let t = Thread::new(0);
        assert_eq!(t.suspend(), Ok(0));
        t.in_call(0x7000, &X87::default());
        assert!(t.first_narrow_float() && !t.first_narrow_float());
        assert_eq!(t.resume(), 1);
        assert!(t.pending(), "回去以前要收拾");
        assert_eq!(t.stop_in_call(0x7000, &X87::default(), || {}), None);
        assert!(!t.pending() && t.first_narrow_float());
    }

    /// 调试寄存器跟着线程：设什么记什么
    #[test]
    fn debug_registers_stay_with_the_thread() {
        let t = Thread::new(0);
        assert_eq!(t.debug(), [0; 6]);
        t.set_debug([1, 2, 3, 4, 0, 5]);
        assert_eq!(t.debug(), [1, 2, 3, 4, 0, 5]);
    }

    /// q_procinfo.h 的 NtGetNextThread/walk、NtSetInformationThread/name 在这一层的样子：按线程号往后列、跳过结束了的；
    /// 新线程没有名字，设什么读回什么（空的也行）；建的时刻在开线程那一刻附近
    #[test]
    fn threads_are_listed_in_order_and_keep_their_names() {
        let before = crate::info::system_time(std::time::SystemTime::now());
        let (a, b, c) = (Arc::new(Thread::new(0)), Arc::new(Thread::new(0)), Arc::new(Thread::new(0)));
        for t in [&a, &b, &c] {
            t.register();
        }
        assert!(a.created() >= before && a.created() <= crate::info::system_time(std::time::SystemTime::now()));
        b.exit(0);
        let after_a = Thread::next_after(Some(a.id())).unwrap();
        assert!(after_a.id() > a.id() && after_a.id() != b.id(), "结束了的跳过");
        assert!(Thread::all().iter().any(|t| t.id() == c.id()) && !Thread::all().iter().any(|t| t.id() == b.id()));
        assert!(a.name().is_empty());
        a.set_name("keainie".encode_utf16().collect());
        assert_eq!(String::from_utf16_lossy(&a.name()), "keainie");
        a.set_name(Vec::new());
        assert!(a.name().is_empty());
        assert_eq!(a.host(), 0);
        a.set_host(7);
        assert_eq!(a.host(), 7);
    }

    /// Codex T-224：挂着就结束了的子进程，之后恢复不再放它跑，放行用的东西（通道）结束时就放掉
    #[test]
    fn resuming_after_the_end_elsewhere_runs_nothing() {
        use std::sync::atomic::AtomicU32;
        let runs = Arc::new(AtomicU32::new(0));
        let held = Arc::new(());
        let (counter, keep) = (Arc::clone(&runs), Arc::clone(&held));
        let thread = Thread::elsewhere(
            Main { process: 9, id: 99, start: 0, teb: 0 },
            Box::new(move |_| {
                let _keep = keep;
                counter.fetch_add(1, Ordering::AcqRel);
            }),
        );
        thread.ended_elsewhere(5);
        assert_eq!(Arc::strong_count(&held), 1, "结束时放行的东西就放掉了");
        thread.resume();
        assert_eq!(runs.load(Ordering::Acquire), 0);
    }

    #[test]
    fn a_thread_handed_over_is_only_watched() {
        let about = About { process: 0x1000, id: 0x204, start: 0x40_1000, teb: 0x7000, created: 5, over: None };
        let tie = Arc::new(());
        let thread = Thread::handed_over(about, Box::new(Arc::clone(&tie)));
        // 真 Windows 2025 的 `XT/take`：号、进程号都是那边的，等不到、还没有退出码
        assert_eq!((thread.about(), basic(&thread)[2].1, thread.exit_code()), (about, 0x1000, None));
        // 那边在跑：这边恢复它什么都不放，冒充也交不过去
        assert!(thread.is_out_of_reach());
        assert!(thread.runs_abroad(), "交过来的一直在那边跑着，不是还没放它跑的");
        assert_eq!(thread.resume(), 0);
        assert_eq!(thread.impersonate(None), Err(Status::NOT_IMPLEMENTED));
        // 那边结束了，连接留到对象没了才放
        thread.ended_elsewhere(7);
        assert_eq!((thread.exit_code(), thread.about().over, Arc::strong_count(&tie)), (Some(7), Some(7), 2));
        drop(thread);
        assert_eq!(Arc::strong_count(&tie), 1);
        // 再往下交的：已经结束了的直接答
        assert_eq!(
            Thread::handed_over(About { over: Some(7), ..about }, Box::new(())).watched_from_elsewhere(),
            Some(7)
        );
    }

    #[test]
    fn a_thread_elsewhere_runs_once_and_never_counts_here() {
        use crate::token::Level;
        let runs = Arc::new(AtomicUsize::new(0));
        let counted = runs.clone();
        let thread = Thread::elsewhere(
            Main { process: 0x1000, id: 0x204, start: 0x7000, teb: 0x9000 },
            Box::new(move |worn| {
                assert_eq!(worn.map(|token| token.level()), Some(Level::Identification));
                counted.fetch_add(1, Ordering::SeqCst);
            }),
        );
        // 还没放它跑：冒充着的令牌放行时一起交过去；放了以后改不着那边的，不装作改了
        let token = crate::token::Token::this_process();
        let worn = |level| Some(Arc::new(token.duplicate(Some(level), false).unwrap()));
        assert_eq!(thread.impersonate(worn(Level::Impersonation)), Ok(()));
        assert_eq!(thread.impersonate(worn(Level::Identification)), Ok(()));
        assert_eq!((thread.id(), thread.exit_code()), (0x204, None));
        // 查它时进程号是那边的
        assert_eq!(basic(&thread)[2].1, 0x1000);
        // 第一次恢复：原来挂起 1 次，放那边跑；再恢复是 0，不再放
        assert_eq!(thread.resume(), 1);
        assert_eq!(thread.impersonate(None), Err(Status::NOT_IMPLEMENTED));
        assert_eq!(thread.resume(), 0);
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        // 那边结束：只记第一次的退出码（「还有几条在跑」别的测试也在改，这里不比）
        thread.ended_elsewhere(0x2345_6700);
        thread.ended_elsewhere(7);
        assert_eq!(thread.exit_code(), Some(0x2345_6700));
    }

    /// 登记过监看的线程结束：还等着的那份响（Window/notify_thread）；同一把键登记多少回只记一回，键没了的扔掉
    #[test]
    fn an_ending_thread_rings_what_it_watches() {
        use crate::registry::{OpenKey, Registry, REG_NOTIFY_CHANGE_LAST_SET};
        let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let registry = Registry::new("S-1-5-21-0-0-0-1000");
        let make = |name: &str| {
            let path = wide(&format!("\\Registry\\Machine\\Software\\{name}"));
            registry.create(None, &path, &[], 0, 0).unwrap().0
        };
        let (gone, kept) = (make("gone"), make("kept"));
        let (me, other) = (Thread::new(0), Thread::new(0));
        let open = OpenKey::new(kept.clone(), 0);
        let (mine, others) = (Arc::new(crate::Event::new(false, false)), Arc::new(crate::Event::new(false, false)));
        me.watches(&gone);
        gone.delete().unwrap();
        drop(gone);
        for _ in 0..3 {
            open.watch(Some(me.id()), REG_NOTIFY_CHANGE_LAST_SET, false, mine.clone()).unwrap();
            me.watches(&kept);
        }
        open.watch(Some(other.id()), REG_NOTIFY_CHANGE_LAST_SET, false, others.clone()).unwrap();
        other.watches(&kept);
        assert_eq!(me.watching.lock().unwrap().len(), 1);
        me.started();
        me.exit(0);
        assert_eq!((mine.is_set(), others.is_set()), (true, false));
    }

    #[test]
    fn a_suspended_thread_waits_until_resumed_as_often_as_suspended() {
        let thread = Arc::new(Thread::suspended(0x1000, 2));
        let (ran, waiter) = (Arc::new(AtomicUsize::new(0)), thread.clone());
        let ran2 = ran.clone();
        let mac = std::thread::spawn(move || {
            waiter.wait_until_resumed();
            ran2.store(1, Ordering::SeqCst);
        });
        assert_eq!(thread.resume(), 2);
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(ran.load(Ordering::SeqCst), 0, "还挂起着一次");
        assert_eq!(thread.resume(), 1);
        mac.join().unwrap();
        assert_eq!(ran.load(Ordering::SeqCst), 1);
        assert_eq!(thread.resume(), 0, "没挂起的恢复答 0");
    }

    #[test]
    fn ids_are_different_nonzero_multiples_of_four() {
        let (a, b) = (Thread::new(0), Thread::new(0));
        assert_ne!(a.id(), b.id());
        assert!(a.id() != 0 && a.id() % 4 == 0 && b.id() % 4 == 0);
        let mut ids = Ids { next: 0x104, end: u64::MAX };
        let taken: Vec<u64> = (0..3).map(|_| take_id(&mut ids, 0x108, || None)).collect();
        assert_eq!(taken, [0x104, 0x10c, 0x110], "跳过进程号");
        // 一批用完了再要一批；要不到就接着数
        let mut ids = Ids { next: 0x104, end: 0x104 };
        let first: Vec<u64> = (0..IDS_AT_ONCE).map(|_| take_id(&mut ids, 0, || Some(0x8_0000))).collect();
        assert_eq!((first[0], first[63]), (0x8_0000, 0x8_00fc));
        assert_eq!(take_id(&mut ids, 0x9_0000, || Some(0x9_0000)), 0x9_0004);
        let mut ids = Ids { next: 0x9_0100, end: 0x9_0100 };
        assert_eq!([(); 2].map(|()| take_id(&mut ids, 0, || None)), [0x9_0100, 0x9_0104]);
    }

    #[test]
    fn the_basic_information_says_still_active_until_it_ends() {
        let thread = Thread::suspended(0x1000, 0);
        thread.set_teb(0x7000_0000);
        let exit = |t: &Thread| basic(t)[0].1;
        assert_eq!(exit(&thread), u64::from(STILL_ACTIVE));
        assert_eq!(basic(&thread)[1].1, 0x7000_0000);
        assert_eq!(basic(&thread)[2].1, u64::from(crate::process::this_id()));
        assert_eq!(basic(&thread)[3].1, thread.id());
        thread.started();
        thread.exit(42);
        assert!(!thread.exit(7), "第二次不算");
        assert_eq!(exit(&thread), 42, "只记第一次的");
    }

    #[test]
    fn entered_thread_is_current_until_dropped() {
        assert!(Thread::current().is_none());
        let main = Arc::new(Thread::new(0x1000));
        assert_eq!(Thread::current_id(), 0);
        let outer = main.enter();
        assert_eq!(Thread::current_id(), main.id());
        assert_eq!(Thread::current().map(|t| t.start()), Some(0x1000));
        {
            let other = Arc::new(Thread::new(0x2000));
            let _inner = other.enter();
            assert_eq!(Thread::current_id(), other.id());
            assert_eq!(Thread::current().map(|t| t.start()), Some(0x2000));
            // 别的 Mac 线程不受影响
            std::thread::spawn(|| assert!(Thread::current().is_none())).join().unwrap();
        }
        assert_eq!(Thread::current().map(|t| t.start()), Some(0x1000), "里面那个丢了，换回外面的");
        assert_eq!(Thread::current_id(), main.id());
        drop(outer);
        assert_eq!(Thread::current_id(), 0);
        assert!(Thread::current().is_none());
    }
}
