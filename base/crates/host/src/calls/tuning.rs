// SPDX-License-Identifier: LGPL-2.1-or-later
//! 设、查进程和线程怎么跑（优先级、处理器、临时提升、读写和内存的优先级、省电），查系统的几类（各处理器的时间、有哪些处理器、
//! 能跑哪几种处理器的程序）。规矩在 [`base_nt::tuning`]，答什么照真 Windows（tools/nt-answers/q_infoset.h、q_infoset2.h，64 位）。
//! 类的编号没有公开文档的，参照 Wine 的 include/winternl.h（只取接口）。

use super::*;
use crate::times;
use base_nt::handles::CURRENT_THREAD;
use base_nt::thread::{Thread, THREAD_QUERY_INFORMATION, THREAD_QUERY_LIMITED_INFORMATION};
use base_nt::topology;
use base_nt::tuning::{self, PROCESS};
use std::sync::atomic::AtomicU32;

/// 文档「Thread Security and Access Rights」「Process Security and Access Rights」
const THREAD_SET_INFORMATION: u32 = 0x20;
const THREAD_SET_LIMITED_INFORMATION: u32 = 0x400;
const PROCESS_SET_INFORMATION: u32 = 0x200;
const PROCESS_SET_LIMITED_INFORMATION: u32 = 0x2000;
const PROCESS_SET_QUOTA: u32 = 0x100;
/// 有哪些句柄（编号参照 Wine 的 include/winternl.h 的 ProcessHandleTable，只取接口）
const HANDLE_TABLE: u32 = 58;

/// 问句柄数时见过的最多一次（第 20 类的后一半）
static MOST_HANDLES: AtomicU32 = AtomicU32::new(0);

/// tools/nt-answers/classes.c 的 CL/system_* 和 nolen.c 的 NL/system_*：有些类在看缓冲区前就拒绝。
/// 第二项是要写回的长度。和「写 0」不同，None 表示不动原值。不要把真机当时的进程、模块、句柄总数当成常量。
fn system_error(class: u32, length: u32) -> (Status, Option<u32>) {
    use Status as S;
    match class {
        20 | 26 | 27 | 30 | 32 | 34 | 38..=41 | 46..=49 | 52 | 54 => (S::INVALID_INFO_CLASS, None),
        67 | 68 | 71 | 74 | 75 | 78 | 82 | 84 | 85 | 89 | 93 | 94 => (S::INVALID_INFO_CLASS, None),
        97 | 104 | 107 | 110 | 111 | 121 | 125 | 127 | 129..=132 => (S::INVALID_INFO_CLASS, None),
        142 | 146 | 152 | 155 | 161 | 168 | 170 | 176 | 177 | 180 => (S::INVALID_INFO_CLASS, None),
        187 | 191 | 203..=205 | 210..=212 | 217..=220 | 222..=226 => (S::INVALID_INFO_CLASS, None),
        231 | 233 | 238..=240 | 242 | 245 | 246 | 248 | 249 | 255 => (S::INVALID_INFO_CLASS, None),
        0x200.. => (S::INVALID_INFO_CLASS, None),
        // CL/system_79、183、186、188、194、208、228、229 和 NL/system_*：
        // 同样是长度不合，有的保留，有的清零，有的写给的长度。
        79 | 194 | 208 => (S::INFO_LENGTH_MISMATCH, Some(0)),
        183 | 188 => (S::INFO_LENGTH_MISMATCH, None),
        186 if length == 0 => (Status(0x8043_0006), None),
        186 => (S::INFO_LENGTH_MISMATCH, Some(0)),
        228 | 229 => (S::INFO_LENGTH_MISMATCH, Some(length)),
        106 => (S::INVALID_INFO_CLASS, Some(0)),
        13..=15 | 19 => (S::NOT_IMPLEMENTED, Some(0)),
        6 | 95 | 198 => (S::NOT_SUPPORTED, None),
        69 | 232 | 236 | 237 => (S::NOT_SUPPORTED, Some(0)),
        56 | 162 | 167 | 209 | 235 => (S::ACCESS_DENIED, Some(0)),
        173 => (S::ACCESS_DENIED, None),
        72 | 160 | 175 | 178 | 181 | 230 => (S::INVALID_PARAMETER, None),
        185 => (S::INVALID_PARAMETER, Some(0)),
        91 | 159 => (S::INVALID_PARAMETER_2, Some(0)),
        133 | 214 => (S::PRIVILEGE_NOT_HELD, None),
        215 | 247 => (S::PRIVILEGE_NOT_HELD, Some(0)),
        113 => (Status(0xc000_01a9), Some(0)),
        143 | 171 => (Status(0x8043_0006), Some(0)),
        179 => (Status(0xc0eb_0006), Some(0)),
        // 长度不合时返回结构大小。长度合适也还不知道内容的照旧报没做。
        7 | 184 if length != 24 => (S::INFO_LENGTH_MISMATCH, Some(24)),
        24 if length != 20 => (S::INFO_LENGTH_MISMATCH, Some(20)),
        50 | 87 | 103 | 122 if length != 8 => (S::INFO_LENGTH_MISMATCH, Some(8)),
        70 | 207 | 221 if length != 4 => (S::INFO_LENGTH_MISMATCH, Some(4)),
        92 if length != 40 => (S::INFO_LENGTH_MISMATCH, Some(40)),
        117 if length != 0x448 => (S::INFO_LENGTH_MISMATCH, Some(0x448)),
        123 | 126 | 134 | 164 | 216 if length != 32 => (S::INFO_LENGTH_MISMATCH, Some(32)),
        136 | 137 if length != 48 => (S::INFO_LENGTH_MISMATCH, Some(48)),
        141 if length != 0x120 => (S::INFO_LENGTH_MISMATCH, Some(0x120)),
        147 | 202 | 227 if length != 1 => (S::INFO_LENGTH_MISMATCH, Some(1)),
        156 if length != 128 => (S::INFO_LENGTH_MISMATCH, Some(128)),
        165 if length != 16 => (S::INFO_LENGTH_MISMATCH, Some(16)),
        182 if length != 56 => (S::INFO_LENGTH_MISMATCH, Some(56)),
        17 if length < 64 => (S::INFO_LENGTH_MISMATCH, Some(64)),
        17 => (S::UNSUCCESSFUL, Some(0)),
        124 if length < 12 => (S::INFO_LENGTH_MISMATCH, Some(12)),
        124 => (S::NOT_SUPPORTED, Some(12)),
        _ => (S::NOT_IMPLEMENTED, None),
    }
}

