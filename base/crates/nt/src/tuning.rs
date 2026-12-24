// SPDX-License-Identifier: LGPL-2.1-or-later
//! 进程、线程的各种「怎么跑」：优先级、处理器掩码、理想处理器、临时提升、读写和内存的优先级、省电
//! （`NtSetInformationThread`、`NtSetInformationProcess` 和对应的查）。
//!
//! 依据：文档「Scheduling Priorities」「SetThreadPriority」「SetPriorityClass」「SetThreadAffinityMask」「SetProcessAffinityMask」
//! 「SetThreadInformation」「SetProcessInformation」；没有公开文档的类，怎么答照真 Windows
//! （tools/nt-answers/q_infoset.h、q_infoset2.h，注释里带 `/` 的是题名）。这里只记、只算，叫 Mac 照着排由宿主做。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::Status;

/// 优先级类别（文档「Scheduling Priorities」的那张表；号照真 Windows `/priority_class_*` 的 win32 一格对出来）
pub const CLASS_IDLE: u8 = 1;
pub const CLASS_NORMAL: u8 = 2;
pub const CLASS_HIGH: u8 = 3;
pub const CLASS_REALTIME: u8 = 4;
pub const CLASS_BELOW_NORMAL: u8 = 5;
pub const CLASS_ABOVE_NORMAL: u8 = 6;

/// 类别的基本优先级（文档「Scheduling Priorities」；0 当普通，`/priority_class_0` 的 base=8）
fn class_base(class: u8) -> Option<i32> {
    Some(match class {
        0 | CLASS_NORMAL => 8,
        CLASS_IDLE => 4,
        CLASS_HIGH => 13,
        CLASS_REALTIME => 24,
        CLASS_BELOW_NORMAL => 6,
        CLASS_ABOVE_NORMAL => 10,
        _ => return None,
    })
}

/// 绝对优先级从 16 起是实时的，要 SeIncreaseBasePriorityPrivilege（`/user_priority_16`、`/admin_priority_16` 都答 C0000061：
/// 管理员也没打开它）；底座的令牌是普通用户
const REAL_TIME: i32 = 16;
/// 最高的优先级（文档「Scheduling Priorities」：0 到 31）
const HIGHEST: i32 = 31;

/// 「饱和」：不管类别，直接到最高（15）、最低（1）（文档「SetThreadPriority」的 THREAD_PRIORITY_TIME_CRITICAL、_IDLE）。
/// Nt 这一层真 Windows 收 16、-16（`/base_priority_16`、`_m16`），不收 15、-15：那是它的 kernelbase 换过来的。
/// 借来的 kernelbase 把 SetThreadPriority 的 15、-15 原样传下来、GetThreadPriority 原样交回去，所以这里也收，存什么读回什么
const SATURATED: [i32; 4] = [16, -16, 15, -15];
/// 文档「SetThreadPriority」的 THREAD_MODE_BACKGROUND_BEGIN、_END。真 Windows 的 Nt 这一层不收（`/base_priority_10000`），
/// 由它的 kernelbase 换成别的做；借来的 kernelbase 原样传下来，所以在这里做，效果照 `/background_*`
pub const BACKGROUND_BEGIN: i32 = 0x10000;
pub const BACKGROUND_END: i32 = 0x20000;
/// 后台时线程优先级、读写优先级、内存优先级（`/background_begin`：win32=-4 io=0 page=1）
const BACKGROUND: (i32, u32, u32) = (-4, 0, 1);

/// 文档「Winerror.h」里的 ERROR_THREAD_MODE_ALREADY_BACKGROUND（400）、ERROR_THREAD_MODE_NOT_BACKGROUND（401），
/// 照文档「NTSTATUS_FROM_WIN32」（设施 7）包成 NTSTATUS，借来的 ntdll 换回错误码时原样拿出来（`/background_twice`、`_end_twice`）
const ALREADY_BACKGROUND: Status = Status(0xC007_0190);
const NOT_BACKGROUND: Status = Status(0xC007_0191);

/// 读写优先级默认是普通（文档「FILE_INFO_BY_HANDLE_CLASS」的 IoPriorityHintNormal 是 2），内存优先级默认 5
/// （文档「MEMORY_PRIORITY_INFORMATION」的 MEMORY_PRIORITY_NORMAL）
const IO_NORMAL: u32 = 2;
const PAGE_NORMAL: u32 = 5;

/// 读写优先级收 0、1、2；3（高）要特权，更大的不认（`/io_priority_*`、`/user_io_high`）
pub fn check_io(value: u32) -> Result<(), Status> {
    match value {
        0..=2 => Ok(()),
        3 => Err(Status::PRIVILEGE_NOT_HELD),
        _ => Err(Status::INVALID_PARAMETER),
    }
}

/// 内存优先级收 1 到 5（`/page_priority_*`）
pub fn check_page(value: u32) -> Result<(), Status> {
    if (1..=5).contains(&value) {
        Ok(())
    } else {
        Err(Status::INVALID_PARAMETER)
    }
}

