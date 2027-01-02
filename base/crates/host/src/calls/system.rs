// SPDX-License-Identifier: LGPL-2.1-or-later
//! 零碎的一批：注册表落盘、一次读几个值、改键自己的，电源（规矩在 [`base_nt::electric`]），和底座的令牌（普通用户）做不了的那些。
//! 答案照真 Windows（tools/nt-answers/q_misc3.h），题目名写在旁边。没有公开文档的参数次序参照 Wine 的 include/winternl.h（只取接口）。

use super::*;
use base_nt::electric::{self, Facts};
use base_nt::registry::{KEY_QUERY_VALUE, KEY_SET_VALUE};
use std::sync::{Mutex, PoisonError};

/// 一次最多读几个值：多了当是坏的
const MOST_VALUES: u32 = 0x1_0000;
/// 关机的特权（文档「Privilege Constants」的 SE_SHUTDOWN_NAME，号码照 LsaLookupPrivilegeValue）
const SE_SHUTDOWN: u64 = 19;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// `NtFlushKey`（文档「RegFlushKey」）：什么权限的键句柄都行（`/read_only`、`/no_access`）。改的早就写进账本文件了
    /// （ADR 0318），这里等它落到盘上
    pub(super) fn flush_key(&self, a: &Arguments) -> Status {
        match self.key_at(a.handle(0), 0) {
            Ok(_) => {
                if !self.registry.flush() {
                    self.not_done("NtFlushKey", 0, Some("把注册表写到盘上"));
                }
                Status::SUCCESS
            }
            Err(status) => status,
        }
    }

    /// `NtQueryMultipleValueKey`（winternl.h；文档「RegQueryMultipleValuesW」）的 6 个参数：键、一项 0x18 字节的 KEY_VALUE_ENTRY
    /// （名字，答多大、在哪、种类）几项、几项、放数据的地方、它多大（答用了多大）、全部要多大（可以不要）。
    /// 数据一个挨一个，从 4 的倍数开始（`/all`）；放不下的那几项写 0，答 80000005（`/short`、`/zero_room`）
    pub(super) fn query_multiple_values(&self, a: &Arguments) -> Status {
        let query = || {
            let (entries, count, buffer, length_at, need_at) =
                (a.get(1), a.get(2) as u32, a.get(3), a.get(4), a.get(5));
            let mut room = [0; 4];
            if !self.memory.read(length_at, &mut room) || need_at != 0 && !self.memory.can_write(need_at, 4) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let room = u64::from(u32::from_le_bytes(room));
            let key = self.key_at(a.handle(0), KEY_QUERY_VALUE)?;
            if count > MOST_VALUES {
                return Err(Status::INVALID_PARAMETER);
            }
            let (mut used, mut need) = (0u64, 0u64);
            let mut full = false;
            for i in 0..u64::from(count) {
                let entry = entries + 0x18 * i;
                let mut name = [0; 8];
                if !self.memory.read(entry, &mut name) || !self.memory.can_write(entry + 8, 12) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                let name = self.unicode_string(u64::from_le_bytes(name))?;
                let (kind, data) = match key.value(&name).or_else(|e| {
                    if e != Status::OBJECT_NAME_NOT_FOUND {
                        return Err(e);
                    }
                    crate::proxy::value(&key, &name, self.token.user()).ok_or(e)
                }) {
                    Ok(value) => value,
                    // 缺一个就不答了，全部要多大写 0（`/missing`）
                    Err(status) => {
                        self.memory.write(need_at, &0u32.to_le_bytes());
                        return Err(status);
                    }
                };
                let at = need.next_multiple_of(4);
                need = at + data.len() as u64;
                full |= need > room;
                let mut say = [0u32; 3];
                if !full {
                    // 对齐空出来的写 0（`/all`）
                    let gap = [0; 4];
                    if !self.memory.write(buffer + used, &gap[..(at - used) as usize])
                        || !self.memory.write(buffer + at, &data)
                    {
                        return Err(Status::ACCESS_VIOLATION);
                    }
                    used = need;
                    say = [data.len() as u32, at as u32, kind];
                }
                self.memory.write(entry + 8, &say.map(u32::to_le_bytes).concat());
            }
            if count != 0 {
                self.memory.write(length_at, &(used as u32).to_le_bytes());
            }
            self.memory.write(need_at, &(need as u32).to_le_bytes());
            Ok(if full { Status::BUFFER_OVERFLOW } else { Status::SUCCESS })
        };
        query().unwrap_or_else(|status| status)
    }

    /// `NtSetInformationKey`（wdm.h 的 ZwSetInformationKey）的 4 个参数：键、改什么、从哪读、多大（要正好）。
    /// 0 是最后写的时间；1 到 4 是几组标志，要 KEY_SET_VALUE；5 是句柄上的记号，什么权限都行（`/class_5`）
    pub(super) fn set_key_information(&self, a: &Arguments) -> Status {
        let set = || {
            let class = a.get(1) as u32;
            let size = match class {
                0 => 8,
                1..=5 => 4,
                _ => return Err(Status::INVALID_INFO_CLASS),
            };
            if a.get(3) & 0xffff_ffff != size {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let key = self.key_at(a.handle(0), if class == 5 { 0 } else { KEY_SET_VALUE })?;
            let mut value = [0; 8];
            if !self.memory.read(a.get(2), &mut value[..size as usize]) {
                return Err(Status::ACCESS_VIOLATION);
            }
            match (class, u64::from_le_bytes(value)) {
                (0, time) => self.registry.set_written(&key, time)?,
                // 本来就都是 0（NtQueryKey 第 5 到 8 类答的）
                (_, 0) => {}
                _ => self.not_done("NtSetInformationKey", class, Some("键的标志，设了也不管用，读出来还是 0")),
            }
            Ok(())
        };
        set().err().unwrap_or(Status::SUCCESS)
    }

    /// `NtPowerInformation`（文档「CallNtPowerInformation」）的 5 个参数：问什么、输入、输入多大、放答案的地方、它多大。
    /// 短了 C0000023，长了行，别的次序见 [`electric::check`]
    pub(super) fn power_information(&self, a: &Arguments) -> Status {
        let level = a.get(0) as u32;
        if level == base_nt::playing::NUMBER {
            return self.now_playing(a);
        }
        if level == base_nt::images::NUMBER {
            return self.decode_image(a);
        }
        if level == base_nt::speech::NUMBER {
            return self.read_aloud(a);
        }
        if level == base_nt::spelling::NUMBER {
            return self.spelling(a);
        }
        if level == base_nt::appbar::NUMBER {
            return self.appbar(a);
        }
        // 0321，底座进程内的约定，两个位数的记录同宽。PowerSetRequest 等的计数见 base_nt::power。
        if level == 0x4b505752 {
            base_nt::power::on_change(crate::power::apply);
            let mut bytes = [0; 12];
            if a.get(2) as u32 != 12 || !self.memory.read(a.get(1), &mut bytes) {
                return Status::INVALID_PARAMETER;
            }
            let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap_or_default());
            if word(0) == 0 {
                if a.get(4) as u32 != 4 || !self.memory.can_write(a.get(3), 4) {
                    return Status::ACCESS_VIOLATION;
                }
                let handle = self.handles.insert(Object::Event(Arc::new(base_nt::Event::power())), 0);
                if !self.memory.write(a.get(3), &(handle as u32).to_le_bytes()) {
                    self.handles.close(handle);
                    return Status::ACCESS_VIOLATION;
                }
                return Status::SUCCESS;
            }
            if let Ok(Opened { object: Object::Event(event), .. }) = self.handles.get(word(4) as Handle) {
                if let Some(request) = &event.power_request {
                    return if matches!(word(0), 1 | 2) && request.update(word(8), word(0) == 1) {
                        Status::SUCCESS
                    } else {
                        // 没有的那几种请求、没要过就撤，真 Windows 答 ERROR_NOT_SUPPORTED（tools/nt-answers/feel.c）
                        Status::NOT_SUPPORTED
                    };
                }
            }
            return Status::INVALID_HANDLE;
        }
        let (input, output) = (a.get(1) != 0 && a.get(2) as u32 != 0, a.get(3) != 0);
        let answer = || {
            electric::check(level, input, output)?;
            let answer = electric::answer(level, &self.power_facts(level))?;
            if (a.get(4) & 0xffff_ffff) < answer.len() as u64 {
                return Err(Status::BUFFER_TOO_SMALL);
            }
            if self.memory.write(a.get(3), &answer) {
                Ok(())
            } else {
                Err(Status::ACCESS_VIOLATION)
            }
        };
        answer().err().unwrap_or(Status::SUCCESS)
    }

    /// 只问这一种要的，问 Mac 的每一样都不便宜
    fn power_facts(&self, level: u32) -> Facts {
        let mut facts = Facts { plugged: true, processors: self.machine.processors.max(1), ..Facts::default() };
        match level {
            electric::BATTERY | electric::CAPABILITIES => {
                let now = crate::battery::now();
                facts.plugged = now.plugged;
                facts.percent = now.percent;
                facts.charging = now.charging;
                facts.minutes = now.minutes;
            }
            electric::PROCESSORS => facts.mhz = super::procinfo::mhz(),
            electric::INFORMATION => facts.idle = idle(),
            electric::LAST_WAKE => facts.wake = since_boot(c"kern.waketime"),
            electric::LAST_SLEEP => facts.sleep = since_boot(c"kern.sleeptime"),
            electric::EXECUTION => facts.execution = base_nt::power::wanted(),
            _ => {}
        }
        facts
    }

    /// 普通用户的令牌里没有这几样要的特权，真 Windows 什么参数都不看就答 C0000061：换注册表的文件
    /// （`NtLoadKey/null`、`NtSaveKey/bad`、`NtRestoreKey/bad`、`NtReplaceKey/null`、`NtUnloadKey/null`）、`NtUnloadDriver/null`、
    /// `NtCreatePagingFile/null`、`NtSetIntervalProfile/zero`、查固件变量（`NtQuerySystemEnvironmentValueEx/null`）
    pub(super) fn needs_privilege(&self, _: &Arguments) -> Status {
        Status::PRIVILEGE_NOT_HELD
    }

    /// `NtLoadDriver(名字)`、`NtDisplayString(字)`：先看给没给（`/null`），再是没有特权
    pub(super) fn needs_name_then_privilege(&self, a: &Arguments) -> Status {
        if a.get(0) == 0 {
            Status::INVALID_PARAMETER
        } else {
            Status::PRIVILEGE_NOT_HELD
        }
    }

    /// `NtShutdownSystem(怎么关)`、`NtInitiatePowerAction(…)`：关机的特权普通用户有，平时关着（`/no_privilege`）。
    /// 程序开了它再来要的：底座不替程序关用户的 Mac、也不让它睡，关、重开的是这个环境（ADR 0321，[`crate::reboot::ask_everyone`]）
    pub(super) fn shut_down(&self, a: &Arguments) -> Status {
        // 文档「SHUTDOWN_ACTION」只有三种（`/bad`），1 是重启
        match a.get(0) as u32 {
            3.. => Status::INVALID_PARAMETER,
            _ if !self.token.enabled(SE_SHUTDOWN) => Status::PRIVILEGE_NOT_HELD,
            #[cfg(target_arch = "x86_64")]
            how => {
                use crate::reboot::{After, Ask};
                crate::reboot::ask_everyone(if how == 1 { After::Restart } else { After::ShutDown }, Ask::Everyone)
            }
            #[cfg(not(target_arch = "x86_64"))]
            _ => Status::NOT_SUPPORTED,
        }
    }
    /// `NtInitiatePowerAction(做什么, 最少到哪一档, 怎么做, …)`：做什么照文档「POWER_ACTION」：4、6 关机，5 重启；怎么做照文档
    /// 「POWER_ACTION_POLICY」的 Flags。`ExitWindowsEx`（补丁 0080）从这里来：80000000 是谁都不问（EWX_FORCE），
    /// 别的都问，有一个不肯就不关。4（EWX_FORCEIFHUNG）照文档不理人的不问就结束，这里还是问用户：分不出它是死了还是正在存盘。
    /// 注销和电源没有关系，补丁 0080 写成「什么也不做、到关机那一档」（0、6），只在它和底座之间算数；注销不要特权
    /// （tools/nt-answers/reboot.c），别的写法照真 Windows 要（`/none`）
    pub(super) fn power_action(&self, a: &Arguments) -> Status {
        const POWER_SYSTEM_SHUTDOWN: u32 = 6;
        let log_off = (a.get(0) as u32, a.get(1) as u32) == (0, POWER_SYSTEM_SHUTDOWN);
        if !log_off && !self.token.enabled(SE_SHUTDOWN) {
            return Status::PRIVILEGE_NOT_HELD;
        }
        match a.get(0) as u32 {
            #[cfg(target_arch = "x86_64")]
            action @ (0 | 4..=6) if action != 0 || log_off => {
                use crate::reboot::{After, Ask};
                let after = match action {
                    0 => After::LogOff,
                    5 => After::Restart,
                    _ => After::ShutDown,
                };
                let ask = match a.get(2) as u32 {
                    flags if flags & 0x8000_0000 != 0 => Ask::Nobody,
                    _ => Ask::Everyone,
                };
                crate::reboot::ask_everyone(after, ask)
            }
            _ => {
                self.not_done("NtInitiatePowerAction", 0, Some("程序要睡眠，底座不替它动这台 Mac"));
                Status::NOT_SUPPORTED
            }
        }
    }

    /// `NtSetSystemTime(新的, 原来的放在哪)`（文档「SetSystemTime」）：什么都没给的成功（`/null_both`），别的没有特权
    pub(super) fn set_system_time(&self, a: &Arguments) -> Status {
        if a.get(0) == 0 {
            Status::SUCCESS
        } else {
            Status::PRIVILEGE_NOT_HELD
        }
    }

    /// `NtSetDebugFilterState`：要 SeDebugPrivilege，没有是 C0000022（`/no_privilege`、`/far`）
    pub(super) fn set_debug_filter(&self, _: &Arguments) -> Status {
        Status::ACCESS_DENIED
    }

    /// `NtSystemDebugControl`：没有内核调试器在的都是 C0000354；抓内核转储的 37 要特权（`/command_37`）
    pub(super) fn system_debug_control(&self, a: &Arguments) -> Status {
        if a.get(0) as u32 == 37 {
            Status::ACCESS_DENIED
        } else {
            Status::DEBUGGER_INACTIVE
        }
    }

    /// `NtQueryLicenseValue(名字, 种类放哪, 放哪, 多大, 要多大放哪)`（文档「SLGetWindowsInformation」）：底座没有这张表，都说没有；
    /// 名字空的、不给放要多大的 C000000D
    pub(super) fn query_license_value(&self, a: &Arguments) -> Status {
        if a.get(0) == 0 || a.get(4) == 0 {
            return Status::INVALID_PARAMETER;
        }
        match self.unicode_string(a.get(0)) {
            Ok(name) if name.is_empty() => Status::INVALID_PARAMETER,
            Ok(_) => Status::OBJECT_NAME_NOT_FOUND,
            Err(status) => status,
        }
    }

    /// `NtConvertBetweenAuxiliaryCounterAndPerformanceCounter`（文档「ConvertAuxiliaryCounterToPerformanceCounter」：机器没有这种计数器的
    /// 答 E_NOTIMPL；真的那台也没有，C00000BB）
    pub(super) fn convert_auxiliary_counter(&self, _: &Arguments) -> Status {
        Status::NOT_SUPPORTED
    }

    /// `NtSetDefaultUILanguage(语言)`：真的写进注册表，下次登录才换；底座的语言跟着 Mac 的设置走，不照程序的改
    pub(super) fn set_default_ui_language(&self, a: &Arguments) -> Status {
        if a.get(0) as u16 != crate::nls::own_language() {
            self.not_done("NtSetDefaultUILanguage", 0, Some("换界面语言，底座一直跟着 Mac 的设置"));
        }
        Status::SUCCESS
    }

    /// `NtRegisterThreadTerminatePort(端口)`：底座里没有端口这种东西，不坏的句柄也都不是
    pub(super) fn register_terminate_port(&self, a: &Arguments) -> Status {
        self.handles.get(a.handle(0)).err().unwrap_or(Status::OBJECT_TYPE_MISMATCH)
    }

    /// `NtSetEventBoostPriority(事件)`：就是触发它，等着的线程真的还会提一提；只收自动复位的（`/manual`）
    pub(super) fn set_event_boost(&self, a: &Arguments) -> Status {
        match self.handles.get(a.handle(0)) {
            Ok(Opened { object: Object::Event(event), access }) => {
                if access & base_nt::file::EVENT_MODIFY_STATE == 0 {
                    Status::ACCESS_DENIED
                } else if !event.auto_reset() {
                    Status::OBJECT_TYPE_MISMATCH
                } else {
                    event.set();
                    Status::SUCCESS
                }
            }
            Ok(_) => Status::OBJECT_TYPE_MISMATCH,
            Err(status) => status,
        }
    }
}

