// SPDX-License-Identifier: LGPL-2.1-or-later
//! 键控事件的系统调用（v5-23）：NtCreateKeyedEvent、NtWaitForKeyedEvent、NtReleaseKeyedEvent。
//! 碰头的规矩在 [`base_nt::keyed`]；这里取句柄、读超时、睡。没有公开文档，参数照 Wine 的 winternl.h（线索），
//! 答什么照真 Windows 的答案（`tools/nt-answers/q_keyed.h`）。

use super::*;
use base_nt::keyed::{Arrival, Keyed, Side, KEYEDEVENT_ALL_ACCESS, KEYEDEVENT_WAIT, KEYEDEVENT_WAKE};
use std::sync::LazyLock;

/// 句柄 0 指的那一个：进程里谁都能用（`handle_zero`）
static SYSTEM: LazyLock<Arc<Keyed>> = LazyLock::new(Arc::default);

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 4 个参数：句柄放在哪、权限、OBJECT_ATTRIBUTES（有名字的还没做）、标志（不管）
    pub(super) fn create_keyed_event(&self, a: &Arguments) -> Status {
        let create = || {
            let given = self.optional_attributes(a)?;
            // attrs.c 的 NtCreateKeyedEvent_empty：长度是 0 的名字也能建。
            if given.as_ref().is_some_and(|name| name.root != 0 || Self::has_name(name)) {
                return Err(Status::NOT_IMPLEMENTED);
            }
            if !self.memory.can_write(a.get(0), 8) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let access = match a.get(1) as u32 {
                a if a & 0x0200_0000 != 0 => KEYEDEVENT_ALL_ACCESS,
                a => a,
            };
            let flags =
                given.as_ref().map_or_else(HandleFlags::default, |name| HandleFlags::from_attributes(name.flags));
            let handle = self.handles.insert_with(Object::Keyed(Arc::default()), access, flags, None);
            self.memory.write(a.get(0), &(handle as u64).to_le_bytes());
            Ok(())
        };
        create().err().unwrap_or(Status::SUCCESS)
    }

    /// attrs.c 的 NtOpenKeyedEvent：先检查属性。还不能按名字打开键控事件。
    pub(super) fn open_keyed_event(&self, a: &Arguments) -> Status {
        match self.required_name(a) {
            Err(status) => self.attribute_error(a.get(0), status),
            Ok(_) => Status::NOT_IMPLEMENTED,
        }
    }

    /// 等：句柄、键、能不能被提醒（排着的调用 [`super::apc`] 在这里不跑：用它的锁、条件变量都不给）、放超时的地方（0 是一直等）
    pub(super) fn wait_for_keyed_event(&self, a: &Arguments) -> Status {
        self.meet(a, Side::Wait, KEYEDEVENT_WAIT)
    }

    /// 放：参数和等一样
    pub(super) fn release_keyed_event(&self, a: &Arguments) -> Status {
        self.meet(a, Side::Release, KEYEDEVENT_WAKE)
    }

    /// 句柄 0 是系统那一个；别的要是键控事件、有 `need` 这个权限
    fn keyed(&self, handle: Handle, need: u32) -> Result<Arc<Keyed>, Status> {
        if handle == 0 {
            return Ok(SYSTEM.clone());
        }
        match self.handles.get(handle)? {
            Opened { object: Object::Keyed(_), access } if access & need != need => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Keyed(keyed), .. } => Ok(keyed),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    /// 来了就和另一边碰头；没碰上就睡到碰上或者到时间（到时间答 102）
    fn meet(&self, a: &Arguments, side: Side, need: u32) -> Status {
        let meet = || {
            let keyed = self.keyed(a.handle(0), need)?;
            let key = a.get(1);
            Keyed::check_key(key)?;
            let timeout = match a.get(3) {
                0 => None,
                at => Some(self.memory.read_i64(at).ok_or(Status::ACCESS_VIOLATION)?),
            };
            let until = timeout.map(|value| wait::left(value, now).map(|left| std::time::Instant::now() + left));
            let ticket = match keyed.arrive(key, side) {
                Arrival::Met => {
                    // 叫醒排着的那一个
                    wait::changed();
                    return Ok(());
                }
                Arrival::Queued(ticket) => ticket,
            };
            loop {
                let seen = wait::generation();
                if keyed.met(ticket) {
                    return Ok(());
                }
                match until {
                    Some(None) => return if keyed.give_up(ticket) { Ok(()) } else { Err(Status::TIMEOUT) },
                    Some(Some(until)) if std::time::Instant::now() >= until => {
                        return if keyed.give_up(ticket) { Ok(()) } else { Err(Status::TIMEOUT) };
                    }
                    Some(until) => wait::wait_for_change(seen, until),
                    None => wait::wait_for_change(seen, None),
                }
            }
        };
        meet().err().unwrap_or(Status::SUCCESS)
    }
}