/// 省电的三个数（文档「THREAD_POWER_THROTTLING_STATE」「PROCESS_POWER_THROTTLING_STATE」）：版本 1、管哪几样、要哪几样。
/// `known` 是认得的几样。管的不认得、要的没管都是 C000000D（`/throttle_*`）；真 Windows 2025 的进程那边多认两样
/// （`throttle_control_2`、`throttle_timer` 都成功）
pub fn check_throttle([version, control, state]: [u32; 3], known: u32) -> Result<(), Status> {
    if version == 1 && control & !known == 0 && state & !control == 0 {
        Ok(())
    } else {
        Err(Status::INVALID_PARAMETER)
    }
}
pub const THREAD_THROTTLES: u32 = 1;
pub const PROCESS_THROTTLES: u32 = 7;

/// 一条线程的
#[derive(Debug)]
pub struct Tuning(Mutex<State>);

#[derive(Debug)]
struct State {
    /// 相对类别的加减（-2 到 2，或者饱和）
    increment: i32,
    /// 直接设的绝对优先级（查线程第 2 类设的）；换类别、再设加减就没了（`/class_after_absolute`）
    absolute: Option<i32>,
    /// 0 是没设过：跟着进程的
    affinity: u64,
    ideal: Option<u32>,
    no_boost: bool,
    hidden: bool,
    io: Option<u32>,
    page: Option<u32>,
    throttle: [u32; 2],
    /// 在后台模式里：进去以前的读写、内存优先级
    background: Option<(Option<u32>, Option<u32>)>,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning(Mutex::new(State {
            increment: 0,
            absolute: None,
            affinity: 0,
            ideal: None,
            no_boost: false,
            hidden: false,
            io: None,
            page: None,
            throttle: [0, 0],
            background: None,
        }))
    }
}

impl Tuning {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn increment(&self) -> i32 {
        self.state().increment
    }
    /// 设加减。`own` 是设的是不是当前线程自己：后台模式只能给自己设（`/background_other_thread` 答错误码 87）
    pub fn set_increment(&self, value: i32, own: bool) -> Result<(), Status> {
        let mut state = self.state();
        match value {
            BACKGROUND_BEGIN | BACKGROUND_END if !own => return Err(Status::INVALID_PARAMETER),
            BACKGROUND_BEGIN => {
                if state.background.is_some() {
                    return Err(ALREADY_BACKGROUND);
                }
                state.background = Some((state.io, state.page));
                let (increment, io, page) = BACKGROUND;
                (state.increment, state.io, state.page) = (increment, Some(io), Some(page));
            }
            // 出来以后优先级是 0，读写、内存优先级回到以前的（`/background_end`）
            BACKGROUND_END => {
                let (io, page) = state.background.take().ok_or(NOT_BACKGROUND)?;
                (state.increment, state.io, state.page) = (0, io, page);
            }
            _ if (-2..=2).contains(&value) || SATURATED.contains(&value) => state.increment = value,
            _ => return Err(Status::INVALID_PARAMETER),
        }
        state.absolute = None;
        Ok(())
    }
    /// 直接设绝对优先级（`/priority_*`）：1 到 15；实时的要特权；0、32 起不认
    pub fn set_absolute(&self, value: i32) -> Result<(), Status> {
        match value {
            1..REAL_TIME => self.state().absolute = Some(value),
            REAL_TIME..=HIGHEST => return Err(Status::PRIVILEGE_NOT_HELD),
            _ => return Err(Status::INVALID_PARAMETER),
        }
        Ok(())
    }
    /// 进程换了类别：直接设的绝对优先级没了（`/class_after_absolute`、`_back`）
    pub fn class_changed(&self) {
        self.state().absolute = None;
    }
    /// 现在的绝对优先级（查线程基本信息的第 0x28 字节、第 25 类）：类别的基本优先级加上加减，在 1 到 15 之间；
    /// 饱和的是 15、1（`/class_and_saturated`）
    pub fn priority(&self, process: &ProcessTuning) -> i32 {
        let state = self.state();
        if let Some(absolute) = state.absolute {
            return absolute;
        }
        match state.increment {
            15 | 16 => REAL_TIME - 1,
            -16 | -15 => 1,
            increment => (process.base_priority() + increment).clamp(1, REAL_TIME - 1),
        }
    }
    /// 线程的处理器掩码：设过的，不然是进程的
    pub fn affinity(&self, process: u64) -> u64 {
        match self.state().affinity {
            0 => process,
            own => own,
        }
    }
    /// 设掩码。`process` 是进程现在的，`system` 是整台机器的。全 1 当进程的全部（`/affinity_all_ones`）；没有的处理器不看
    /// （`/affinity_beyond`）；一个有的都没有（`/affinity_zero`、`/affinity_only_beyond`）、超出进程的
    /// （`/affinity_wider_than_process`、`_outside_process`）都是 C000000D
    pub fn set_affinity(&self, mask: u64, process: u64, system: u64) -> Result<(), Status> {
        let mask = if mask == u64::MAX { process } else { mask & system };
        if mask == 0 || mask & !process != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        self.state().affinity = mask;
        Ok(())
    }
    /// 不再自己设：跟着进程（换进程的掩码、给一个空的组掩码都这样，`/affinity_back_threads`、`/group_affinity_zero_then`）
    pub fn follow_process(&self) {
        self.state().affinity = 0;
    }
    /// 理想处理器；没设过的用 `given`（真 Windows 给每条新线程轮着派一个）
    pub fn ideal(&self, given: u32) -> u32 {
        self.state().ideal.unwrap_or(given)
    }
    pub fn set_ideal(&self, processor: u32) {
        self.state().ideal = Some(processor);
    }
    /// 关了临时提升没有：自己设过的，或者进程关了（`/boost_reaches_threads`：设进程的，线程都跟着变，所以设进程时写到每条线程上）
    pub fn no_boost(&self) -> bool {
        self.state().no_boost
    }
    pub fn set_no_boost(&self, off: bool) {
        self.state().no_boost = off;
    }
    /// 不让调试器看见（文档「NtSetInformationThread」的 ThreadHideFromDebugger）：设了就去不掉
    pub fn hidden(&self) -> bool {
        self.state().hidden
    }
    pub fn hide(&self) {
        self.state().hidden = true;
    }
    pub fn io(&self, process: &ProcessTuning) -> u32 {
        self.state().io.unwrap_or_else(|| process.io())
    }
    pub fn set_io(&self, value: u32) -> Result<(), Status> {
        check_io(value)?;
        self.state().io = Some(value);
        Ok(())
    }
    pub fn page(&self, process: &ProcessTuning) -> u32 {
        self.state().page.unwrap_or_else(|| process.page())
    }
    pub fn set_page(&self, value: u32) -> Result<(), Status> {
        check_page(value)?;
        self.state().page = Some(value);
        Ok(())
    }
    pub fn throttle(&self) -> [u32; 2] {
        self.state().throttle
    }
    pub fn set_throttle(&self, value: [u32; 3]) -> Result<(), Status> {
        check_throttle(value, THREAD_THROTTLES)?;
        self.state().throttle = [value[1], value[2]];
        Ok(())
    }
}