fn sysctl<const N: usize>(name: &std::ffi::CStr) -> Option<[u8; N]> {
    let mut out = [0u8; N];
    let mut size = N;
    // 安全：名字以 0 结尾，给的是 N 个字节和它的大小
    let ok = unsafe { libc::sysctlbyname(name.as_ptr(), out.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
    (ok == 0 && size == N).then_some(out)
}

/// 上一次睡、醒离开机多久，100 纳秒数（`sysctl` 的 kern.waketime、kern.sleeptime、kern.boottime，都是 timeval）；没睡过 0
fn since_boot(name: &std::ffi::CStr) -> u64 {
    let ticks = |name| {
        let time = sysctl::<16>(name).unwrap_or_default();
        let word = |at: usize| u64::from_le_bytes(time[at..at + 8].try_into().unwrap());
        word(0) * 10_000_000 + (word(8) & 0xffff_ffff) * 10
    };
    ticks(name).saturating_sub(ticks(c"kern.boottime"))
}

/// 从上回问到这回，处理器闲着百分之几；离得太近的答上回的
fn idle() -> u32 {
    static LAST: Mutex<([u64; 2], u32)> = Mutex::new(([0; 2], 0));
    let [idle, all] = crate::times::processors()
        .iter()
        .fold([0, 0], |[idle, all], &(i, kernel, user)| [idle + i, all + i + kernel + user]);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    // 一秒的处理器时间（100 纳秒数）
    if all.saturating_sub(last.0[1]) >= 10_000_000 {
        last.1 = (idle.saturating_sub(last.0[0]) * 100 / (all - last.0[1])) as u32;
        last.0 = [idle, all];
    }
    last.1
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_mac_answers_make_sense() {
        #[cfg(target_arch = "x86_64")]
        assert!((500..10_000).contains(&crate::calls::processor().1), "{}", crate::calls::processor().1);
        assert!(super::idle() <= 100);
        let (sleep, wake) = (super::since_boot(c"kern.sleeptime"), super::since_boot(c"kern.waketime"));
        let up = super::sysctl::<16>(c"kern.boottime").unwrap();
        let boot = u64::from_le_bytes(up[..8].try_into().unwrap());
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        for at in [sleep, wake] {
            assert!(at / 10_000_000 <= now - boot + 60, "{at}");
        }
    }
}
