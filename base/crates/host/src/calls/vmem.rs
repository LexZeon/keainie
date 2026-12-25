// SPDX-License-Identifier: LGPL-2.1-or-later
//! 内存这一边后来补的调用：预取（文档「PrefetchVirtualMemory」）、锁页（「VirtualLock」）、写监视（「GetWriteWatch」）、
//! 查内存的另几类（「GetMappedFileName」「QueryWorkingSet」「QueryWorkingSetEx」「QueryVirtualMemoryInformation」）。
//! 规矩在 [`base_nt::space`]。Nt 函数没有公开文档，参数次序参照 Wine 的 include/winternl.h（只取接口）；
//! 怎么答照真 Windows（tools/nt-answers/q_vmx.h，64 位），题目名写在旁边。带参数表的申请、映射在 `memory_ex.rs`。

use super::*;
use base_nt::space::Origin;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 6 个参数：进程、问什么、几段、各段（地址、多大，各 8 字节）、要怎样放在哪、多大。
    /// 第 0 类是预取（文档「PrefetchVirtualMemory」）：叫 Mac 先读进来，不等；没提交的、空着的不管（`/prefetch_reserved`、`_low`）
    pub(super) fn set_memory_information(&self, a: &Arguments) -> Status {
        const PREFETCH: u32 = 0;
        const PAGE_PRIORITY: u32 = 1;
        let set = || {
            let class = a.get(1) as u32;
            match class {
                PREFETCH | PAGE_PRIORITY => {}
                // 后面还有几类（执行时跳到哪些地方算数、页改没改过这些），没有公开文档
                2..=15 => return Err(Status::NOT_IMPLEMENTED),
                _ => return Err(Status::INVALID_PARAMETER_2),
            }
            process::check_is_this(&self.handles, a.handle(0), PROCESS_VM_OPERATION)?;
            let (count, entries, info) = (a.get(2), a.get(3), a.get(4));
            if count == 0 {
                return Err(Status::INVALID_PARAMETER_3);
            }
            if info == 0 {
                return Err(Status::INVALID_PARAMETER_5);
            }
            if a.get(5) & 0xffff_ffff != 4 {
                return Err(Status::INVALID_PARAMETER_6);
            }
            let mut number = [0; 4];
            if !self.memory.read(info, &mut number) {
                return Err(Status::ACCESS_VIOLATION);
            }
            // 优先级 1 到 5（文档「MEMORY_PRIORITY_INFORMATION」），Mac 没有对应的，记不记都一样（`/page_priority_9`）
            if class == PAGE_PRIORITY && !(1..=5).contains(&u32::from_le_bytes(number)) {
                return Err(Status::INVALID_PARAMETER_5);
            }
            let mut ranges = Vec::new();
            for i in 0..count {
                let mut entry = [0; 16];
                let at = i.checked_mul(16).and_then(|i| entries.checked_add(i));
                if entries == 0 || !at.is_some_and(|at| self.memory.read(at, &mut entry)) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                let [at, size] = [0, 8].map(|i| u64::from_le_bytes(entry[i..i + 8].try_into().unwrap()));
                let end = at.checked_add(size).filter(|_| size != 0).ok_or(Status::INVALID_PARAMETER_4)?;
                ranges.push(at & !(PAGE - 1)..end);
            }
            if class == PREFETCH {
                for (run, _, _) in ranges.into_iter().flat_map(|range| self.space.committed_runs(range)) {
                    // 安全：只是叫系统先读进来，不改内容；地址不对也只是答错
                    unsafe { libc::madvise(run.start as *mut _, (run.end - run.start) as usize, libc::MADV_WILLNEED) };
                }
            }
            Ok(())
        };
        set().err().unwrap_or(Status::SUCCESS)
    }

    /// 锁页、解锁的 4 个参数：进程、地址放在哪、大小放在哪、锁在哪（1 是进程的工作集，2 是物理内存、要特权）。
    /// 照文档「VirtualLock」叫 Mac 真的别换出去（`mlock`），叫不成也算锁了：程序只看答案
    pub(super) fn lock_memory(&self, a: &Arguments) -> Status {
        let mut again = false;
        let lock = |base, size| {
            check_lock_kind(a.get(3) as u32)?;
            let (range, some_already) = self.space.lock_pages(base, size)?;
            // 安全：刚看过这几页提交着；锁不改内容
            unsafe { libc::mlock(range.start as *const _, (range.end - range.start) as usize) };
            again = some_already;
            Ok(range)
        };
        match self.change_memory(a, 1, 2, lock) {
            Err(status) => status,
            Ok(()) if again => Status::WAS_LOCKED,
            Ok(()) => Status::SUCCESS,
        }
    }

    pub(super) fn unlock_memory(&self, a: &Arguments) -> Status {
        let unlock = |base, size| {
            check_lock_kind(a.get(3) as u32)?;
            let range = self.space.unlock_pages(base, size)?;
            // 安全：同上
            unsafe { libc::munlock(range.start as *const _, (range.end - range.start) as usize) };
            Ok(range)
        };
        self.change_memory(a, 1, 2, unlock).err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「GetWriteWatch」：进程、标志（1 是给出去的重新开始看）、从哪起、多大、放地址的地方、放得下几个（写回给了几个）、
    /// 一页多大放在哪
    pub(super) fn get_write_watch(&self, a: &Arguments) -> Status {
        let get = || {
            let (flags, base, size) = (a.get(1) as u32, a.get(2), a.get(3));
            let (list, count_at, granularity_at) = (a.get(4), a.get(5), a.get(6));
            if flags > 1 {
                return Err(Status::INVALID_PARAMETER_2);
            }
            if size == 0 {
                return Err(Status::INVALID_PARAMETER_4);
            }
            if !self.memory.can_write(count_at, 8) || !self.memory.can_write(granularity_at, 4) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let room = self.memory.read_i64(count_at).ok_or(Status::ACCESS_VIOLATION)? as u64;
            if room == 0 {
                return Err(Status::INVALID_PARAMETER_5);
            }
            // 用得着的地方：最多一页一个
            let most = room.min(size / PAGE + 2);
            if !self.memory.can_write(list, 8 * most as usize) {
                return Err(Status::ACCESS_VIOLATION);
            }
            process::check_is_this(&self.handles, a.handle(0), PROCESS_VM_OPERATION)?;
            let pages = self.space.written_pages(base, size, most as usize, flags == 1)?;
            let bytes: Vec<u8> = pages.iter().flat_map(|page| page.to_le_bytes()).collect();
            let wrote = (bytes.is_empty() || self.memory.write(list, &bytes))
                && self.memory.write(count_at, &(pages.len() as u64).to_le_bytes())
                && self.memory.write(granularity_at, &(PAGE as u32).to_le_bytes());
            if wrote {
                Ok(())
            } else {
                Err(Status::ACCESS_VIOLATION)
            }
        };
        get().err().unwrap_or(Status::SUCCESS)
    }

    /// 文档「ResetWriteWatch」：进程、从哪起、多大
    pub(super) fn reset_write_watch(&self, a: &Arguments) -> Status {
        let reset = || {
            process::check_is_this(&self.handles, a.handle(0), PROCESS_VM_OPERATION)?;
            if a.get(2) == 0 {
                return Err(Status::INVALID_PARAMETER_3);
            }
            self.space.reset_written(a.get(1), a.get(2))
        };
        reset().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtQueryVirtualMemory` 除了第 0 类的几类：进程、地址、问什么、放在哪、多大、写了多少放在哪（8 字节，可以没有）
    /// 不许并进问第 0 类的那条路：并进去它就跟着这里的改动忽快忽慢（只改了第 6 类的一行，慢了 12 纳秒）
    #[inline(never)]
    pub(super) fn query_memory_more(&self, a: &Arguments) -> Status {
        const WORKING_SET_LIST: u32 = 1;
        const MAPPED_FILE_NAME: u32 = 2;
        const REGION: u32 = 3;
        const WORKING_SET_EX: u32 = 4;
        const IMAGE: u32 = 6;
        let query = || {
            let (at, buffer, length) = (a.get(1), a.get(3), a.get(4));
            let check = || {
                let access = PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;
                process::check_is_this(&self.handles, a.handle(0), access)
            };
            match a.get(2) as u32 {
                WORKING_SET_LIST => {
                    check()?;
                    self.working_set(buffer, length, a.get(5))
                }
                MAPPED_FILE_NAME => {
                    check()?;
                    self.mapped_file_name(at, buffer, length, a.get(5))
                }
                // 整块：开头、申请时的保护、种类（和 MEM_PRIVATE、MEM_MAPPED、MEM_IMAGE 一样的位）、多大，再是提交了多少、
                // 分区、节点；给多少写多少，最少 0x18（`/region_*`）
                REGION => {
                    if length < 0x18 {
                        return Err(Status::INFO_LENGTH_MISMATCH);
                    }
                    check()?;
                    let whole = self.space.whole(at)?;
                    let words = [
                        whole.base,
                        u64::from(whole.protect) | u64::from(whole.kind as u32) << 32,
                        whole.size,
                        whole.committed,
                        0,
                        0,
                    ];
                    let bytes: Vec<u8> = words.iter().flat_map(|v| v.to_le_bytes()).collect();
                    let size = (length as usize & !7).min(bytes.len());
                    self.give_memory(buffer, &bytes[..size], a.get(5))
                }
                WORKING_SET_EX => {
                    check()?;
                    self.working_set_ex(buffer, length, a.get(5))
                }
                // 映像：开头、多大、标志；不是映像的全是 0、照样成功（`/image_private`、`/image_view`），空着的是没有这个地址
                // （tools/nt-answers/limit.c 的 `*_top_*`）。
                // 标志里是签名的等级，底座不验签名，写 0（没验过）
                IMAGE => {
                    if length < 0x18 {
                        return Err(Status::INFO_LENGTH_MISMATCH);
                    }
                    check()?;
                    let image = Some(self.space.whole(at)?).filter(|whole| whole.kind == space::Kind::Image);
                    let words = image.map_or([0; 3], |whole| [whole.base, whole.size, 0]);
                    let bytes: Vec<u8> = words.iter().flat_map(|v| v.to_le_bytes()).collect();
                    self.give_memory(buffer, &bytes, a.get(5))
                }
                _ => Err(Status::NOT_IMPLEMENTED),
            }
        };
        query().err().unwrap_or(Status::SUCCESS)
    }

    fn give_memory(&self, buffer: u64, bytes: &[u8], returned_at: u64) -> Result<(), Status> {
        let returned = returned_at == 0 || self.memory.write(returned_at, &(bytes.len() as u64).to_le_bytes());
        if returned && self.memory.write(buffer, bytes) {
            Ok(())
        } else {
            Err(Status::ACCESS_VIOLATION)
        }
    }

    /// 视图从哪个文件来的（文档「GetMappedFileName」，设备路径）：UNICODE_STRING 后面跟着字、以 0 结尾。连 UNICODE_STRING 都放不下
    /// C0000004，字放不下 80000005，都写要多大（`/mapped_name_tiny`、`_short`）；没有文件的共享内存 C0000098（`_pagefile`）
    fn mapped_file_name(&self, at: u64, buffer: u64, length: u64, returned_at: u64) -> Result<(), Status> {
        const HEAD: usize = 16;
        let path = match self.space.origin_at(at)? {
            Origin::PageFile => return Err(Status::FILE_INVALID),
            Origin::File(path) => path.and_then(|path| self.drives.windows_path(&path)).ok_or(Status::FILE_INVALID)?,
        };
        let text = super::tuning::device_path(&path.encode_utf16().collect::<Vec<u16>>());
        let bytes = text.len() * 2;
        let need = HEAD + bytes + 2;
        if returned_at != 0 && !self.memory.write(returned_at, &(need as u64).to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if length < HEAD as u64 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        if length < need as u64 {
            return Err(Status::BUFFER_OVERFLOW);
        }
        let mut out = Vec::with_capacity(need);
        out.extend_from_slice(&(bytes as u16).to_le_bytes());
        out.extend_from_slice(&((bytes + 2) as u16).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(buffer + HEAD as u64).to_le_bytes());
        out.extend(text.iter().chain(&[0]).flat_map(|unit| unit.to_le_bytes()));
        if self.memory.write(buffer, &out) {
            Ok(())
        } else {
            Err(Status::ACCESS_VIOLATION)
        }
    }

    /// 在内存里的页（文档「QueryWorkingSet」「PSAPI_WORKING_SET_INFORMATION」）：先是几页，再一页 8 个字节。
    /// 放不下 C0000004，几页照样写、实际多大不写（`/working_set_8`、`_16`）
    fn working_set(&self, buffer: u64, length: u64, returned_at: u64) -> Result<(), Status> {
        let mut entries = Vec::new();
        for (run, protect, shared) in self.space.committed_runs(0..space::HIGHEST) {
            // 第 0 到 4 位是哪种保护、5 到 7 位几个进程共用、第 8 位能不能共用、第 12 位起是页号
            let kind = working_set_protect(protect) | u64::from(shared) << 5 | u64::from(shared) << 8;
            entries.extend(resident(&run).map(|page| page | kind));
        }
        if !self.memory.write(buffer, &(entries.len() as u64).to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let need = 8 + 8 * entries.len() as u64;
        if length < need {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let bytes: Vec<u8> = entries.iter().flat_map(|v| v.to_le_bytes()).collect();
        let returned = returned_at == 0 || self.memory.write(returned_at, &need.to_le_bytes());
        if returned && self.memory.write(buffer + 8, &bytes) {
            Ok(())
        } else {
            Err(Status::ACCESS_VIOLATION)
        }
    }

    /// 问几个地址在不在内存里（文档「QueryWorkingSetEx」「PSAPI_WORKING_SET_EX_BLOCK」），一个 16 字节：地址、答案（第 0 位在不在、
    /// 1 到 3 位几个进程共用、4 到 14 位保护、第 15 位能不能共用）。最后不满一个的不管（`/working_set_ex_18`）
    fn working_set_ex(&self, buffer: u64, length: u64, returned_at: u64) -> Result<(), Status> {
        const ONE: u64 = 16;
        if length < ONE {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        for i in 0..length / ONE {
            let at = buffer + i * ONE;
            let asked = self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)? as u64;
            let page = asked & !(PAGE - 1);
            let run = page.checked_add(PAGE).and_then(|end| self.space.committed_runs(page..end).pop());
            let found = run.filter(|(run, _, _)| resident(run).next().is_some());
            let answer = found.map_or(0, |(_, protect, shared)| {
                1 | u64::from(shared) << 1 | u64::from(protect & 0x7ff) << 4 | u64::from(shared) << 15
            });
            if !self.memory.write(at + 8, &answer.to_le_bytes()) {
                return Err(Status::ACCESS_VIOLATION);
            }
        }
        if returned_at != 0 && !self.memory.write(returned_at, &length.to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(())
    }
}

/// 1 是锁在工作集里；2 是锁在物理内存里，要 SeLockMemoryPrivilege；别的 C000000D（`NtLockVirtualMemory/kind_0`、`_4`）
fn check_lock_kind(kind: u32) -> Result<(), Status> {
    match kind {
        1 => Ok(()),
        2 | 3 => Err(Status::PRIVILEGE_NOT_HELD),
        _ => Err(Status::INVALID_PARAMETER),
    }
}

/// 文档「PSAPI_WORKING_SET_BLOCK」的保护怎么写：1 只读、2 执行、3 执行和读、4 读写、5 写时复制、6 执行读写、7 执行写时复制，加 8 不缓存、加 16 保护页
fn working_set_protect(protect: u32) -> u64 {
    let kind = match protect & 0xff {
        space::PAGE_READONLY => 1,
        space::PAGE_EXECUTE => 2,
        space::PAGE_EXECUTE_READ => 3,
        space::PAGE_READWRITE => 4,
        space::PAGE_WRITECOPY => 5,
        space::PAGE_EXECUTE_READWRITE => 6,
        space::PAGE_EXECUTE_WRITECOPY => 7,
        _ => 0,
    };
    let more = if protect & space::PAGE_NOCACHE != 0 { 8 } else { 0 };
    kind | more | if protect & space::PAGE_GUARD != 0 { 16 } else { 0 }
}

/// `run` 里哪几页在内存里（man mincore）。从没碰过的不在
fn resident(run: &Range<u64>) -> impl Iterator<Item = u64> {
    let start = run.start;
    // 安全：只问配置，不碰内存
    let mac = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(PAGE as libc::c_long) as u64;
    let first = start & !(mac - 1);
    let size = (run.end - first) as usize;
    let mut states = vec![0u8; size.div_ceil(mac as usize)];
    // 安全：给的地方够一个 Mac 页一个字节；地址不对也只是答错，那时全当不在
    let ok = unsafe { libc::mincore(first as *const _, size, states.as_mut_ptr().cast()) } == 0;
    (start..run.end)
        .step_by(PAGE as usize)
        .filter(move |page| ok && states[((page - first) / mac) as usize] & libc::MINCORE_INCORE as u8 != 0)
}