/// 一个进程怎么跑，别的进程也查得到的几样（查进程的第 0、18、21、22 类）。每个进程自己的，别的进程要问它；结束以后真 Windows
/// 照样答最后的样子（chromium/secname3.c 的 `ended_all`、`killed_all`），所以跟着退出码一起交给等着的，记在他们的进程对象上
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub foreground: bool,
    /// 优先级类别
    pub class: u8,
    /// 基本优先级（类别的，或者直接设的）
    pub base: u8,
    /// 关了临时提升
    pub no_boost: bool,
    /// 0 是没设过：全部处理器
    affinity: u64,
}

impl Look {
    /// 刚开的
    pub const NEW: Look = Look { foreground: false, class: CLASS_NORMAL, base: 8, no_boost: false, affinity: 0 };

    pub fn affinity(&self, system: u64) -> u64 {
        match self.affinity {
            0 => system,
            own => own,
        }
    }

    /// 换类别，规矩同 [`ProcessTuning::set_class`]。真 Windows 上结束了的进程还换得了、读回来是新的，掩码、临时提升就不行了
    /// （chromium/secname3.c 的 `over_set`、`over_after_set`）
    pub fn with_class(self, class: u8) -> Result<Look, Status> {
        let base = class_base(class).ok_or(Status::INVALID_PARAMETER)?;
        let (class, base) = if class == CLASS_REALTIME { (CLASS_HIGH, 13) } else { (class, base) };
        Ok(Look { class, base: base as u8, ..self })
    }

    /// 它开的子进程一开始的样子。文档「CreateProcessW」的 dwCreationFlags：没说类别的是普通，只有父进程是 IDLE、BELOW_NORMAL 时
    /// 跟父进程；文档「SetProcessAffinityMask」：「Process affinity is inherited by any child process」。
    /// 临时提升不跟（chromium/secname3.c 的 `from_idle` 这几行）
    pub fn for_child(self) -> Look {
        let class = if matches!(self.class, CLASS_IDLE | CLASS_BELOW_NORMAL) { self.class } else { CLASS_NORMAL };
        Look { affinity: self.affinity, ..Look::NEW.with_class(class).unwrap_or(Look::NEW) }
    }

    /// 交给别的进程的样子：两个数
    pub const fn to_words(self) -> [u64; 2] {
        let bytes = [self.foreground as u8, self.class, self.base, self.no_boost as u8, 0, 0, 0, 0];
        [u64::from_le_bytes(bytes), self.affinity]
    }
    pub fn from_words([first, affinity]: [u64; 2]) -> Look {
        let [foreground, class, base, no_boost, ..] = first.to_le_bytes();
        Look { foreground: foreground != 0, class, base, no_boost: no_boost != 0, affinity }
    }
}

impl Default for Look {
    fn default() -> Look {
        Look::NEW
    }
}

/// 这个进程的
#[derive(Debug)]
pub struct ProcessTuning {
    state: Mutex<ProcessState>,
    /// [`Look`] 的两个数，跟着 `state` 变：崩溃的信号处理里也要交出去，那里不能等锁
    look: [AtomicU64; 2],
}

