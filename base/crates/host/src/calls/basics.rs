// SPDX-License-Identifier: LGPL-2.1-or-later
//! 小的一批：写进程的内存、清指令缓存、让出处理器、脉冲事件、查事件、比两个句柄、打开线程、发不重复的号。
//! 答什么照真 Windows 的答案（tools/nt-answers/q_calls.h，64 位）；接口参照的文档写在各个函数上，
//! Nt 函数没有公开文档的，参数次序参照 Wine 的 include/winternl.h。

use super::*;
use base_nt::handles::{CURRENT_PROCESS, CURRENT_THREAD};
use base_nt::thread::Thread;

/// `whom_to_open` 读出来的：给没给名字、句柄的属性、CLIENT_ID 里的进程号和线程号
type ToOpen = (bool, HandleFlags, Option<(u64, u64)>);

/// 文档「Process Security and Access Rights」
const PROCESS_VM_WRITE: u32 = 0x20;
/// 文档「Synchronization Object Security and Access Rights」：EVENT_QUERY_STATE（winnt.h 里是 1）
const EVENT_QUERY_STATE: u32 = 1;
/// 两个句柄指着的不是同一个东西（文档「NTSTATUS Values」，CompareObjectHandles 答 FALSE）
const STATUS_NOT_SAME_OBJECT: Status = Status(0xC000_01AC);

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 文档「WriteProcessMemory」：进程、写到哪、从哪拿、多少、写了多少放在哪（可以不要）。真 Windows：
    /// 超出程序能用的地址 C0000005、写了多少也不写（`kernel`）；写 0 个成功，句柄都不看（`zero_bad_handle`）；
    /// 从哪拿的有一点读不了，一个也不写（`half_source`）；写到哪的碰到第一页不能写的就停，前面的算数（`partial` 写了 0x100）；
    /// 不能写的都答 8000000D（只读、只执行、不许碰、没提交），保护页照样去掉保护（`guard`）。
    /// 别的进程的也一样，几页一块地搬（[`Self::copy_between`]，tools/nt-answers/firefox/xpart.c）
    pub(super) fn write_virtual_memory(&self, a: &Arguments) -> Status {
        let (to, from, size, done_at) = (a.get(1), a.get(2), a.get(3), a.get(4));
        let inside = |at: u64| at.checked_add(size).is_some_and(|end| end <= base_nt::space::HIGHEST + 1);
        if size != 0 && !(inside(to) && inside(from)) {
            return Status::ACCESS_VIOLATION;
        }
        // 写了多少没地方放：什么都不做（`done_unwritable` 没看写没写）
        if done_at != 0 && !self.memory.can_write(done_at, 8) {
            return Status::ACCESS_VIOLATION;
        }
        let mut done = 0;
        let mut write = || {
            if size == 0 {
                return Ok(());
            }
            let into = process::which(&self.handles, a.handle(0), PROCESS_VM_WRITE)?;
            let result;
            (done, result) = self.copy_between((None, from), (into.as_deref(), to), size);
            result
        };
        let status = write().err().unwrap_or(Status::SUCCESS);
        if done_at != 0 {
            self.memory.write(done_at, &done.to_le_bytes());
        }
        status
    }

    /// 文档「FlushInstructionCache」：进程、从哪（空的是全部）、多少。x86 的处理器自己看得见改过的指令（Intel 手册卷 3
    /// 「Self-Modifying Code」），真 Windows 的 x64 上什么都不查就答成功，句柄不对也是（`bad_handle`、`no_write_access`）。
    /// Rosetta 也守 x86 的这条规矩，只有从另一份映射里改的它看不见（`twenty/alias.c`，[`base_nt::space::Space::code_changed`]）
    pub(super) fn flush_instruction_cache(&self, a: &Arguments) -> Status {
        let (at, size) = (a.get(1), a.get(2));
        self.space.code_changed(at, size);
        Status::SUCCESS
    }

    /// 文档「FlushProcessWriteBuffers」：让每个处理器上写了还没让别人看见的都让别人看见（[`crate::barrier`]）。没有参数、不答什么
    pub(super) fn flush_process_write_buffers(&self, _: &Arguments) -> Status {
        if !crate::barrier::everywhere() {
            self.not_done("NtFlushProcessWriteBuffers", 0, Some("别的线程那一半：列不出这个进程的线程"));
        }
        Status::SUCCESS
    }

    /// 文档「SwitchToThread」：让别的线程先跑；没有别的要跑时答 [`Status::NO_YIELD_PERFORMED`]。Mac 不说让没让成，照让成了答
    pub(super) fn yield_execution(&self, _: &Arguments) -> Status {
        std::thread::yield_now();
        Status::SUCCESS
    }

    /// 文档「GetCurrentProcessorNumber」：这条线程这时在第几个处理器上；程序设过掩码的，总在掩码里
    pub(super) fn current_processor_number(&self, _: &Arguments) -> Status {
        Status(super::tuning::within_affinity(current_processor(), self.machine.affinity()))
    }

    /// 文档「PulseEvent」：事件、放原来触发了没有的地方（LONG，可以是空的）。放行谁见 [`base_nt::pulse`]
    pub(super) fn pulse_event(&self, a: &Arguments) -> Status {
        if let Ok(event) = wait::event_to_set(&self.handles, a.handle(0)) {
            if event.is_shared() {
                self.not_done("NtPulseEvent", 0, Some("放行别的进程里等着的线程"));
            }
        }
        self.change_event(a, wait::pulse_event)
    }

    /// 查事件（没有公开文档，参数参照 Wine 的 winternl.h）：事件、查什么（只有 0）、放在哪、多大、实际多大放在哪（可以不要）。
    /// 答两个 LONG：类型（0 手动重置、1 自动重置，文档「EVENT_TYPE」）、触发了没有。先看查什么、多大、对没对齐，再看句柄
    /// （`bad_handle_short`、`misaligned`）；要 EVENT_QUERY_STATE（`no_query_access`）
    pub(super) fn query_event(&self, a: &Arguments) -> Status {
        let query = || {
            if a.get(1) as u32 != 0 {
                return Err(Status::INVALID_INFO_CLASS);
            }
            if a.get(3) & 0xffff_ffff != 8 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            if !a.get(2).is_multiple_of(4) {
                return Err(Status::DATATYPE_MISALIGNMENT);
            }
            let handle = a.handle(0);
            if matches!(handle, CURRENT_PROCESS | CURRENT_THREAD) {
                return Err(Status::OBJECT_TYPE_MISMATCH);
            }
            let event = match self.handles.get(handle)? {
                Opened { object: Object::Event(_), access } if access & EVENT_QUERY_STATE == 0 => {
                    return Err(Status::ACCESS_DENIED)
                }
                Opened { object: Object::Event(event), .. } => event,
                _ => return Err(Status::OBJECT_TYPE_MISMATCH),
            };
            let fields = vec![(0, u64::from(event.auto_reset()), 4), (4, u64::from(event.is_set()), 4)];
            let answer = info::Answer { size: 8, fields, need_when_wrong: false };
            self.give(a.get(2), 8, a.get(4), &answer)
        };
        query().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「CompareObjectHandles」：两个句柄指着的是不是同一个东西
    pub(super) fn compare_objects(&self, a: &Arguments) -> Status {
        let object = |handle: Handle| -> Result<Object<H>, Status> {
            match handle {
                CURRENT_PROCESS => {
                    let this = <H::Process as process::Process>::this().ok_or(Status::NOT_IMPLEMENTED)?;
                    Ok(Object::Process(Arc::new(this)))
                }
                CURRENT_THREAD => Ok(Object::Thread(Thread::current().ok_or(Status::NOT_IMPLEMENTED)?)),
                handle => Ok(self.handles.get(handle)?.object),
            }
        };
        let compare = || {
            let (first, second) = (object(a.handle(0))?, object(a.handle(1))?);
            if first.same(&second) {
                Ok(())
            } else {
                Err(STATUS_NOT_SAME_OBJECT)
            }
        };
        compare().err().unwrap_or(Status::SUCCESS)
    }

    /// 「NtOpenProcess」「NtOpenThread」后两个参数，OBJECT_ATTRIBUTES 和 CLIENT_ID：给没给名字、句柄的属性、开谁。
    /// 名字的指针在 0x10、属性在 0x18；不给不行（attrs.c 的 `*_none`），头一格写的多长不看（`*_short`、`*_zero`）
    pub(super) fn whom_to_open(&self, a: &Arguments) -> Result<ToOpen, Status> {
        let mut given = [0; 0x1c];
        if a.get(2) == 0 || !self.memory.read(a.get(2), &mut given) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let named = given[0x10..0x18] != [0; 8];
        let attributes = u32::from_le_bytes([given[0x18], given[0x19], given[0x1a], given[0x1b]]);
        let client = match a.get(3) {
            0 => None,
            at => {
                let process = self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)?;
                let thread = self.memory.read_i64(at + 8).ok_or(Status::ACCESS_VIOLATION)?;
                Some((process as u64, thread as u64))
            }
        };
        Ok((named, HandleFlags::from_attributes(attributes), client))
    }

    /// 文档「OpenThread」；4 个参数和「NtOpenProcess」一样：放句柄的地方、要的权限、OBJECT_ATTRIBUTES、CLIENT_ID
    /// （规矩在 [`base_nt::thread::open_target`]）。别的进程的也打得开（chromium/xthread.c 的 `open_*`）
    pub(super) fn open_thread(&self, a: &Arguments) -> Status {
        let open = || {
            let (named, flags, client) = self.whom_to_open(a)?;
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let thread = match (base_nt::thread::open_target(client, named, process::this_id()), client) {
                (Err(Status::INVALID_CID), Some(client)) => self.thread_elsewhere(client).ok_or(Status::INVALID_CID)?,
                (found, _) => found?,
            };
            let access = base_nt::thread::open_access(a.get(1) as u32)?;
            let handle = self.handles.insert_with(Object::Thread(thread), access, flags, None);
            self.memory.write(a.get(0), &(handle as u64).to_le_bytes());
            Ok(())
        };
        open().err().unwrap_or(Status::SUCCESS)
    }

    /// 别的进程的线程：线程号低两位不看，进程号是 0 不看。先看这边拿着的；号是哪个进程领的记在共用的表里，只问那一个，
    /// 没发过的、这个进程自己的（没了才走到这里）马上答没有。共用的表打不开的才照进程单子一个个看
    pub(super) fn thread_elsewhere(&self, (process, id): (u64, u64)) -> Option<Arc<base_nt::thread::Thread>> {
        let id = id & !3;
        if id == 0 {
            return None;
        }
        let right = |owner: u32| process == 0 || process == u64::from(owner);
        if id == u64::from(crate::progman::THREAD) {
            return right(crate::progman::process()).then(crate::peer::threads::progman).flatten();
        }
        if let Some(thread) = crate::peer::threads::held(id) {
            return right(thread.process()).then_some(thread);
        }
        let elsewhere = self.elsewhere.get()?;
        let owner = match crate::shared::shared() {
            Some(shared) => {
                let mac = shared.thread_taker(id).filter(|&mac| mac != std::process::id())?;
                Some(process::id_from_mac(mac)).filter(|&owner| right(owner))?
            }
            None => elsewhere.everyone().iter().find(|one| right(one.id) && one.threads.iter().any(|t| t.id == id))?.id,
        };
        crate::peer::threads::open(owner, id)
    }

    /// 文档「AllocateLocallyUniqueId」：放 LUID（8 个字节）的地方。这次开机以来不重，系统定好的那几个（到 0x3e7）以外
    pub(super) fn allocate_luid(&self, a: &Arguments) -> Status {
        if self.memory.write(a.get(0), &base_nt::uuids::next_luid(now()).to_le_bytes()) {
            Status::SUCCESS
        } else {
            Status::ACCESS_VIOLATION
        }
    }

    /// 按时间排的 UUID 的原料（文档「UuidCreateSequential」；没有公开文档，4 个参数参照 Wine 的 winternl.h）：
    /// 时间、这一段能用几个、时钟序列、种子（6 个字节的节点号）。规矩在 [`base_nt::uuids`]
    pub(super) fn allocate_uuids(&self, a: &Arguments) -> Status {
        let uuids = base_nt::uuids::take(now(), random);
        let wrote = self.memory.write(a.get(0), &uuids.time.to_le_bytes())
            && self.memory.write(a.get(1), &uuids.range.to_le_bytes())
            && self.memory.write(a.get(2), &uuids.sequence.to_le_bytes())
            && self.memory.write(a.get(3), &uuids.node);
        if wrote {
            Status::SUCCESS
        } else {
            Status::ACCESS_VIOLATION
        }
    }
}

/// 这条 Mac 线程这时在第几个处理器上（`man pthread_cpu_number_np`，macOS 11 起）；问不到是 0
pub(super) fn current_processor() -> u32 {
    extern "C" {
        fn pthread_cpu_number_np(number: *mut usize) -> std::ffi::c_int;
    }
    let mut number = 0usize;
    // 安全：只写我们给的这一个数
    match unsafe { pthread_cpu_number_np(&mut number) } {
        0 => number as u32,
        _ => 0,
    }
}