/// 设线程的一类收几个字节；没有这一类（真 Windows 答 C0000003 的）是 `Err(INVALID_INFO_CLASS)`
fn set_thread_length(class: u32) -> Result<u64, Status> {
    Ok(match class {
        2 | 3 | 13 | 14 | 18 | 22 | 24 | 33 => 4,
        4 => 8,
        // CL/set_thread_*：这些类在看长度以前就拒绝。
        9 | 19 | 34 | 42 | 44 | 47 => return Err(Status::INVALID_PARAMETER),
        36 | 48 => return Err(Status::NOT_SUPPORTED),
        50 => return Err(Status::ACCESS_DENIED),
        7 => 1,
        25 | 43 | 53 => 4,
        32 | 57 => 24,
        39 => 8,
        56 => 16,
        17 => 0,
        30 => 16,
        49 => 12,
        // 查得了、设不了的，和根本没有的（`/class_8`、`/class_16`、`/class_35`、`/times`、`/basic`、`/unknown_60`）
        0 | 1 | 6 | 8 | 11 | 12 | 16 | 20 | 21 | 23 | 26..=29 | 31 => return Err(Status::INVALID_INFO_CLASS),
        35 | 37 | 40 => return Err(Status::INVALID_INFO_CLASS),
        41 | 45 | 51 | 52 | 54 | 55 | 58.. => return Err(Status::INVALID_INFO_CLASS),
        _ => return Err(Status::NOT_IMPLEMENTED),
    })
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 从 `at` 读 `length` 个字节，拼成几个 8 字节的数
    pub(super) fn words<const N: usize>(&self, at: u64, length: u64) -> Result<[u64; N], Status> {
        let mut bytes = vec![0u8; N * 8];
        let input = bytes.get_mut(..length as usize).ok_or(Status::INFO_LENGTH_MISMATCH)?;
        if !input.is_empty() && !self.memory.read(at, input) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let mut words = [0; N];
        for (out, &word) in words.iter_mut().zip(bytes.as_chunks::<8>().0) {
            *out = u64::from_le_bytes(word);
        }
        Ok(words)
    }

    /// 线程的优先级变了：叫 Mac 照着排（[`times::set_importance`]）。还没开始跑的，开始时自己再设
    fn follow_priority(thread: &Thread) {
        if thread.exit_code().is_none() {
            times::set_importance(thread.host(), thread.tuning().priority(&PROCESS));
        }
    }

    /// 文档「NtSetInformationThread」的 4 个参数。次序照真 Windows：先看有没有这一类（句柄不对也先答 C0000003，`/bad_handle_bad_class`），
    /// 再看多大（`/base_priority_bad_handle_short`），再看句柄。不归这里的答 None
    pub(super) fn tune_thread(&self, a: &Arguments) -> Option<Status> {
        let class = a.get(1) as u32;
        // 冒充、清 TLS 槽、名字另有地方做
        if matches!(class, 5 | 10 | 38) {
            return None;
        }
        let set = || -> Result<(), Status> {
            let length = a.get(3) & 0xffff_ffff;
            // CL/set_thread_22：IO 优先级还收 8 字节的全零输入。
            // CL/set_thread_39：底座只有一组。清空指定集合可以不给数据，也可以给一个空掩码。
            if class == 39 && length > 8 && length.is_multiple_of(8) {
                return Err(Status(0xc000_01af));
            }
            if length != set_thread_length(class)? && !matches!((class, length), (22, 8) | (39, 0)) {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let [value, second, third] = self.words::<3>(a.get(2), length)?;
            let number = value as u32;
            // 只有优先级、掩码、临时提升有限的权限也行（`/with_limited`）
            let needs = match class {
                2 | 3 | 4 | 14 => THREAD_SET_INFORMATION | THREAD_SET_LIMITED_INFORMATION,
                _ => THREAD_SET_INFORMATION,
            };
            let thread = base_nt::thread::target(&self.handles, a.handle(0), needs)?;
            let tuning = thread.tuning();
            let own = Thread::current().is_some_and(|me| me.id() == thread.id());
            let system = self.machine.affinity();
            let process = PROCESS.affinity(system);
            match class {
                2 => {
                    tuning.set_absolute(number as i32)?;
                    Self::follow_priority(&thread);
                }
                3 => {
                    tuning.set_increment(number as i32, own)?;
                    Self::follow_priority(&thread);
                }
                4 => tuning.set_affinity(value, process, system)?,
                14 => tuning.set_no_boost(number != 0),
                17 => tuning.hide(),
                // CL/set_thread_18、39：清除标志。底座没有关键线程，也没绑定处理器集合。
                18 | 39 if value == 0 => {}
                39 | 7 => return Err(Status::NOT_IMPLEMENTED),
                // CL/set_thread_25、32、57 只问了全零结构，其他输入等真机再量。
                25 if number == 0 => return Err(Status::INVALID_PARAMETER),
                32 if (value | second | third) == 0 => return Err(Status::ACCESS_VIOLATION),
                57 if (value | second | third) == 0 => return Err(Status::INVALID_HANDLE),
                25 | 32 | 57 => return Err(Status::NOT_IMPLEMENTED),
                // 「结束它系统就停」要特权（`/user_break_on_termination`）
                18 => return Err(Status::PRIVILEGE_NOT_HELD),
                22 if length == 8 && value != 0 => return Err(Status::NOT_IMPLEMENTED),
                22 => tuning.set_io(number)?,
                43 | 53 => return Err(Status::ACCESS_DENIED),
                56 => return Err(Status::NOT_SUPPORTED),
                24 => tuning.set_page(number)?,
                // GROUP_AFFINITY：掩码、组号、保留的 3 个 WORD，只有第 0 组；空的掩码是跟着进程（`/group_affinity_*`）
                30 => match (value, second) {
                    (_, 1..) => return Err(Status::INVALID_PARAMETER),
                    (0, _) => tuning.follow_process(),
                    (mask, _) => tuning.set_affinity(mask, process, system)?,
                },
                // PROCESSOR_NUMBER：组、第几个、保留。以前的写回给的地方（`/ideal_ex_1` 的 in_after）
                33 => {
                    let processor = number >> 16;
                    if number & 0xff00_ffff != 0 || processor >= self.machine.processors {
                        return Err(Status::INVALID_PARAMETER);
                    }
                    let before = tuning.ideal(self.given_processor(&thread)) << 16;
                    tuning.set_ideal(processor);
                    self.memory.write(a.get(2), &before.to_le_bytes());
                }
                49 => tuning.set_throttle([value as u32, (value >> 32) as u32, second as u32])?,
                // 起始地址只能在它跑起来以前设、动态代码没开减灾时不能设：真 Windows 对在跑的线程都是 C000000D
                // （`/start_address`、`/dynamic_code_*`）
                _ => return Err(Status::INVALID_PARAMETER),
            }
            Ok(())
        };
        if class == 13 {
            return Some(self.set_ideal(a).unwrap_or_else(|status| status));
        }
        Some(set().err().unwrap_or(Status::SUCCESS))
    }

    /// 没设过理想处理器的线程算哪个：照线程号轮着派
    fn given_processor(&self, thread: &Thread) -> u32 {
        (thread.id() / 4 % u64::from(self.machine.processors.max(1))) as u32
    }

    /// 理想处理器（文档「SetThreadIdealProcessor」）：答的状态就是以前那个（`/ideal_0_twice`）；64（MAXIMUM_PROCESSORS）只问不改
    /// （`/ideal_64_asks`）；这台没有的、不到 64 的也只答以前的、不改（`/ideal_63`、`/ideal_after_63`）；再大 C000000D
    fn set_ideal(&self, a: &Arguments) -> Result<Status, Status> {
        const MAXIMUM_PROCESSORS: u32 = 64;
        if a.get(3) & 0xffff_ffff != 4 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let [value] = self.words::<1>(a.get(2), 4)?;
        let thread = base_nt::thread::target(&self.handles, a.handle(0), THREAD_SET_INFORMATION)?;
        let processor = value as u32;
        if processor > MAXIMUM_PROCESSORS {
            return Err(Status::INVALID_PARAMETER);
        }
        let before = thread.tuning().ideal(self.given_processor(&thread));
        if processor < self.machine.processors {
            thread.tuning().set_ideal(processor);
        }
        Ok(Status(before))
    }

    /// 查线程的这些类。长度要正好（第 39 类是 8 的倍数、0 也行），不对答 C0000004、不写实际多大
    pub(super) fn query_thread_tuning(&self, a: &Arguments) -> Option<Status> {
        let class = a.get(1) as u32;
        let size = match class {
            14 | 18 | 20 | 22 | 24 | 25 | 33 | 35 | 36 | 42 | 43 | 45 => 4,
            17 | 32 | 34 => 1,
            11 | 39 => 8,
            23 | 26 | 30 => 16,
            49 => 12,
            // CL/thread_* 和 NL/thread_*：结构大小有依据，内容尚不明的仍报没做。
            // CL/thread_6：32 位那边的选择子没找到时，WOW64 把 INVALID_INFO_CLASS 换成 UNSUCCESSFUL。
            6 if !base_nt::wow::is_on() => return Some(Status::NOT_IMPLEMENTED),
            21 if a.get(3) as u32 == 24 => 24,
            21 | 37 | 41 | 44 | 58 => 16,
            54 | 55 => 4,
            57 | 59 => 8,
            40 => return Some(Status::INFO_LENGTH_MISMATCH),
            _ => return None,
        };
        let query = || {
            let (buffer, length, need_at) = (a.get(2), a.get(3) & 0xffff_ffff, a.get(4));
            // CL/thread_49、NL/thread_49、q_infoset.h 的 throttle：首个 DWORD 是调用者填的版本。
            if class == 49 {
                if length < 4 {
                    return self.give(buffer, length, need_at, &info::Answer::bytes(&[0; 12]));
                }
                if self.words::<1>(buffer, 4)?[0] != 1 {
                    return Err(Status::INVALID_PARAMETER);
                }
            }
            let fits = match class {
                39 => length.is_multiple_of(8),
                34 => length != 0,
                _ => length == size,
            };
            if !fits {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            // 藏没藏、是不是关键线程、收不收 TEB 要完整的查询权限（`/with_limited`）
            let needs = match class {
                17 | 18 | 26 => THREAD_QUERY_INFORMATION,
                _ => THREAD_QUERY_INFORMATION | THREAD_QUERY_LIMITED_INFORMATION,
            };
            let thread = base_nt::thread::target(&self.handles, a.handle(0), needs)?;
            let tuning = thread.tuning();
            if class == 26 {
                return self.read_teb(&thread, buffer, need_at);
            }
            let bytes = match class {
                21 | 41 | 54 | 55 | 58 => return Err(Status::NOT_IMPLEMENTED),
                37 | 44 => return Err(Status::INVALID_PARAMETER),
                57 => return Err(Status::NOT_SUPPORTED),
                59 => return Err(Status::ACCESS_DENIED),
                14 => u32::from(tuning.no_boost()).to_le_bytes().to_vec(),
                17 => vec![tuning.hidden().into()],
                20 => u32::from(thread.exit_code().is_some()).to_le_bytes().to_vec(),
                22 => tuning.io(&PROCESS).to_le_bytes().to_vec(),
                23 => {
                    let spent = times::cycles(times::thread_nanoseconds(match a.handle(0) {
                        CURRENT_THREAD => times::this_mac_thread(),
                        _ => thread.host(),
                    }));
                    [spent.to_le_bytes(), spent.to_le_bytes()].concat()
                }
                24 => tuning.page(&PROCESS).to_le_bytes().to_vec(),
                25 => tuning.priority(&PROCESS).to_le_bytes().to_vec(),
                30 => {
                    let mask = tuning.affinity(PROCESS.affinity(self.machine.affinity()));
                    [mask.to_le_bytes(), [0; 8]].concat()
                }
                33 => (tuning.ideal(self.given_processor(&thread)) << 16).to_le_bytes().to_vec(),
                35 => thread.suspend_count().to_le_bytes().to_vec(),
                // 混合架构上怎么排：没设过的真 Windows 答 5（`/heterogeneous`）
                36 => 5u32.to_le_bytes().to_vec(),
                49 => {
                    let [control, state] = tuning.throttle();
                    [1u32, control, state].iter().flat_map(|v| v.to_le_bytes()).collect()
                }
                // 第 11 类：程序没开硬件计数是 0；18 不是关键线程；32、34 没在数；39 没指定处理器组合；
                // 42 没有禁动态代码的减灾；43 没有另设大小写；45 是普通的 Win32
                _ => vec![0; size as usize],
            };
            let answer = info::Answer::bytes(&bytes);
            // 第 39 类给多了只写 8 个，给 0 个只写要多大
            if class == 39 && length == 0 {
                return if need_at == 0 || self.memory.write(need_at, &8u32.to_le_bytes()) {
                    Ok(())
                } else {
                    Err(Status::ACCESS_VIOLATION)
                };
            }
            self.give(buffer, bytes.len() as u64, need_at, &answer)
        };
        Some(query().err().unwrap_or(Status::SUCCESS))
    }

    /// 第 26 类：给的是「放在哪、从 TEB 的第几个字节起、几个字节」，把那条线程的 TEB 抄出来（`/teb_part`）
    fn read_teb(&self, thread: &Thread, request: u64, need_at: u64) -> Result<(), Status> {
        /// 文档「TEB structure」里的一整块，64 位连后面的不到两页
        const TEB: u64 = 0x2000;
        let [to, range] = self.words::<2>(request, 16)?;
        let (from, count) = (range & 0xffff_ffff, range >> 32);
        // CL/thread_26：目的地址和范围都不对，先报地址错误。不按来历不明的长度分配内存。
        if count != 0 && !self.memory.can_write(to, 1) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if thread.teb() == 0 || from + count > TEB {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut bytes = vec![0; count as usize];
        if !self.memory.read(thread.teb() + from, &mut bytes)
            || !self.memory.write(to, &bytes)
            || (need_at != 0 && !self.memory.write(need_at, &(count as u32).to_le_bytes()))
        {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(())
    }

    /// 换了进程的类别、基本优先级：每条线程跟着变（`/class_moves_threads`）
    fn follow_process_priority() {
        for thread in Thread::all() {
            thread.tuning().class_changed();
            Self::follow_priority(&thread);
        }
    }

    /// 文档「ZwSetInformationProcess」的 4 个参数，次序同 [`Self::tune_thread`]。不归这里的答 None
    pub(super) fn tune_process(&self, a: &Arguments) -> Option<Status> {
        let class = a.get(1) as u32;
        let length = a.get(3) & 0xffff_ffff;
        let size = match class {
            5 | 22 | 24 | 29 | 31 | 33 | 34 | 39 => 4,
            18 => 2,
            21 | 52 | 97 => 8,
            77 => 12,
            // QUOTA_LIMITS、QUOTA_LIMITS_EX（`/quota_lengths`）
            1 if length == 0x58 => 0x58,
            1 => 0x30,
            // 掩码跟不跟着组走、内存怎么分：只有 0（不改）的（`/affinity_mode_0`、`/allocation_mode_0`）
            45 | 46 => 4,
            // 查得了、设不了的，和没有的（`/class_0`、`/class_4`、`/luid_maps_1`、`/class_118`）
            0 | 2..=4 | 7 | 14 | 20 | 26..=28 | 30 | 36..=38 | 43 | 118 => return Some(Status::INVALID_INFO_CLASS),
            // CL/set_process_*：只读类和不能设置的类，先于句柄、长度判断。
            44 | 47 | 50 | 51 | 55 | 58 | 60 | 61 | 64 | 69 | 73 | 75 => return Some(Status::INVALID_INFO_CLASS),
            76 | 78 | 79 => return Some(Status::INVALID_INFO_CLASS),
            81 | 84 | 86 | 88 | 89 | 92..=94 | 103 | 104 | 109..=111 => return Some(Status::INVALID_INFO_CLASS),
            114..=117 => return Some(Status::INVALID_INFO_CLASS),
            // CL/set_process_*：这些类只需检查类别和长度，不去改目标进程。
            16 | 68 => return Some(Status::PRIVILEGE_NOT_HELD),
            35 | 56 | 98 | 99 | 106 => return Some(Status::INVALID_PARAMETER),
            72 => return Some(Status::OBJECT_TYPE_MISMATCH),
            80 => return Some(Status::ACCESS_DENIED),
            83 => return Some(Status::NOT_SUPPORTED),
            90 => return Some(Status(0xc043_0005)),
            19 | 91 if length == 4 => return Some(Status::PRIVILEGE_NOT_HELD),
            74 if length == 1 => return Some(Status::PRIVILEGE_NOT_HELD),
            67 if length.is_multiple_of(8) => return Some(Status::ACCESS_DENIED),
            87 if length >= 1 => return Some(Status::ACCESS_DENIED),
            96 if length >= 4 => return Some(Status::ACCESS_DENIED),
            82 if length >= 8 => return Some(Status::NOT_SUPPORTED),
            112 if length == 8 => return Some(Status::NOT_SUPPORTED),
            113 if length == 0 => return Some(Status::NOT_SUPPORTED),
            19 | 67 | 74 | 82 | 87 | 91 | 96 | 112 | 113 => return Some(Status::INFO_LENGTH_MISMATCH),
            _ => return None,
        };
        let set = || {
            if length != size {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let value = self.words::<11>(a.get(2), length)?;
            let number = value[0] as u32;
            let needs = match class {
                1 => PROCESS_SET_QUOTA,
                18 | 21 | 22 | 33 | 39 | 77 => PROCESS_SET_INFORMATION | PROCESS_SET_LIMITED_INFORMATION,
                _ => PROCESS_SET_INFORMATION,
            };
            // 结束了的进程还换得了类别、读回来是新的；别的答 C000010A（chromium/secname3.c 的 `over_set`）
            if class == 18 {
                use process::Process as _;
                if let Some(ended) =
                    process::which(&self.handles, a.handle(0), needs)?.filter(|p| p.exit_code().is_some())
                {
                    ended.keep_look(ended.look().with_class((number >> 8) as u8)?);
                    return Ok(());
                }
            }
            process::check_is_this(&self.handles, a.handle(0), needs)?;
            let system = self.machine.affinity();
            match class {
                1 => return Err(self.set_quota(&value, length == 0x58)),
                5 => {
                    PROCESS.set_base_priority(number as i32)?;
                    Self::follow_process_priority();
                }
                18 => {
                    PROCESS.set_class((number >> 8) as u8)?;
                    Self::follow_process_priority();
                }
                // 线程的掩码都换成进程的（`/affinity_one` 的 thread_follows）
                21 => {
                    PROCESS.set_affinity(value[0], system)?;
                    Thread::all().iter().for_each(|thread| thread.tuning().follow_process());
                }
                22 => {
                    PROCESS.set_no_boost(number != 0);
                    Thread::all().iter().for_each(|thread| thread.tuning().set_no_boost(number != 0));
                }
                // 换会话、「结束它系统就停」都要特权（`/session_id`、`/user_process_break`）
                24 | 29 => return Err(Status::PRIVILEGE_NOT_HELD),
                31 => PROCESS.set_debug_flags(number)?,
                33 => PROCESS.set_io(number)?,
                39 => PROCESS.set_page(number)?,
                52 => return self.set_mitigation(number, (value[0] >> 32) as u32),
                77 => PROCESS.set_throttle([number, (value[0] >> 32) as u32, value[1] as u32])?,
                97 => PROCESS.set_leap(number)?,
                45 | 46 if number == 0 => {}
                45 | 46 => return Err(Status::NOT_IMPLEMENTED),
                // 第 34 类（数据能不能执行）：64 位程序总是开着、改不了，给什么都是 C000000D（`/execute_flags_*`）
                _ => return Err(Status::INVALID_PARAMETER),
            }
            Ok(())
        };
        Some(set().err().unwrap_or(Status::SUCCESS))
    }

    /// 工作集的上下限（文档「SetProcessWorkingSetSizeEx」「QUOTA_LIMITS_EX」：第三、四格是下限、上限，长的第 0x50 字节是标志），
    /// 规矩在 [`tuning::ProcessTuning::set_working_set`]。Mac 不按程序说的留内存，只记着给它读回来
    fn set_quota(&self, value: &[u64; 11], long: bool) -> Status {
        /// 文档「Privilege Constants」的 SeIncreaseWorkingSetPrivilege
        const INCREASE_WORKING_SET: u64 = 33;
        // QUOTA_LIMITS_HARDWS_MIN_ENABLE、_MIN_DISABLE、_MAX_ENABLE、_MAX_DISABLE、USE_DEFAULT_LIMITS；
        // 同一头不能又开又关（文档同上，`/working_set_both`、`_flag_10`、`_flag_20`）
        let flags = value[10] as u32;
        if long && (flags & !0x1f != 0 || flags & 3 == 3 || flags & 0xc == 0xc) {
            return Status::INVALID_PARAMETER;
        }
        PROCESS.set_working_set(value[2], value[3], self.token.enabled(INCREASE_WORKING_SET))
    }

    /// 减灾（文档「SetProcessMitigationPolicy」）：记下、读得回来。同一进程只提醒一次没有实际拦截
    fn set_mitigation(&self, policy: u32, flags: u32) -> Result<(), Status> {
        // 别的进程的改不了（MG/nt_other_set）
        if super::abroad::is_for_another() {
            return Err(Status::INVALID_PARAMETER);
        }
        PROCESS.set_mitigation(policy, flags)?;
        // 文档「PROCESS_MITIGATION_IMAGE_LOAD_POLICY」还包括 PreferSystem32Images 等。没有逐项执行，不能省略提醒。
        if flags != 0 {
            self.not_done("NtSetInformationProcess", 52, Some("减灾（第 52 类）：记下了，没有真拦"));
        }
        Ok(())
    }

    /// 查进程的这些类。长度不对答 C0000004、不写实际多大
    pub(super) fn query_process_tuning(&self, a: &Arguments) -> Option<Status> {
        let class = a.get(1) as u32;
        let (buffer, length, need_at) = (a.get(2), a.get(3) & 0xffff_ffff, a.get(4));
        // CL/process_*：有些类只量过长度、没量过返回内容。长度对了仍报没做。
        let unchecked =
            |size| Some(if length == size { Status::NOT_IMPLEMENTED } else { Status::INFO_LENGTH_MISMATCH });
        let size = match class {
            22 | 24 | 28 | 29 | 31 | 33 | 34 | 36 | 39 | 45 | 46 | 75 => 4,
            1 if length == 0x58 => 0x58,
            1 | 2 => 0x30,
            20 if length == 8 => 8,
            20 => 4,
            30 | 52 | 66 | 67 | 97 => 8,
            38 => 16,
            47 => 2,
            61 => 1,
            // CL/process_*、NL/process_*：不存在的类与长度不对的类分开。成功时的内容还没量的，长度对了继续报没做。
            5 | 6 | 8 | 9 | 11 | 13 | 16 | 17 | 25 | 35 | 40 | 41 | 48 => return Some(Status::INVALID_INFO_CLASS),
            53 | 56 | 57 => return Some(Status::INVALID_INFO_CLASS),
            62 | 63 | 68 | 78 | 80 | 83 | 86 | 90 | 91 | 93 | 95 => return Some(Status::INVALID_INFO_CLASS),
            98..=105 | 107 | 108 => return Some(Status::INVALID_INFO_CLASS),
            112 | 113 | 116 => return Some(Status::INVALID_INFO_CLASS),
            15 => return Some(Status::UNSUCCESSFUL),
            32 if length >= 16 => return Some(Status::INVALID_PARAMETER),
            32 => return Some(Status::INFO_LENGTH_MISMATCH),
            42 if length.is_multiple_of(32) => return Some(Status::UNSUCCESSFUL),
            42 => return Some(Status::INFO_LENGTH_MISMATCH),
            72 => return Some(Status::OBJECT_TYPE_MISMATCH),
            81 => return Some(Status::ACCESS_DENIED),
            14 => return unchecked(72),
            19 | 54 | 59 | 71 | 106 | 109..=111 => return unchecked(4),
            84 => 4,
            // 盘符表：48 的后面多一格标志（只有 1、2 两位），别的位不认（twenty/drives.c 的 map）
            23 => return Some(self.query_drive_map(a).err().unwrap_or(Status::SUCCESS)),
            44 | 49 | 55 | 79 | 89 | 94 => return unchecked(8),
            65 | 117 => return unchecked(32),
            69 => return unchecked(40),
            70 | 74 => return unchecked(1),
            114 | 115 => return unchecked(16),
            73 => 3,
            77 => 12,
            // chromium/htable.c：第 51 类只要求完整查询权，不要复制权。只查本进程。
            51 => {
                if let Err(status) =
                    process::check_is_this(&self.handles, a.handle(0), process::PROCESS_QUERY_INFORMATION)
                {
                    return Some(status);
                }
                return Some(base_nt::object::snapshot(&self.handles, &self.memory, buffer, length as u32, need_at));
            }
            HANDLE_TABLE => return Some(self.query_handle_table(a).err().unwrap_or(Status::SUCCESS)),
            27 | 43 | 60 => return Some(self.query_process_text(a).err().unwrap_or(Status::SUCCESS)),
            identity::SEQUENCE | identity::IDENTITY => {
                return Some(self.query_process_identity(a).err().unwrap_or(Status::SUCCESS))
            }
            // 没有的（`/class_118_bad_handle`）；别的先由原来的几类看
            118 => return Some(Status::INVALID_INFO_CLASS),
            _ => return None,
        };
        let query = || {
            // 第几个处理器组：放得下 2 个字节就行，放不下说要多大（`/group_*`）
            if class == 47 {
                // CL/process_47、NL/process_47：长度必须是整组的 WORD 数，还必须有地方写实际长度。
                if !length.is_multiple_of(2) || need_at == 0 {
                    return Err(Status::INVALID_PARAMETER);
                }
                info::check_process(&self.handles, a.handle(0))?;
                return self.give_at_least(buffer, length, need_at, &info::Answer::bytes(&[0; 2]));
            }
            // CL/process_61、66、67、97：保护级只要放得下，处理器集合按 8 字节询长或给整组，闰秒即使长度错也写回大小。
            let sets = matches!(class, 66 | 67);
            if length != size && !(class == 61 && length > size || sets && length.is_multiple_of(8)) {
                if class == 97 && need_at != 0 && !self.memory.write(need_at, &8u32.to_le_bytes()) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            if class == 84 {
                return Err(Status::ACCESS_DENIED);
            }
            // 调试对象、调试标志、数据能不能执行、口令要完整的查询权限（`/with_limited`）
            let needs = match class {
                30 | 31 | 34 | 36 => base_nt::process::PROCESS_QUERY_INFORMATION,
                _ => base_nt::process::PROCESS_QUERY_INFORMATION | base_nt::process::PROCESS_QUERY_LIMITED_INFORMATION,
            };
            // 临时提升：别的进程的、结束了的都答得出（chromium/secname3.c 的 `runs_all`、`ended_all`）
            if class == 22 {
                let off = self.process_facts(a.handle(0))?.look.no_boost;
                return self.give(buffer, length, need_at, &info::Answer::bytes(&u32::from(off).to_le_bytes()));
            }
            if let Some(other) = process::which(&self.handles, a.handle(0), needs)? {
                use process::Process as _;
                // chromium/pgone.c：已结束的句柄数为零，保护级和子系统与运行时一致。
                // 底座没有受保护进程，子系统为 Win32。这些查询无须再叫已退出的进程执行。
                match class {
                    20 if length == 4 && other.exit_code().is_some() => {
                        return self.give(buffer, length, need_at, &info::Answer::bytes(&[0; 4]))
                    }
                    2 if other.exit_code().is_some() => {
                        let traffic = other.spent().unwrap_or_default().traffic;
                        let bytes = traffic.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
                        return self.give(buffer, length, need_at, &info::Answer::bytes(&bytes));
                    }
                    // PG/live_28、29、52、gone_28、29、52：盘符分会话、不是关键进程。
                    // 不支持的减灾策略可在本地拒绝。能查的仍要问目标进程，不用自己的值代答。
                    28 | 29 | 61 | 75 => (),
                    52 => {
                        let [policy] = self.words::<1>(buffer, 8)?;
                        PROCESS.mitigation(policy as u32)?;
                        return Err(Status::NOT_IMPLEMENTED);
                    }
                    _ => return Err(Status::NOT_IMPLEMENTED),
                }
            }
            if sets && length == 0 {
                return if need_at == 0 || self.memory.write(need_at, &8u32.to_le_bytes()) {
                    Ok(())
                } else {
                    Err(Status::ACCESS_VIOLATION)
                };
            }
            let long = |v: u32| v.to_le_bytes().to_vec();
            let words = |v: &[u64]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
            let bytes = match class {
                // QUOTA_LIMITS：两个内存池的上限、工作集的下限上限、页面文件和时间的上限（没有上限是全 1）；
                // 长的后面还有标志（文档「SetProcessWorkingSetSizeEx」：默认上下限都不硬管，2 加 8，`/working_set` 的 flags=a）
                1 => {
                    let (least, most) = PROCESS.working_set();
                    let mut all = words(&[u64::MAX, u64::MAX, least, most, u64::MAX, u64::MAX]);
                    if size == 0x58 {
                        all.extend(words(&[0, 0, 0, 0, 0xa]));
                    }
                    all
                }
                2 => words(&TRAFFIC.counters()),
                // 现在几个句柄；给 8 个字节的再写见过的最多几个，实际多大总说 4（`/handle_count_8`）
                20 => {
                    let now = self.handles.count(|_| true);
                    #[cfg(feature = "ui-audit")]
                    if crate::cocoa::headless() {
                        self.audit_ui(now);
                    }
                    let most = now.max(MOST_HANDLES.fetch_max(now, Ordering::Relaxed));
                    let both = [long(now), long(most)].concat();
                    let wrote = self.memory.write(buffer, &both[..size as usize])
                        && (need_at == 0 || self.memory.write(need_at, &4u32.to_le_bytes()));
                    return if wrote { Ok(()) } else { Err(Status::ACCESS_VIOLATION) };
                }
                24 => long(self.session()),
                // 盘符各会话分开、和别的进程一样没有调试器（`/luid_maps`、`/debug_flags`）
                28 => long(1),
                29 => long(0),
                // 没人调试它：答 C0000353，要多大照样写（`/debug_object`）。有人调试的，真 Windows 给那个调试对象的句柄
                // （twenty/dbg2.c 的 `look`）；它在调试器那边，这里给一个一样种类的
                30 => {
                    if need_at != 0 && !self.memory.write(need_at, &8u32.to_le_bytes()) {
                        return Err(Status::ACCESS_VIOLATION);
                    }
                    if !super::debug::is_debugged() {
                        return Err(Status::PORT_NOT_SET);
                    }
                    let same = Object::Debug(Arc::new(base_nt::debug::Debug::new(false)));
                    words(&[self.handles.insert(same, base_nt::debug::DEBUG_ALL_ACCESS) as u64])
                }
                31 => long(PROCESS.debug_flags()),
                33 => long(PROCESS.io()),
                // 64 位程序的数据执行保护：开着、改不了（`/execute_flags` 答 0d）
                34 => long(0xd),
                36 => long(process_cookie()),
                38 => {
                    let spent = times::cycles(times::process_nanoseconds());
                    words(&[spent, spent])
                }
                39 => long(PROCESS.page()),
                // 前 4 个字节是问哪一项，答在后 4 个
                52 => {
                    let [asked] = self.words::<1>(buffer, 8)?;
                    let policy = asked as u32;
                    let answer = [long(policy), long(PROCESS.mitigation(policy)?)].concat();
                    // 这一类不写实际多大（tools/nt-answers/firefox/mitig.c 的 MG/nt_see）
                    return self.give(buffer, length, 0, &info::Answer::bytes(&answer));
                }
                77 => {
                    let [control, state] = PROCESS.throttle();
                    [long(1), long(control), long(state)].concat()
                }
                97 => [long(PROCESS.leap()), long(0)].concat(),
                // 45、46 没设过；66、67 没指定处理器组合；61 不是受保护的进程；73 没有不许开子进程；75 是普通的 Win32
                _ => vec![0; size as usize],
            };
            self.give(buffer, size, need_at, &info::Answer::bytes(&bytes))
        };
        Some(query().err().unwrap_or(Status::SUCCESS))
    }

    /// 开着的句柄，一个 4 字节，从小到大（没有公开文档；HT/table_*，tools/nt-answers/chromium/htable.c）：放不下的不写、照样成功，
    /// 实际多大是写了多少；一个都放不下答 C0000004。要查询权限也要复制句柄的权限（HT/table_access_*）
    fn query_handle_table(&self, a: &Arguments) -> Result<(), Status> {
        let room = (a.get(3) & 0xffff_ffff) as usize / 4;
        if room == 0 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        if !a.get(2).is_multiple_of(4) {
            return Err(Status::DATATYPE_MISALIGNMENT);
        }
        process::which(&self.handles, a.handle(0), process::PROCESS_QUERY_INFORMATION)?;
        if let Some(other) = process::which(&self.handles, a.handle(0), process::PROCESS_DUP_HANDLE)? {
            use process::Process as _;
            // HT/dead_table：进程已经结束时回写 0，不再向它要句柄表。
            if other.exit_code().is_none() {
                return Err(Status::NOT_IMPLEMENTED);
            }
            if a.get(4) != 0 && !self.memory.write(a.get(4), &[0; 4]) {
                return Err(Status::ACCESS_VIOLATION);
            }
            return Err(Status::PROCESS_IS_TERMINATING);
        }
        let bytes: Vec<u8> = self.handles.open().iter().take(room).flat_map(|h| (*h as u32).to_le_bytes()).collect();
        let wrote = self.memory.write(a.get(2), &bytes)
            && (a.get(4) == 0 || self.memory.write(a.get(4), &(bytes.len() as u32).to_le_bytes()));
        wrote.then_some(()).ok_or(Status::ACCESS_VIOLATION)
    }

    /// 这个进程的会话号（启动时放在 PEB 里，文档「PEB structure」的 SessionId）
    fn session(&self) -> u32 {
        let mut session = [0; 4];
        self.memory.read(self.this_process().peb + 0x2c0, &mut session);
        u32::from_le_bytes(session)
    }

    /// 映像的名字（27 是设备路径，43 是 Win32 的路径，文档「QueryFullProcessImageName」「GetProcessImageFileName」）、命令行（60）：
    /// UNICODE_STRING 后面紧跟着字、以 0 结尾，最大长度比长度多 2；放不下答 C0000004、写要多大；先看句柄（`/image_name_bad_handle_short`）。
    ///
    /// 映像的名字是启动时的，命令行是现读那个进程的 PEB，所以在跑的别的进程的交到那边去答（[`crate::calls::remote`]）。
    /// 结束了的（chromium/secname3.c 的 `ended_all`、`killed_all`）：27 照样答得出，43 是 C0000001，60 是 C000010A
    fn query_process_text(&self, a: &Arguments) -> Result<(), Status> {
        use process::Process as _;
        const COMMAND_LINE: u64 = 0x70;
        let other = process::which(&self.handles, a.handle(0), info::QUERY_PROCESS)?;
        let image = || match &other {
            None => self.image_path(),
            Some(other) => other.image().map(|image| image.encode_utf16().collect()).ok_or(Status::UNSUCCESSFUL),
        };
        let text = match a.get(1) as u32 {
            27 => device_path(&image()?),
            43 if other.as_ref().is_some_and(|other| other.exit_code().is_some()) => return Err(Status::UNSUCCESSFUL),
            43 => image()?,
            _ if other.is_some() => return Err(Status::NOT_IMPLEMENTED),
            _ => {
                let parameters =
                    self.memory.read_i64(self.this_process().peb + 0x20).ok_or(Status::ACCESS_VIOLATION)? as u64;
                self.unicode_string(parameters + COMMAND_LINE)?
            }
        };
        self.give_text(a.get(2), a.get(3) & 0xffff_ffff, a.get(4), &text)
    }

    fn query_drive_map(&self, a: &Arguments) -> Result<(), Status> {
        const FLAGS: u64 = 40;
        let (buffer, length) = (a.get(2), a.get(3) & 0xffff_ffff);
        if !matches!(length, 36 | 48) {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        if length == 48 && self.words::<1>(buffer + FLAGS, 4)?[0] & !3 != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        info::check_process(&self.handles, a.handle(0))?;
        let map = self.drives.map();
        let need = (length as u32).to_le_bytes();
        let wrote = self.memory.write(buffer, &map) && (a.get(4) == 0 || self.memory.write(a.get(4), &need));
        wrote.then_some(()).ok_or(Status::ACCESS_VIOLATION)
    }

    /// 写一个 UNICODE_STRING 和跟着它的字（以 0 结尾）
    fn give_text(&self, buffer: u64, length: u64, need_at: u64, text: &[u16]) -> Result<(), Status> {
        let bytes = text.len() * 2;
        let need = 16 + bytes + 2;
        if need_at != 0 && !self.memory.write(need_at, &(need as u32).to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if length < need as u64 {
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let mut out = Vec::with_capacity(need);
        out.extend_from_slice(&(bytes as u16).to_le_bytes());
        out.extend_from_slice(&((bytes + 2) as u16).to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(buffer + 16).to_le_bytes());
        out.extend(text.iter().chain(&[0]).flat_map(|unit| unit.to_le_bytes()));
        if self.memory.write(buffer, &out) {
            Ok(())
        } else {
            Err(Status::ACCESS_VIOLATION)
        }
    }

    /// 写一整段：`at_least` 时给多了也行。给少了答 `short`；实际多大总写
    fn give_bytes(&self, a: &Arguments, bytes: &[u8], at_least: bool, short: Status) -> Result<(), Status> {
        let (buffer, length, need_at) = (a.get(1), a.get(2) & 0xffff_ffff, a.get(3));
        if need_at != 0 && !self.memory.write(need_at, &(bytes.len() as u32).to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if length < bytes.len() as u64 || (!at_least && length != bytes.len() as u64) {
            return Err(short);
        }
        if self.memory.write(buffer, bytes) {
            Ok(())
        } else {
            Err(Status::ACCESS_VIOLATION)
        }
    }

    /// CL/system_33、35、37、58、145、149、163：给多了只写结构本身。83 给少了答 C0000023。
    /// 查系统信息的这几类（`query_system` 不认的都到这里）。
    pub(super) fn query_system_more(&self, a: &Arguments) -> Result<(), Status> {
        let length = a.get(2) & 0xffff_ffff;
        let words = |v: &[u64]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        const MISMATCH: Status = Status::INFO_LENGTH_MISMATCH;
        match a.get(0) as u32 {
            // 每个处理器 0x30 字节：空着、内核（连空着的）、用户，延迟过程、中断各多久，中断几次（文档「GetSystemTimes」
            // 「SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION」）。只要前几个处理器的也行（`/processor_times_one`），给多了行
            // （`_more`），不是整数个的 C0000004、写全部要多大（`_40`、`NtQuerySystemInformationEx/processor_times`）
            8 => {
                const ONE: usize = 0x30;
                let all: Vec<u8> = self
                    .processor_times()
                    .iter()
                    .flat_map(|&(idle, kernel, user)| words(&[idle, idle + kernel, user, 0, 0, 0]))
                    .collect();
                let room = length as usize;
                if room == 0 || !room.is_multiple_of(ONE) {
                    self.give_bytes(a, &all, true, MISMATCH)?;
                    return Err(MISMATCH);
                }
                self.give_bytes(a, &all[..room.min(all.len())], true, MISMATCH)
            }
            // 这台没有的调试器：头一格是「开了没有」，第二格是「不在」（`/kernel_debugger`）
            35 => self.give_bytes(a, &[0, 1], true, MISMATCH),
            // 全局标志：一个都没开；.NET 的包在不在；高速缓存一行多大（给共用的数据留多宽）
            9 => self.give_bytes(a, &[0; 4], false, MISMATCH),
            59 => self.give_bytes(a, &1u32.to_le_bytes(), false, MISMATCH),
            58 => {
                let line = u32::from(super::procinfo::mac_topology().line);
                self.give_bytes(a, &line.to_le_bytes(), true, MISMATCH)
            }
            // 处理异常时修了几次、派了几次（`/exceptions_length`）：没在数
            33 => self.give_bytes(a, &[0; 16], true, MISMATCH),
            // 安全启动：没开、这台「电脑」也没有（文档「Confirm-SecureBootUEFI」的两种答法，`/secure_boot_length`）
            145 => self.give_bytes(a, &[0; 2], true, MISMATCH),
            // 闰秒：开着、没有标志（`/leap_second`；中间 3 个字节真 Windows 不写，这里写 0）
            206 => self.give_bytes(a, &1u64.to_le_bytes(), false, MISMATCH),
            // 每个节点的处理器（文档「GetNumaNodeProcessorMask」「GetNumaHighestNodeNumber」）：最大的节点号、空 4 个字节、
            // 一个节点一格 GROUP_AFFINITY；只有第 0 个节点。放得下就行（`/numa_map`）
            55 => self.give_bytes(a, &words(&[0, self.machine.affinity(), 0]), true, MISMATCH),
            149 => self.give_bytes(a, &[0; 3], true, MISMATCH),
            163 => self.give_bytes(a, &[0], true, MISMATCH),
            // 注册表的配额：最多、现在用了多少（文档「GetSystemRegistryQuota」），再是分页内存池（`/registry_quota`）
            37 => self.give_bytes(a, &words(&[0x7fff_ffff | 0x100_0000 << 32, u64::MAX]), true, MISMATCH),
            73 => self.give_bytes(a, &topology::old_records(super::procinfo::mac_topology()), true, MISMATCH),
            76 => self.firmware(a),
            // 各处理器空着用掉的周期
            83 => {
                let all: Vec<u64> = self.processor_times().iter().map(|p| times::cycles(p.0 * 100)).collect();
                self.give_bytes(a, &words(&all), true, Status::BUFFER_TOO_SMALL)
            }
            88 => self.image_by_process(a),
            // 装着哪些驱动：给多了也行（twenty/procmore.c 的 modules）
            11 => self.give_bytes(a, &identity::drivers(), true, MISMATCH),
            // 各处理器在内核里用掉的周期，长度的规矩和第 83 类一样
            108 => {
                let all: Vec<u64> = self.processor_times().iter().map(|p| times::cycles(p.1 * 100)).collect();
                self.give_bytes(a, &words(&all), true, Status::BUFFER_TOO_SMALL)
            }
            // CL/system_150、NL/system_150：询长是空的，给地方才需要特权。
            150 if length != 0 => Err(Status::PRIVILEGE_NOT_HELD),
            150 if a.get(3) == 0 || self.memory.write(a.get(3), &0u32.to_le_bytes()) => Ok(()),
            150 => Err(Status::ACCESS_VIOLATION),
            // 32 位程序看到的基本信息（文档「GetSystemInfo」对「GetNativeSystemInfo」）：最高地址不一样；wow64.dll 用它定 32 位那边
            // 要内存最高到哪。处理器说成 x86 的
            62 => {
                let mut answer = info::system_basic_information(self.machine);
                if let (Some(highest), Some(field)) =
                    (base_nt::wow::highest(), answer.fields.iter_mut().find(|field| field.0 == 0x28))
                {
                    field.1 = highest;
                }
                self.give(a.get(1), length, a.get(3), &answer)
            }
            63 => {
                let mut answer = info::system_cpu_information(self.machine);
                if let Some(field) = answer.fields.iter_mut().find(|field| field.0 == 0) {
                    field.1 = 0;
                }
                self.give(a.get(1), length.min(answer.size as u64), a.get(3), &answer)
            }
            // 真的那一份：和第 0 类一样
            114 => self.give(a.get(1), length, a.get(3), &info::system_basic_information(self.machine)),
            // 处理器的品牌字串：CPUID 那 48 个字节原样，后面一个 0，一共总是 49（`brand.c`：两串一样、49、给少了 C0000004）。
            // 不是给人看的那个名字：借来的 wow64cpu.dll 从这里认 Rosetta，认不出就用远跳回 64 位，Rosetta 里隔一阵有一次
            // 跳过去还在按 32 位跑（Node 的 32 位版一开第二条线程就崩），认出来用的远调、远回没有这个毛病
            105 => self.give_bytes(a, &super::procinfo::brand(), true, MISMATCH),
            class => {
                let (status, size) = system_error(class, length as u32);
                if a.get(3) != 0 && size.is_some_and(|n| !self.memory.write(a.get(3), &n.to_le_bytes())) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                Err(status)
            }
        }
    }

    /// 固件表（文档「GetSystemFirmwareTable」「EnumSystemFirmwareTables」，SYSTEM_FIRMWARE_TABLE_INFORMATION：谁的表、做什么、
    /// 哪一张、后面多长，再是内容）。只有 SMBIOS（'RSMB'，[`base_nt::smbios`]）一张；放不下 C0000023、写要多大（`/smbios_size`）；
    /// 没有的提供者 C0000002、写 0（`/firmware_unknown`）；长度和「表多长」那一格怎么算见 `tools/nt-answers/firmware.c`
    fn firmware(&self, a: &Arguments) -> Result<(), Status> {
        const HEAD: u64 = 16;
        const SMBIOS: u32 = u32::from_be_bytes(*b"RSMB");
        let (at, length, need_at) = (a.get(1), a.get(2) & 0xffff_ffff, a.get(3));
        let need = |n: u32| {
            if need_at == 0 || self.memory.write(need_at, &n.to_le_bytes()) {
                Ok(())
            } else {
                Err(Status::ACCESS_VIOLATION)
            }
        };
        if length < HEAD {
            need(HEAD as u32)?;
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        // 程序在「表多长」那一格里填的是几都不算数，只看总长度
        let [first, _] = self.words::<2>(at, HEAD)?;
        let (provider, action) = (first as u32, (first >> 32) as u32);
        if provider != SMBIOS {
            need(0)?;
            // 别的几种（ACPI 的表、BIOS 的内存）真机上有，这里没有
            self.not_done("NtQuerySystemInformation", 76, Some("SMBIOS 以外的固件表"));
            return Err(Status::NOT_IMPLEMENTED);
        }
        let bytes = match action {
            // 列有哪几张：SMBIOS 只有第 0 张
            0 => vec![0; 4],
            1 => {
                let topology = super::procinfo::mac_topology();
                let (processor, mhz) = super::procinfo::processor();
                base_nt::smbios::raw(&base_nt::smbios::Facts {
                    processor,
                    vendor: super::procinfo::vendor(),
                    id: super::procinfo::processor_id(),
                    mhz,
                    cores: topology.levels.iter().map(|l| l.cores).sum(),
                    threads: topology.processors(),
                    memory: self.machine.physical_pages * info::PAGE,
                })
            }
            _ => {
                need(length as u32)?;
                return Err(Status::INVALID_PARAMETER_1);
            }
        };
        let size = bytes.len() as u32;
        need(HEAD as u32 + size)?;
        if !self.memory.write(at + 12, &size.to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if length < HEAD + u64::from(size) {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        if self.memory.write(at + HEAD, &bytes) {
            Ok(())
        } else {
            Err(Status::ACCESS_VIOLATION)
        }
    }

    /// 每个处理器空着、内核、用户用了多少；个数总是程序看到的处理器个数
    pub(super) fn processor_times(&self) -> Vec<(u64, u64, u64)> {
        let mut all = times::processors();
        all.resize(self.machine.processors as usize, (0, 0, 0));
        all
    }

    /// 第 88 类：按进程号问映像的名字（设备路径）。给的是进程号和一个 UNICODE_STRING；放不下答 C0000004、把最大长度改成要的
    /// （`/image_by_pid_short`、`/image_by_pid_child_short`）；没有这个进程 C000000B，给的是线程号也是（`/image_by_thread_id`）。
    /// 进程号最低两位不看。别的底座进程的：自己开的、开着句柄的记着，结束了也答得出（`/image_by_pid_child_ended`）；不认得的去问它
    fn image_by_process(&self, a: &Arguments) -> Result<(), Status> {
        const SIZE: u64 = 24;
        const SYSTEM: u64 = 4;
        if a.get(2) & 0xffff_ffff != SIZE {
            // CL/system_88：长度不合也写 0x18。
            if a.get(3) != 0 && !self.memory.write(a.get(3), &(SIZE as u32).to_le_bytes()) {
                return Err(Status::ACCESS_VIOLATION);
            }
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let at = a.get(1);
        let [id, lengths, to] = self.words::<3>(at, SIZE)?;
        let text = match id & !3 {
            SYSTEM => Vec::new(),
            id if id == u64::from(process::this_id()) => device_path(&self.image_path()?),
            // 别的底座进程（chromium/secname3.c 的 s88）
            id => {
                let image = u32::try_from(id).ok().and_then(<H::Process as process::Process>::image_by_id);
                device_path(&image.ok_or(Status::INVALID_CID)?.encode_utf16().collect::<Vec<u16>>())
            }
        };
        let need = text.len() * 2 + 2;
        if a.get(3) != 0 && !self.memory.write(a.get(3), &(SIZE as u32).to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if ((lengths >> 16) as u16 as usize) < need {
            self.memory.write(at + 10, &(need as u16).to_le_bytes());
            return Err(Status::INFO_LENGTH_MISMATCH);
        }
        let bytes: Vec<u8> = text.iter().chain(&[0]).flat_map(|unit| unit.to_le_bytes()).collect();
        let head = (need as u32 - 2) | (need as u32) << 16;
        if !self.memory.write(to, &bytes) || !self.memory.write(at + 8, &head.to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(())
    }

    /// ADR 0390，补丁 0639。底座和 rstrtmgr 之间只传 NT 路径与 RM_UNIQUE_PROCESS
    /// 的三个小端 DWORD。查路径不创建句柄，否则查名单本身也会变成占用者。
    fn restart_file_users(&self, input: u64, size: u64) -> Result<Vec<u8>, Status> {
        if input == 0 || size == 0 || size > u64::from(u16::MAX) || !size.is_multiple_of(2) {
            return Err(Status::INVALID_PARAMETER);
        }
        let text = self.read_utf16(input, size).ok_or(Status::ACCESS_VIOLATION)?;
        let name = Name { root: 0, text: Some(text), flags: 0 };
        let base_nt::dos::Target::File(path) = self.target_named(&name)? else {
            return Err(Status::NOT_SUPPORTED);
        };
        let file = crate::files::find(&self.drives, &path)?;
        // 微软 RmGetList：登记目录时查询返回 ERROR_ACCESS_DENIED。
        if file.folder {
            return Err(Status::ACCESS_DENIED);
        }
        let shared = crate::shared::shared().ok_or(Status::INSUFFICIENT_RESOURCES)?;
        let mut bytes = Vec::new();
        let users = shared.file_users(file.registered_id()?).ok_or(Status::INSUFFICIENT_RESOURCES)?;
        for (pid, started) in users {
            bytes.extend_from_slice(&pid.to_le_bytes());
            bytes.extend_from_slice(&started.to_le_bytes());
        }
        Ok(bytes)
    }

    /// 查系统信息 Ex 的另几类：输入、输入多大、放在哪、多大、实际多大在第 1 到 5 个参数。不归这里的答 None
    pub(super) fn query_system_ex_more(&self, a: &Arguments) -> Option<Status> {
        let class = a.get(0) as u32;
        // 后 4 个参数和 NtQuerySystemInformation 的一样排
        let rest = [class.into(), a.get(3), a.u32(4).into(), a.get(5)];
        let rest = Arguments::over(&rest);
        let (input, input_length) = (a.get(1), a.get(2) & 0xffff_ffff);
        let query = || {
            match class {
                // 能跑哪几种处理器的程序（文档「IsWow64Process2」「GetProcessInformation」的 ProcessMachineTypeInfo，
                // [`topology::machines`]）。没给进程就没有「这个进程的」（`/machines_no_process`）
                181 | 230 => {
                    if input == 0 || input_length != 8 {
                        return Err(Status::INVALID_PARAMETER);
                    }
                    let [process] = self.words::<1>(input, 8)?;
                    let mut machine = None;
                    if process != 0 {
                        let process = process as i64 as base_nt::handles::Handle;
                        info::check_process(&self.handles, process)?;
                        let other = base_nt::process::which(&self.handles, process, info::QUERY_PROCESS)?;
                        machine = Some(match other.as_deref() {
                            Some(other) => self.machine_of(other),
                            None => base_nt::wow::machine(),
                        });
                    }
                    self.give_bytes(&rest, &topology::machines(machine), true, Status::BUFFER_TOO_SMALL)
                }
                175 => {
                    let [process] = if input_length == 8 { self.words::<1>(input, 8)? } else { [0] };
                    if process != 0 {
                        info::check_process(&self.handles, process as i64 as base_nt::handles::Handle)?;
                    }
                    let bytes = topology::cpu_sets(super::procinfo::mac_topology());
                    self.give_bytes(&rest, &bytes, true, Status::BUFFER_TOO_SMALL)
                }
                // 这几类多说一个处理器组，只有第 0 组（`/idle_cycles_group_1`）
                8 | 73 | 83 => {
                    if input == 0 || input_length < 2 {
                        return Err(Status::INVALID_PARAMETER);
                    }
                    let [group] = self.words::<1>(input, 2)?;
                    if group != 0 {
                        return Err(Status::INVALID_PARAMETER);
                    }
                    self.query_system_more(&rest)
                }
                // 有的类只有 NtQuerySystemInformation 能问（`/basic`、`/basic_no_input`）；没有的（`/unknown_255`）
                _ if input == 0 => Err(Status::INVALID_PARAMETER),
                0 | 255 => Err(Status::INVALID_INFO_CLASS),
                _ => Err(Status::NOT_IMPLEMENTED),
            }
        };
        match class {
            107 => None,
            0x4b52_4d01 => Some(
                self.restart_file_users(input, input_length)
                    .and_then(|bytes| self.give_bytes(&rest, &bytes, true, Status::BUFFER_TOO_SMALL))
                    .err()
                    .unwrap_or(Status::SUCCESS),
            ),
            loading::LOAD_FAILURE => Some(
                self.load_failure(input, input_length)
                    .and_then(|bytes| self.give_bytes(&rest, &bytes, true, Status::BUFFER_TOO_SMALL))
                    .err()
                    .unwrap_or(Status::SUCCESS),
            ),
            0x200.. => Some(Status::INVALID_INFO_CLASS),
            _ => Some(query().err().unwrap_or(Status::SUCCESS)),
        }
    }

    /// NtReadFile、NtWriteFile 提了一次（[`base_nt::traffic`]）。字节在读写做完的地方算：答 PENDING 的可能早做完了，也可能还没有
    pub(super) fn read_file_counted(&self, a: &Arguments) -> Status {
        let status = self.read_file(a);
        TRAFFIC.asked(Way::Read, status);
        status
    }
    pub(super) fn write_file_counted(&self, a: &Arguments) -> Status {
        let status = self.write_file(a);
        TRAFFIC.asked(Way::Write, status);
        status
    }
}

/// 进程的口令（第 36 类，文档「EncodePointer」用的那种「每个进程不一样的数」）：头一回问时定下
fn process_cookie() -> u32 {
    static COOKIE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *COOKIE.get_or_init(|| random() as u32 | 1)
}

/// `X:\…` 写成设备路径（文档「QueryDosDevice」「GetProcessImageFileName」：盘符指着 `\Device\HarddiskVolume几`）。
/// 几用盘符在字母表里第几个，C 是 3；不是盘符开头的照原样
pub(super) fn device_path(path: &[u16]) -> Vec<u16> {
    match path {
        [letter, colon, rest @ ..] if *colon == u16::from(b':') => {
            let letter = (*letter as u8).to_ascii_uppercase();
            if !letter.is_ascii_uppercase() {
                return path.to_vec();
            }
            let head = format!("\\Device\\HarddiskVolume{}", letter - b'A' + 1);
            head.encode_utf16().chain(rest.iter().copied()).collect()
        }
        _ => path.to_vec(),
    }
}

/// 现在在哪个处理器上，照这条线程的掩码说（[`tuning::processor_within`]）
pub(super) fn within_affinity(actual: u32, system: u64) -> u32 {
    let process = PROCESS.affinity(system);
    let mask = Thread::current().map_or(process, |thread| thread.tuning().affinity(process));
    tuning::processor_within(actual, mask)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};

    #[test]
    fn restart_file_users_check_name() {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let text: Vec<u16> = r"\??\C:\".encode_utf16().collect();
        calls.drives.set(b'C', std::env::temp_dir());
        let addr = text.as_ptr() as u64;
        let ask = |address, length| calls.query_system_ex(&Arguments::over(&[0x4b52_4d01, address, length, 0, 0, 0]));
        assert_eq!(ask(0, 2), Status::INVALID_PARAMETER);
        assert_eq!(ask(addr, 0), Status::INVALID_PARAMETER);
        assert_eq!(ask(addr, 3), Status::INVALID_PARAMETER);
        assert_eq!(ask(addr, 65536), Status::INVALID_PARAMETER);
        assert_eq!(ask(addr, text.len() as u64 * 2), Status::ACCESS_DENIED);
    }

    /// classes.c、nolen.c：不动长度、写 0、写实际大小，以及大缓冲区的尾巴。
    #[test]
    fn system_class_lengths() {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let mut buf = [0xa5u8; 32];
        let mut need = 0x5555u32;
        let address = buf.as_mut_ptr() as u64;
        let returned = &raw mut need as u64;
        let ask = |class, size| calls.query_system(&Arguments::over(&[class, address, size, returned]));
        assert_eq!(ask(27, 1), Status::INVALID_INFO_CLASS);
        assert_eq!(need, 0x5555);
        assert_eq!(ask(106, 1), Status::INVALID_INFO_CLASS);
        assert_eq!(need, 0);
        assert_eq!(ask(7, 1), Status::INFO_LENGTH_MISMATCH);
        assert_eq!(need, 24);
        assert_eq!(ask(88, 32), Status::INFO_LENGTH_MISMATCH);
        assert_eq!(need, 24);
        assert_eq!(ask(228, 3), Status::INFO_LENGTH_MISMATCH);
        assert_eq!(need, 3);
        assert_eq!(ask(150, 1), Status::PRIVILEGE_NOT_HELD);
        assert_eq!(need, 3);
        assert_eq!(ask(150, 0), Status::SUCCESS);
        assert_eq!(need, 0);
        assert_eq!(ask(35, 1), Status::INFO_LENGTH_MISMATCH);
        assert_eq!(need, 2);
        assert_eq!(buf, [0xa5; 32]);
        assert_eq!(ask(35, 32), Status::SUCCESS);
        assert_eq!(&buf[..3], &[0, 1, 0xa5]);
        assert_eq!(need, 2);
    }

    /// CL/process_47、61、66、67、97，NL/process_47：缺长度指针与没给缓冲区分开看。
    #[test]
    fn process_class_lengths() {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let mut buf = [0xa5u8; 32];
        let mut need = 0x5555u32;
        let address = buf.as_mut_ptr() as u64;
        let returned = &raw mut need as u64;
        let ask = |class, size, out| calls.query_process(&Arguments::over(&[u64::MAX, class, address, size, out]));
        assert_eq!(ask(47, 2, 0), Status::INVALID_PARAMETER);
        assert_eq!(ask(47, 3, returned), Status::INVALID_PARAMETER);
        assert_eq!(need, 0x5555);
        assert_eq!(ask(47, 0, returned), Status::BUFFER_TOO_SMALL);
        assert_eq!(need, 2);
        assert_eq!(ask(61, 32, returned), Status::SUCCESS);
        assert_eq!(&buf[..2], &[0, 0xa5]);
        assert_eq!(need, 1);
        assert_eq!(ask(84, 3, returned), Status::INFO_LENGTH_MISMATCH);
        assert_eq!(ask(84, 4, returned), Status::ACCESS_DENIED);
        assert_eq!(ask(97, 4, returned), Status::INFO_LENGTH_MISMATCH);
        assert_eq!(need, 8);
        for class in [66, 67] {
            assert_eq!(ask(class, 0, 0), Status::SUCCESS);
            assert_eq!(ask(class, 1, 0), Status::INFO_LENGTH_MISMATCH);
            assert_eq!(ask(class, 16, returned), Status::SUCCESS);
            assert_eq!(need, 8);
            assert_eq!(buf[8], 0xa5);
        }
    }

    /// CL/set_process_*、CL/set_thread_*：拒绝一类、长度有误和全零结构里缺少句柄分开答。
    #[test]
    fn setting_class_lengths() {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let input = [0u64; 3];
        let address = input.as_ptr() as u64;
        let set = |class, size| calls.tune_process(&Arguments::over(&[u64::MAX, class, address, size]));
        assert_eq!(set(67, 7), Some(Status::INFO_LENGTH_MISMATCH));
        assert_eq!(set(67, 8), Some(Status::ACCESS_DENIED));
        assert_eq!(set(82, 7), Some(Status::INFO_LENGTH_MISMATCH));
        assert_eq!(set(82, 8), Some(Status::NOT_SUPPORTED));
        assert_eq!(set(91, 4), Some(Status::PRIVILEGE_NOT_HELD));
        assert_eq!(set_thread_length(57), Ok(24));
        assert_eq!(set_thread_length(58), Err(Status::INVALID_INFO_CLASS));
        assert_eq!(set_thread_length(50), Err(Status::ACCESS_DENIED));
    }

    /// HT/snapshot_size_*、snapshot_event、snapshot_access_*：只写整项，保留格不动，重复句柄算在一起。
    #[test]
    fn handle_snapshot() {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let event = Object::Event(Arc::new(base_nt::Event::new(false, false)));
        let first = calls.handles.insert(event.clone(), 0x1f0003);
        let second = calls.handles.insert(event, 2);
        let mut buf = [u64::MAX; 13];
        let mut need = 0u32;
        let address = buf.as_mut_ptr() as u64;
        let returned = &raw mut need as u64;
        let ask = |size| calls.query_process(&Arguments::over(&[u64::MAX, 51, address, size, returned]));
        assert_eq!(ask(7), Status::INFO_LENGTH_MISMATCH);
        assert_eq!(need, 16);
        assert_eq!(ask(55), Status::INFO_LENGTH_MISMATCH);
        assert_eq!(need, 96);
        assert_eq!(buf, [u64::MAX; 13]);
        assert_eq!(ask(56), Status::INFO_LENGTH_MISMATCH);
        assert_eq!(buf[1], u64::MAX);
        assert_eq!(buf[2], first as u64);
        assert_eq!(buf[3], 2);
        assert_eq!(buf[5] as u32, 0x1f0003);
        assert_ne!(buf[5] >> 32, 0);
        assert_eq!(buf[6], 0);
        assert_eq!(buf[7], u64::MAX);
        assert_eq!(ask(96), Status::SUCCESS);
        assert_eq!(buf[0], 2);
        assert_eq!(buf[7], second as u64);
        assert_eq!(buf[10] as u32, 2);
        assert_eq!(buf[12], u64::MAX);
        assert_eq!(calls.handles.close(first), Status::SUCCESS);
        assert_eq!(ask(96), Status::SUCCESS);
        assert_eq!((need, buf[0], buf[3]), (56, 1, 1));
    }

    /// attrs.c：长度不对、空属性和空名字时哪些调用清空句柄。
    #[test]
    fn attribute_errors() {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let mut handle = 0x5555u64;
        let bad = [0u64; 6];
        let args = [&raw mut handle as u64, 0, bad.as_ptr() as u64, 0];
        let a = Arguments::over(&args);
        assert_eq!(calls.open_job(&a), Status::INVALID_PARAMETER);
        assert_eq!(handle, 0x5555);
        assert_eq!(calls.open_key(&a), Status::ACCESS_VIOLATION);
        assert_eq!(handle, 0);
        handle = 0x5555;
        assert_eq!(calls.create_job(&a), Status::INVALID_PARAMETER);
        assert_eq!(handle, 0);
        handle = 0x5555;
        assert_eq!(calls.create_keyed_event(&a), Status::INVALID_PARAMETER);
        assert_eq!(handle, 0);
        handle = 0x5555;
        assert_eq!(calls.open_section(&a), Status::INVALID_PARAMETER);
        assert_eq!(handle, 0);
        let empty = [0u64; 2];
        let attrs = [48, 0, empty.as_ptr() as u64, 0, 0, 0];
        let args = [&raw mut handle as u64, 0, attrs.as_ptr() as u64, 0];
        let a = Arguments::over(&args);
        handle = 0x5555;
        assert_eq!(calls.open_key_ex(&a), Status::OBJECT_PATH_SYNTAX_BAD);
        assert_eq!(handle, 0);
        assert_eq!(calls.create_keyed_event(&a), Status::SUCCESS);
        assert_ne!(handle, 0);
        assert_eq!(calls.handles.close(handle as i64), Status::SUCCESS);
        assert_eq!(calls.open_keyed_event(&a), Status::OBJECT_PATH_SYNTAX_BAD);
        assert_eq!(handle, 0);
    }

    /// mitigread.c、MG/after6、cleared6：反复设置仍可查，拒绝放宽不改变原值。
    #[test]
    fn mitigation_readback_and_warning() {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let mut pair = [6u32, 1];
        let args = [u64::MAX, 52, pair.as_mut_ptr() as u64, 8, 0];
        let a = Arguments::over(&args);
        assert_eq!(calls.tune_process(&a), Some(Status::SUCCESS));
        assert_eq!(calls.tune_process(&a), Some(Status::SUCCESS));
        assert!(calls.told_not_done("NtSetInformationProcess", 52));
        pair[1] = 0;
        assert_eq!(calls.tune_process(&a), Some(Status::ACCESS_DENIED));
        assert_eq!(calls.query_process_tuning(&a), Some(Status::SUCCESS));
        assert_eq!(pair, [6, 1]);
    }
}