#[derive(Debug)]
struct ProcessState {
    /// 是不是前台、类别（查进程第 18 类的两个字节）
    foreground: bool,
    class: u8,
    /// 直接设的基本优先级（设进程第 5 类）
    base: Option<i32>,
    /// 0 是没设过：全部处理器
    affinity: u64,
    no_boost: bool,
    io: u32,
    page: u32,
    throttle: [u32; 2],
    leap: u32,
    debug_flags: u32,
    /// 工作集的下限、上限（文档「SetProcessWorkingSetSize」）
    working_set: (u64, u64),
    /// 各项减灾设的（文档「PROCESS_MITIGATION_POLICY」）
    mitigation: [Option<u32>; MITIGATIONS],
}

/// 这个进程的（一个底座只跑一个进程）
pub static PROCESS: ProcessTuning = ProcessTuning::new();

/// 有几项减灾（真 Windows 2025 的 `info_mitigation`：0、5、17 起都答 C00000BB）
const MITIGATIONS: usize = 17;
/// 工作集默认的下限、上限（`/user_process_quota_ws_now`：min=32000 max=159000）；最少 0x14000（`/working_set_tiny`）
const WORKING_SET: (u64, u64) = (0x3_2000, 0x15_9000);
const WORKING_SET_LEAST: u64 = 0x1_4000;

