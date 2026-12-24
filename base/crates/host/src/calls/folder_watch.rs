// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盯着一个文件夹（文档「ReadDirectoryChangesW」「FindFirstChangeNotificationW」）：NtNotifyChangeDirectoryFile
//! （取消它在 `socket.rs` 的 `cancel_requests`）。哪些改动要说在 [`base_nt::notify`]，怎么听 Mac 在 [`crate::watch`]。
//! 答什么照真 Windows 的答案（`tools/nt-answers/w_watch.h`，题目名写在规则旁边）。

use super::*;
use base_nt::file::{FILE_LIST_DIRECTORY, FILE_SYNCHRONOUS_IO_ALERT, FILE_SYNCHRONOUS_IO_NONALERT};
use base_nt::notify;
use base_nt::thread::Thread;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 文档「ZwNotifyChangeDirectoryFile」的 9 个参数：文件夹、事件、APC、APC 的参数、IO_STATUS_BLOCK、放在哪、多大、要哪几种、
    /// 看不看子文件夹里头。答 PENDING，变了再写；已经攒着的马上写，照样答 PENDING（Window/watch_between）
    pub(super) fn notify_change_directory(&self, a: &Arguments) -> Status {
        self.watch_folder(a).unwrap_or_else(|status| status)
    }

    fn watch_folder(&self, a: &Arguments) -> Result<Status, Status> {
        let (io_status_block, buffer, length) = (a.get(4), a.get(5), a.get(6) as u32);
        let (filter, subtree) = (a.get(7) as u32, a.get(8) as u8 != 0);
        let file = match self.handles.get(a.handle(0))? {
            Opened { object: Object::File(_), access } if access & FILE_LIST_DIRECTORY == 0 => {
                return Err(Status::ACCESS_DENIED);
            }
            Opened { object: Object::File(file), .. } => file,
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        };
        if filter == 0 || filter & !notify::VALID != 0 || !file.is_folder() {
            return Err(Status::INVALID_PARAMETER);
        }
        if !self.memory.can_write(io_status_block, 16)
            || length != 0 && buffer != 0 && !self.memory.can_write(buffer, length as usize)
        {
            return Err(Status::ACCESS_VIOLATION);
        }
        let event = match a.handle(1) {
            0 => None,
            handle => match self.handles.get(handle)?.object {
                Object::Event(event) => Some(event),
                _ => return Err(Status::OBJECT_TYPE_MISMATCH),
            },
        };
        let room = if buffer == 0 { 0 } else { length as usize };
        let Some(watch) = file.storage().watch(filter, subtree, room) else {
            self.not_done("NtNotifyChangeDirectoryFile", filter, Some("Mac 不让盯这个文件夹"));
            return Err(Status::INSUFFICIENT_RESOURCES);
        };
        // 同步打开的要等到变了才回来（Window/watch_sync）。借来的 kernelbase 的 FindFirstChangeNotificationW 是同步打开、不给地方、
        // 不给事件，指望马上答 PENDING 再等文件的句柄：这一种不等
        let synchronous = file.mode() & (FILE_SYNCHRONOUS_IO_ALERT | FILE_SYNCHRONOUS_IO_NONALERT) != 0
            && !(room == 0 && event.is_none());
        if let Some(event) = &event {
            event.reset();
        }
        if !synchronous {
            file.set_busy(true);
        }
        let (told, wait) = std::sync::mpsc::channel();
        let me = Thread::current();
        let apc = match (a.get(2), &me) {
            (0, _) | (_, None) => None,
            (function, Some(thread)) => {
                let arguments = [a.get(3), io_status_block, 0];
                Some((thread.clone(), base_nt::apc::Apc { function, arguments }))
            }
        };
        let request = crate::watch::Request {
            io_status_block,
            buffer,
            room,
            event,
            apc,
            value: a.get(3),
            completion: file.completion().clone(),
            file: Arc::downgrade(&file),
            thread: me.map_or(0, |thread| thread.id()),
            told: synchronous.then_some(told),
            waiting: crate::request::Waiting::new(),
        };
        if let Err(status) = watch.ask(request) {
            file.set_busy(false);
            return Err(status);
        }
        if synchronous {
            // 说的那头没了（不会：做完、取消、关掉都说）当取消
            return Ok(wait.recv().unwrap_or(Status::CANCELLED));
        }
        Ok(Status::PENDING)
    }
}
