// SPDX-License-Identifier: LGPL-2.1-or-later
//! 可等待计时器的系统调用（ADR 0292）：NtCreateTimer、NtOpenTimer、NtSetTimer、NtCancelTimer、NtQueryTimer。
//! 计时器本身在 [`base_nt::timer`]；等它在 [`base_nt::wait`]（到点时等的线程自己醒）。参数照文档「ZwCreateTimer」「ZwSetTimer」
//! 「ZwCancelTimer」，NtQueryTimer 的参数照 Wine 的 winternl.h（线索），答什么照真 Windows 的答案（`tools/nt-answers/q_timer.h`）。

use super::*;
use base_nt::timer::{Timer, TIMER_MODIFY_STATE, TIMER_QUERY_STATE};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 4 个参数：句柄放在哪、权限、OBJECT_ATTRIBUTES（可以没有；有名字的和事件同一个名字空间，只在这个进程里）、TIMER_TYPE
    pub(super) fn create_timer(&self, a: &Arguments) -> Status {
        let create = || {
            let given = match a.get(2) {
                0 => None,
                at => Some(Name::read(&self.memory, at)?),
            };
            let flags =
                given.as_ref().map_or_else(HandleFlags::default, |name| HandleFlags::from_attributes(name.flags));
            let name = given.filter(Self::has_name);
            let auto_reset = match a.get(3) as u32 {
                base_nt::timer::NOTIFICATION_TIMER => false,
                base_nt::timer::SYNCHRONIZATION_TIMER => true,
                _ => return Err(Status::INVALID_PARAMETER_4),
            };
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let security = base_nt::security::Given::of_attributes(&self.memory, a.get(2))?;
            let timer = Object::Timer(Arc::new(Timer::new(auto_reset))).secure(security);
            let done = self.insert_new(name, timer, a.get(1) as u32, flags);
            let (handle, status) = done.inspect_err(|status| self.no_handle(a.get(0), *status))?;
            self.memory.write(a.get(0), &handle.to_ne_bytes());
            Ok(status)
        };
        create().unwrap_or_else(|status| status)
    }

    /// 文档「ZwOpenTimer」：句柄放在哪、权限、OBJECT_ATTRIBUTES，和打开事件一样
    pub(super) fn open_timer(&self, a: &Arguments) -> Status {
        self.open_named(a, base_nt::names::Kind::Timer, a.get(1) as u32)
    }

    /// 句柄指着的计时器，要 `need` 这些权限
    fn timer(&self, handle: Handle, need: u32) -> Result<Arc<Timer>, Status> {
        match self.handles.get(handle)? {
            Opened { object: Object::Timer(_), access } if access & need != need => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Timer(timer), .. } => Ok(timer),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    /// 7 个参数：句柄、到点时间（LARGE_INTEGER：负数是从现在起多久，别的是从 1601 年起的哪个时刻）、完成例程、它的参数、
    /// ResumeTimer、周期（毫秒）、以前的状态放在哪（BOOLEAN，可以不给）。文档「SetWaitableTimer」：完成例程排给设它的线程。
    pub(super) fn set_waitable_timer(&self, a: &Arguments) -> Status {
        let set = || {
            let timer = self.timer(a.handle(0), TIMER_MODIFY_STATE)?;
            let due = self.memory.read_i64(a.get(1)).ok_or(Status::ACCESS_VIOLATION)?;
            let period = a.get(5) as u32 as i32;
            if period < 0 {
                return Err(Status::INVALID_PARAMETER_6);
            }
            let instant = std::time::Instant::now();
            let at = wait::left(due, now).map_or(instant, |left| instant + left);
            let period = std::time::Duration::from_millis(u64::from(period as u32));
            // 微软 FILETIME、SetWaitableTimer：正数从 1601 年起，过期的在下次检查时触发。
            let wall = (due > 0)
                .then(|| {
                    let ticks = (due as u64).saturating_sub(116_444_736_000_000_000);
                    std::time::UNIX_EPOCH
                        .checked_add(std::time::Duration::new(ticks / 10_000_000, (ticks % 10_000_000) as u32 * 100))
                })
                .flatten();
            let was = if a.get(2) == 0 {
                timer.schedule(at, wall, Some(period), instant)
            } else {
                let owner = base_nt::thread::Thread::current().ok_or(Status::UNSUCCESSFUL)?;
                let apc = base_nt::apc::Apc { function: a.get(2), arguments: [a.get(3), 0, 0] };
                timer.schedule_apc(at, wall, Some(period), instant, &owner, apc)
            };
            if a.get(6) != 0 {
                self.memory.write(a.get(6), &[u8::from(was)]);
            }
            Ok(())
        };
        set().err().unwrap_or(Status::SUCCESS)
    }

    /// 2 个参数：句柄、现在的状态放在哪（BOOLEAN，可以不给）
    pub(super) fn cancel_timer(&self, a: &Arguments) -> Status {
        let cancel = || {
            let timer = self.timer(a.handle(0), TIMER_MODIFY_STATE)?;
            let state = timer.cancel(std::time::Instant::now());
            if a.get(1) != 0 {
                self.memory.write(a.get(1), &[u8::from(state)]);
            }
            Ok(())
        };
        cancel().err().unwrap_or(Status::SUCCESS)
    }

    /// 5 个参数：句柄、类（只有第 0 类 TimerBasicInformation）、放在哪、多大、实际多大放在哪。
    /// 第 0 类 16 个字节：还剩多久（LARGE_INTEGER，100 纳秒）、现在触发了没有（BOOLEAN），只写这 9 个字节
    pub(super) fn query_timer(&self, a: &Arguments) -> Status {
        let query = || {
            let timer = self.timer(a.handle(0), TIMER_QUERY_STATE)?;
            if a.get(1) as u32 != 0 {
                return Err(Status::INVALID_INFO_CLASS);
            }
            if a.get(3) as u32 != 16 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            let instant = std::time::Instant::now();
            let (due, signaled) = timer.basic(instant);
            // 在走的：到点还有多久；没在走的（没设、取消了、到点过了）是 0 减现在的中断时间，就是负的开机时长（/unset、/cancelled、
            // /expired_relative、/expired_then_cancelled、/expired_auto_taken、/absolute_past、/signaled 都是 minus_uptime）
            let remaining = match due {
                Some(due) => (due.saturating_duration_since(instant).as_nanos() / 100) as i64,
                None => -(counter() as i64),
            };
            // 只写两个字段：后面 7 个填充的字节不动（/unset 这些 after=A5）
            if !self.memory.can_write(a.get(2), 16) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let mut out = [0u8; 9];
            out[..8].copy_from_slice(&remaining.to_le_bytes());
            out[8] = signaled.into();
            self.memory.write(a.get(2), &out);
            if a.get(4) != 0 {
                self.memory.write(a.get(4), &16u32.to_le_bytes());
            }
            Ok(())
        };
        query().err().unwrap_or(Status::SUCCESS)
    }
}