impl ProcessTuning {
    pub const fn new() -> ProcessTuning {
        let [first, second] = Look::NEW.to_words();
        let look = [AtomicU64::new(first), AtomicU64::new(second)];
        let state = Mutex::new(ProcessState {
            foreground: false,
            class: CLASS_NORMAL,
            base: None,
            affinity: 0,
            no_boost: false,
            io: IO_NORMAL,
            page: PAGE_NORMAL,
            throttle: [0, 0],
            leap: 0,
            debug_flags: 1,
            working_set: WORKING_SET,
            mitigation: [None; MITIGATIONS],
        });
        ProcessTuning { state, look }
    }
    fn state(&self) -> MutexGuard<'_, ProcessState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// 改 [`Look`] 里有的几样都从这里走：改完照着更新
    fn change(&self, change: impl FnOnce(&mut ProcessState)) {
        let mut state = self.state();
        change(&mut state);
        let look = Look {
            foreground: state.foreground,
            class: state.class,
            base: state.base.or_else(|| class_base(state.class)).unwrap_or(8) as u8,
            no_boost: state.no_boost,
            affinity: state.affinity,
        };
        for (place, word) in self.look.iter().zip(look.to_words()) {
            place.store(word, Ordering::Release);
        }
    }
    /// 现在的样子。不等锁，信号处理里也能问
    pub fn look(&self) -> Look {
        Look::from_words(self.look.each_ref().map(|word| word.load(Ordering::Acquire)))
    }
    /// 刚开的子进程：照父进程给的开始（[`Look::for_child`]）
    pub fn start_as(&self, look: Look) {
        self.change(|state| (state.class, state.affinity) = (look.class, look.affinity));
    }
    /// 换类别（`/priority_class_*`）。前台那一格读回来是 0（`/priority_class_foreground` 的 back=0002）。
    /// 实时的要特权：Nt 这一层真 Windows 答 C0000061、不变（`/user_class_realtime`），它的 kernelbase 这时改要「高」、答成功
    /// （`/user_win32_realtime`：ok=1、读回来 80）；借来的 kernelbase 原样传下来、答什么就是什么，所以照后一样做
    pub fn set_class(&self, class: u8) -> Result<(), Status> {
        let look = Look::NEW.with_class(class)?;
        self.change(|state| (state.class, state.base) = (look.class, None));
        Ok(())
    }
    /// 直接设基本优先级（`/base_priority_*`、`/user_process_base_30`）
    pub fn set_base_priority(&self, value: i32) -> Result<(), Status> {
        match value {
            1..REAL_TIME => self.change(|state| state.base = Some(value)),
            REAL_TIME..=HIGHEST => return Err(Status::PRIVILEGE_NOT_HELD),
            _ => return Err(Status::INVALID_PARAMETER),
        }
        Ok(())
    }
    pub fn base_priority(&self) -> i32 {
        self.look().base.into()
    }
    pub fn affinity(&self, system: u64) -> u64 {
        self.look().affinity(system)
    }
    /// 进程的掩码只收有的处理器（`/affinity_zero`、`_beyond`、`_all_ones` 都答 C000000D）
    pub fn set_affinity(&self, mask: u64, system: u64) -> Result<(), Status> {
        if mask == 0 || mask & !system != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        self.change(|state| state.affinity = mask);
        Ok(())
    }
    pub fn set_no_boost(&self, off: bool) {
        self.change(|state| state.no_boost = off);
    }
    pub fn io(&self) -> u32 {
        self.state().io
    }
    pub fn set_io(&self, value: u32) -> Result<(), Status> {
        check_io(value)?;
        self.state().io = value;
        Ok(())
    }
    pub fn page(&self) -> u32 {
        self.state().page
    }
    pub fn set_page(&self, value: u32) -> Result<(), Status> {
        check_page(value)?;
        self.state().page = value;
        Ok(())
    }
    pub fn throttle(&self) -> [u32; 2] {
        self.state().throttle
    }
    pub fn set_throttle(&self, value: [u32; 3]) -> Result<(), Status> {
        check_throttle(value, PROCESS_THROTTLES)?;
        self.state().throttle = [value[1], value[2]];
        Ok(())
    }
    /// 闰秒（文档「PROCESS_LEAP_SECOND_INFO」）：只有第 0 位（`/leap_second_1`、`_2`）
    pub fn leap(&self) -> u32 {
        self.state().leap
    }
    pub fn set_leap(&self, value: u32) -> Result<(), Status> {
        if value > 1 {
            return Err(Status::INVALID_PARAMETER);
        }
        self.state().leap = value;
        Ok(())
    }
    /// 调试标志：只有第 0 位（`/debug_flags_1`、`_2`）
    pub fn debug_flags(&self) -> u32 {
        self.state().debug_flags
    }
    pub fn set_debug_flags(&self, value: u32) -> Result<(), Status> {
        if value > 1 {
            return Err(Status::INVALID_PARAMETER);
        }
        self.state().debug_flags = value;
        Ok(())
    }
    pub fn working_set(&self) -> (u64, u64) {
        self.state().working_set
    }
    /// 工作集的上下限（文档「SetProcessWorkingSetSize」，`/working_set*`）。两个都是 -1 是把工作集清掉，上下限不变；
    /// 有一个是 0 的答成功、不变；下限比上限大 C000004C；上限比现在的大，要「加大工作集」的特权（`may_raise`），没有 C0000061；
    /// 太小的抬到最少那么多，答 40000002
    pub fn set_working_set(&self, least: u64, most: u64, may_raise: bool) -> Status {
        if (least, most) == (u64::MAX, u64::MAX) || least == 0 || most == 0 {
            return Status::SUCCESS;
        }
        if least > most {
            return Status::BAD_WORKING_SET_LIMIT;
        }
        let mut state = self.state();
        if most > state.working_set.1 && !may_raise {
            return Status::PRIVILEGE_NOT_HELD;
        }
        state.working_set = (least.max(WORKING_SET_LEAST), most.max(WORKING_SET_LEAST));
        if least < WORKING_SET_LEAST || most < WORKING_SET_LEAST {
            Status::WORKING_SET_LIMIT_RANGE
        } else {
            Status::SUCCESS
        }
    }
    /// 第 `policy` 项减灾现在的样子（真 Windows 的 `info_mitigation`）：没有的 C00000BB
    pub fn mitigation(&self, policy: u32) -> Result<u32, Status> {
        let slot = mitigation_slot(policy)?;
        Ok(self.state().mitigation[slot].unwrap_or(mitigation_at_first(policy)))
    }
    /// 设一项减灾（文档「SetProcessMitigationPolicy」「PROCESS_MITIGATION_*_POLICY」），怎么答照 tools/nt-answers/firefox/mitig.c 的
    /// MG/bits*、MG/fresh*：设上的去不掉，只能往上加；不认识的位 C000000D，少了已经有的、不许再加的 C0000022
    pub fn set_mitigation(&self, policy: u32, flags: u32) -> Result<(), Status> {
        let slot = mitigation_slot(policy)?;
        let known = match policy {
            6 => 1,
            3 | 9 | 16 => 3,
            13 => 7,
            1 | 2 | 4 => 0xf,
            7 | 8 | 10 | 14 => 0x1f,
            15 => 0x3ff,
            // 查得到、设不了（MG/bits11、MG/bits12）
            _ => return Err(Status::NOT_SUPPORTED),
        };
        if flags & !known != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut state = self.state();
        let now = state.mitigation[slot].unwrap_or(mitigation_at_first(policy));
        let (lost, new) = (now & !flags, flags & !now);
        match policy {
            // 64 位随机（4）少给了不算去掉，也去不掉（MG/aslr_*）
            1 if lost & !4 == 0 => {}
            // 流程保护要编的时候就带着，开着跑的改不了（MG/fresh7_*）
            7 if flags & 0x18 != 0 => return Err(Status::NOT_SUPPORTED),
            7 => return Err(Status::ACCESS_DENIED),
            _ if lost != 0 => return Err(Status::ACCESS_DENIED),
            // 「不许生成代码」「不许开子进程」的例外（线程可以退出、别的进程可以放开；安全进程可以开）：要和它一起设，设上以后不能再加
            2 | 13 if new & 6 != 0 && flags & 1 == 0 => return Err(Status::INVALID_PARAMETER),
            2 if now & 1 != 0 && new & 6 != 0 => return Err(Status::ACCESS_DENIED),
            13 if now & 1 != 0 && new & 4 != 0 => return Err(Status::ACCESS_DENIED),
            // 只装微软签的、只装应用商店签的，两样只能要一样；后一样普通程序要不到（MG/fresh8_*）
            8 if flags & 3 == 3 => return Err(Status::INVALID_PARAMETER),
            8 if new & 2 != 0 => return Err(Status::ACCESS_DENIED),
            // 影子栈只有这两位能后来加（MG/bits15）
            15 if new & !0x60 != 0 => return Err(Status::ACCESS_DENIED),
            _ => {}
        }
        state.mitigation[slot] = Some(now | flags);
        Ok(())
    }
}

impl Default for ProcessTuning {
    fn default() -> Self {
        ProcessTuning::new()
    }
}

/// 没设过的减灾（真 Windows 的 `info_mitigation`）：地址随机是 5（文档「PROCESS_MITIGATION_ASLR_POLICY」：从下往上随机、64 位随机），
/// 用户影子栈是 0x100，别的 0
fn mitigation_at_first(policy: u32) -> u32 {
    match policy {
        1 => 5,
        15 => 0x100,
        _ => 0,
    }
}

fn mitigation_slot(policy: u32) -> Result<usize, Status> {
    match policy {
        0 | 5 => Err(Status::NOT_SUPPORTED),
        _ if (policy as usize) < MITIGATIONS => Ok(policy as usize),
        _ => Err(Status::NOT_SUPPORTED),
    }
}

/// 掩码里挑一个处理器给「现在在哪个处理器上」（文档「GetCurrentProcessorNumber」）：Mac 不能把线程钉在一个核上，
/// 正在的核不在掩码里时，从掩码里按正在的核挑一个——程序钉到第 n 个再问，要答 n（`NtGetCurrentProcessorNumber/follows_affinity`）
pub fn processor_within(actual: u32, mask: u64) -> u32 {
    if mask == 0 || (actual < 64 && mask >> actual & 1 != 0) {
        return actual;
    }
    let nth = actual % mask.count_ones();
    (0..64).filter(|bit| mask >> bit & 1 != 0).nth(nth as usize).unwrap_or(actual)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 别的进程看到的跟着每一次改变；交过去再读回来一样
    #[test]
    fn what_others_see_follows_every_change() {
        let process = ProcessTuning::new();
        assert_eq!(process.look(), Look::NEW);
        process.set_class(CLASS_BELOW_NORMAL).unwrap();
        process.set_affinity(2, 0xF).unwrap();
        process.set_no_boost(true);
        // 真 Windows（chromium/secname3.c 的 `runs_all`、`ended_all`）：第 18 类 0,5，第 0 类 mask=2 base=6，第 22 类 1
        let look = process.look();
        assert_eq!((look.foreground, look.class, look.base, look.no_boost), (false, 5, 6, true));
        assert_eq!((look.affinity(0xF), Look::NEW.affinity(0xF)), (2, 0xF));
        assert_eq!(Look::from_words(look.to_words()), look);
        process.set_base_priority(9).unwrap();
        assert_eq!((process.look().base, process.look().class), (9, 5));
        process.set_class(CLASS_REALTIME).unwrap();
        assert_eq!((process.look().base, process.look().class), (13, CLASS_HIGH), "直接设的没了");
        // 结束以后再设类别：`over_after_set` 读回来是新的 0,3，base=d
        let after = look.with_class(CLASS_HIGH).unwrap();
        assert_eq!((after.class, after.base, after.no_boost, after.affinity), (3, 13, true, 2));
        assert_eq!((look.with_class(CLASS_REALTIME), look.with_class(9)), (Ok(after), Err(Status::INVALID_PARAMETER)));
    }

    /// 真 Windows（chromium/secname3.c 的 `from_idle` 这几行）：IDLE、BELOW_NORMAL 跟下去，别的是普通；掩码跟，临时提升不跟
    #[test]
    fn a_child_starts_like_its_parent_only_when_the_parent_is_low() {
        for (parent, child, base) in [
            (CLASS_IDLE, CLASS_IDLE, 4),
            (CLASS_BELOW_NORMAL, CLASS_BELOW_NORMAL, 6),
            (CLASS_NORMAL, CLASS_NORMAL, 8),
            (CLASS_ABOVE_NORMAL, CLASS_NORMAL, 8),
            (CLASS_HIGH, CLASS_NORMAL, 8),
        ] {
            let process = ProcessTuning::new();
            process.set_class(parent).unwrap();
            process.set_affinity(1, 3).unwrap();
            process.set_no_boost(true);
            let started = ProcessTuning::new();
            started.start_as(process.look().for_child());
            let look = started.look();
            assert_eq!((look.class, look.base, look.affinity, look.no_boost), (child, base, 1, false), "{parent}");
        }
        assert_eq!(Look::NEW.for_child(), Look::NEW, "没设过掩码的，子进程也算没设过");
    }

    #[test]
    fn thread_priorities_follow_the_class_like_real_windows() {
        let process = ProcessTuning::new();
        let thread = Tuning::default();
        // /class_moves_threads：加减是 1
        thread.set_increment(1, false).unwrap();
        for (class, priority) in [(1, 5), (5, 7), (2, 9), (6, 11), (3, 14)] {
            process.set_class(class).unwrap();
            assert_eq!((thread.priority(&process), thread.increment()), (priority, 1), "{class}");
        }
        // /class_and_saturated
        for class in [1, 5, 2, 6, 3] {
            process.set_class(class).unwrap();
            thread.set_increment(16, false).unwrap();
            assert_eq!(thread.priority(&process), 15);
            thread.set_increment(-16, false).unwrap();
            assert_eq!(thread.priority(&process), 1);
        }
        for wrong in [3, -3, 14, -14, 17, 100] {
            assert_eq!(thread.set_increment(wrong, false), Err(Status::INVALID_PARAMETER));
        }
        assert_eq!(process.set_class(7), Err(Status::INVALID_PARAMETER));
        assert_eq!(process.look().class, 3);
    }

    /// tools/nt-answers/firefox/mitig.c 的 MG/bits*、MG/nt_*：每一项认哪几位、去掉和不认识的怎么答
    #[test]
    fn mitigations_only_grow_and_only_by_known_bits() {
        let denied = Err(Status::ACCESS_DENIED);
        let wrong = Err(Status::INVALID_PARAMETER);
        let none = Err(Status::NOT_SUPPORTED);
        let process = ProcessTuning::new();
        for (policy, had, can) in [
            (1, 5, 0xa),
            (2, 0, 9),
            (3, 0, 3),
            (4, 0, 0xf),
            (6, 0, 1),
            (8, 0, 0x1d),
            (9, 0, 3),
            (10, 0, 0x1f),
            (13, 0, 3),
            (14, 0, 0x1f),
            (15, 0x100, 0x60),
            (16, 0, 3),
        ] {
            assert_eq!(process.mitigation(policy), Ok(had), "{policy}");
            assert_eq!(process.set_mitigation(policy, had), Ok(()), "{policy}：不改");
            let mut now = had;
            for bit in (0..32).map(|b| 1u32 << b).filter(|bit| had & bit == 0) {
                let set = process.set_mitigation(policy, now | bit);
                assert_eq!(set.is_ok(), can & bit != 0, "{policy} 加 {bit:x}");
                now |= if set.is_ok() { bit } else { 0 };
                assert_eq!(process.mitigation(policy), Ok(now), "{policy} 加 {bit:x} 以后");
            }
            assert_eq!(now, had | can, "{policy}");
            assert_eq!(process.set_mitigation(policy, now | 0x8000_0000), wrong, "{policy}：不认识的位");
            assert_eq!(process.set_mitigation(policy, 0), denied, "{policy}：去掉");
            assert_eq!(process.mitigation(policy), Ok(now), "{policy}：去不掉");
        }
        // 程序是带着流程保护编的才有得设，我们答的是没有的样子：不改也拒绝
        assert_eq!((process.set_mitigation(7, 0), process.set_mitigation(7, 1)), (denied, denied));
        assert_eq!((process.set_mitigation(7, 0x8000_0000), process.mitigation(7)), (wrong, Ok(0)));
        // 查得到、设不了的
        for policy in [11, 12] {
            assert_eq!((process.mitigation(policy), process.set_mitigation(policy, 1)), (Ok(0), none), "{policy}");
        }
        for policy in [0, 5, 17, 99, u32::MAX] {
            assert_eq!((process.mitigation(policy), process.set_mitigation(policy, 1)), (none.map(|()| 0), none));
        }
        // 刚开的进程里头一回就设成这样（MG/fresh*）
        for (policy, flags, want) in [
            (1, 0, denied),
            (1, 1, Ok(())),
            (2, 2, wrong),
            (2, 3, Ok(())),
            (2, 4, wrong),
            (2, 0xf, Ok(())),
            (7, 8, none),
            (7, 0x10, none),
            (8, 2, denied),
            (8, 3, wrong),
            (8, 6, denied),
            (8, 0x12, denied),
            (13, 4, wrong),
            (13, 5, Ok(())),
            (15, 0, denied),
            (15, 1, denied),
            (15, 0x101, denied),
            (15, 0x120, Ok(())),
            // 认得、不许加的（MG/bits15 的 denied=29f），和不认得的分开
            (15, 0x300, denied),
            (15, 0x500, wrong),
        ] {
            assert_eq!(ProcessTuning::new().set_mitigation(policy, flags), want, "{policy} 设成 {flags:x}");
        }
        // 设上以后，例外不能再加（MG/bits2、MG/bits13）；64 位随机少给了也还在（MG/aslr_after）
        let process = ProcessTuning::new();
        process.set_mitigation(2, 1).unwrap();
        process.set_mitigation(13, 1).unwrap();
        process.set_mitigation(1, 1).unwrap();
        assert_eq!([(2, 3), (2, 5), (13, 5)].map(|(p, f)| process.set_mitigation(p, f)), [denied; 3]);
        assert_eq!((process.mitigation(1), process.set_mitigation(1, 4)), (Ok(5), denied));
    }

    #[test]
    fn an_absolute_priority_lasts_until_the_class_changes() {
        let process = ProcessTuning::new();
        let thread = Tuning::default();
        thread.set_absolute(11).unwrap();
        assert_eq!((thread.priority(&process), thread.increment()), (11, 0));
        process.set_class(CLASS_HIGH).unwrap();
        thread.class_changed();
        assert_eq!(thread.priority(&process), 13, "/class_after_absolute");
        assert_eq!(thread.set_absolute(0), Err(Status::INVALID_PARAMETER));
        assert_eq!(thread.set_absolute(15), Ok(()));
        assert_eq!(thread.set_absolute(16), Err(Status::PRIVILEGE_NOT_HELD));
        assert_eq!(thread.set_absolute(32), Err(Status::INVALID_PARAMETER));
    }

    #[test]
    fn background_mode_is_for_the_own_thread_and_restores() {
        let process = ProcessTuning::new();
        let thread = Tuning::default();
        assert_eq!(thread.set_increment(BACKGROUND_BEGIN, false), Err(Status::INVALID_PARAMETER));
        assert_eq!(thread.set_increment(BACKGROUND_END, true), Err(NOT_BACKGROUND));
        thread.set_increment(BACKGROUND_BEGIN, true).unwrap();
        assert_eq!((thread.increment(), thread.io(&process), thread.page(&process)), (-4, 0, 1));
        assert_eq!(thread.set_increment(BACKGROUND_BEGIN, true), Err(ALREADY_BACKGROUND));
        thread.set_increment(1, true).unwrap();
        assert_eq!(
            (thread.increment(), thread.io(&process), thread.page(&process)),
            (1, 0, 1),
            "/background_and_above"
        );
        thread.set_increment(BACKGROUND_END, true).unwrap();
        assert_eq!((thread.increment(), thread.io(&process), thread.page(&process)), (0, 2, 5));
    }

    #[test]
    fn affinity_masks_are_checked_like_real_windows() {
        let (system, process) = (0xf, ProcessTuning::new());
        let thread = Tuning::default();
        assert_eq!(thread.set_affinity(0, system, system), Err(Status::INVALID_PARAMETER));
        assert_eq!(thread.set_affinity(1 << 63, system, system), Err(Status::INVALID_PARAMETER));
        thread.set_affinity(1 << 63 | 3, system, system).unwrap();
        assert_eq!(thread.affinity(system), 3);
        thread.set_affinity(u64::MAX, system, system).unwrap();
        assert_eq!(thread.affinity(system), 0xf);
        assert_eq!(process.set_affinity(u64::MAX, system), Err(Status::INVALID_PARAMETER));
        assert_eq!(process.set_affinity(0, system), Err(Status::INVALID_PARAMETER));
        process.set_affinity(1, system).unwrap();
        thread.follow_process();
        assert_eq!(thread.affinity(process.affinity(system)), 1);
        assert_eq!(thread.set_affinity(3, process.affinity(system), system), Err(Status::INVALID_PARAMETER));
        assert_eq!(thread.set_affinity(2, process.affinity(system), system), Err(Status::INVALID_PARAMETER));
    }

    #[test]
    fn the_reported_processor_stays_within_the_mask() {
        assert_eq!(processor_within(3, 0b1010), 3);
        assert_eq!(processor_within(2, 0b1010), 1);
        assert_eq!(processor_within(5, 0b1010), 3);
        assert_eq!(processor_within(7, 0b10), 1);
        assert_eq!(processor_within(7, 0), 7);
    }

    #[test]
    fn hints_and_limits_take_only_what_windows_takes() {
        assert_eq!([0, 1, 2, 3, 4].map(|v| check_io(v).is_ok()), [true, true, true, false, false]);
        assert_eq!(check_io(3), Err(Status::PRIVILEGE_NOT_HELD));
        assert_eq!([0, 1, 5, 6].map(|v| check_page(v).is_ok()), [false, true, true, false]);
        assert_eq!(check_throttle([1, 1, 1], 1), Ok(()));
        assert_eq!(check_throttle([1, 0, 1], 1), Err(Status::INVALID_PARAMETER));
        assert_eq!(check_throttle([2, 1, 0], 1), Err(Status::INVALID_PARAMETER));
        assert_eq!(check_throttle([1, 2, 0], 1), Err(Status::INVALID_PARAMETER));
        let process = ProcessTuning::new();
        for (least, most, want) in [
            (0x20_0000, 0x10_0000, Status::BAD_WORKING_SET_LIMIT),
            (u64::MAX, 0x100_0000, Status::BAD_WORKING_SET_LIMIT),
            (0x10_0000, 0x100_0000, Status::PRIVILEGE_NOT_HELD),
            (u64::MAX, u64::MAX, Status::SUCCESS),
            (0, 0, Status::SUCCESS),
            (0, 0x100_0000, Status::SUCCESS),
        ] {
            assert_eq!(process.set_working_set(least, most, false), want, "{least:x} {most:x}");
            assert_eq!(process.working_set(), (0x3_2000, 0x15_9000));
        }
        assert_eq!(process.set_working_set(0x10_0000, 0x100_0000, true), Status::SUCCESS);
        assert_eq!(process.working_set(), (0x10_0000, 0x100_0000));
        assert_eq!(process.set_working_set(0x1000, 0x2000, false), Status::WORKING_SET_LIMIT_RANGE);
        assert_eq!(process.working_set(), (0x1_4000, 0x1_4000));
        process.set_class(CLASS_REALTIME).unwrap();
        assert_eq!(process.look().class, CLASS_HIGH, "没有特权的只到「高」");
    }
}
