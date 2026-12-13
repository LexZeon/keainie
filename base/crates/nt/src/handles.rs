// SPDX-License-Identifier: LGPL-2.1-or-later
//! 句柄表：程序手里的一个号码对应哪个对象、准它做什么。整张表在本进程里，查一次不用问别人。

use crate::Status;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 程序手里的句柄值。64 位程序里是 8 字节，负数是伪句柄。
pub type Handle = i64;

/// 伪句柄：当前进程、当前线程（文档「GetCurrentProcess」「GetCurrentThread」）。
pub const CURRENT_PROCESS: Handle = -1;
pub const CURRENT_THREAD: Handle = -2;

/// 查到的东西：对象，和打开时准许的操作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened<T> {
    pub object: T,
    pub access: u32,
}

/// 有名字的对象（[`crate::names`]），它的每个句柄都拿着同一个：最后一个句柄关了，这个就没了，名字也就找不到了。
/// 视图拿着对象本身，不拿这个：视图还映射着、句柄都关了，名字照样没了（NtOpenSection/named_while_mapped）。
#[derive(Debug, Default)]
pub struct NameHold(());

struct Entry<T> {
    opened: Opened<T>,
    protected: bool,
    /// 有名字的对象才有。只拿着、复制句柄时跟着走，不读
    name: Option<Arc<NameHold>>,
}

struct Slots<T> {
    entries: Vec<Option<Entry<T>>>,
    free: Vec<usize>,
}

pub struct Handles<T> {
    slots: Mutex<Slots<T>>,
}

impl<T> Default for Handles<T> {
    fn default() -> Self {
        Handles { slots: Mutex::new(Slots { entries: Vec::new(), free: Vec::new() }) }
    }
}

/// 句柄值总是 4 的倍数，低两位不看，程序可以拿来做记号（NtClose/low_bits）。0 不是句柄（NtClose/null）。
fn index(handle: Handle) -> Option<usize> {
    usize::try_from(handle >> 2).ok()?.checked_sub(1)
}

impl<T: Clone> Handles<T> {
    // 持锁时只挪动表里的数据，不调用对象的代码，所以上一个持锁的线程即使崩了，表也是完整的
    fn lock(&self) -> MutexGuard<'_, Slots<T>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn insert(&self, object: T, access: u32) -> Handle {
        self.insert_named(object, access, None)
    }

    /// 同上，有名字的对象带上它的 [`NameHold`]。
    pub fn insert_named(&self, object: T, access: u32, name: Option<Arc<NameHold>>) -> Handle {
        let mut slots = self.lock();
        Self::put(&mut slots, Entry { opened: Opened { object, access }, protected: false, name })
    }

    fn put(slots: &mut Slots<T>, entry: Entry<T>) -> Handle {
        let entry = Some(entry);
        let index = match slots.free.pop() {
            Some(index) => {
                slots.entries[index] = entry;
                index
            }
            None => {
                slots.entries.push(entry);
                slots.entries.len() - 1
            }
        };
        (index as Handle + 1) << 2
    }

    /// `NtDuplicateObject` 在这个进程里（ADR 0171）：再开一个句柄指着同一个对象，名字跟着走，最后一个句柄关了名字才没。
    /// `access` 从对象和源句柄的权限算出新句柄的权限。`same_attributes` 时关不掉的新句柄也关不掉
    /// （NtDuplicateObject/protected_same_attributes），不然关得掉（/protected_plain）。
    /// `close_source` 时先关源句柄，新句柄就落在它空出来的号码上（/close_source 的新句柄和源句柄一样）；
    /// 源句柄关不掉时不关，复制照样成功（/protected_close_source）。
    pub fn duplicate(
        &self,
        handle: Handle,
        access: impl FnOnce(&T, u32) -> u32,
        same_attributes: bool,
        close_source: bool,
    ) -> Result<Handle, Status> {
        let mut slots = self.lock();
        let i = index(handle).ok_or(Status::INVALID_HANDLE)?;
        let source = slots.entries.get(i).and_then(Option::as_ref).ok_or(Status::INVALID_HANDLE)?;
        let object = source.opened.object.clone();
        let access = access(&object, source.opened.access);
        let entry = Entry {
            opened: Opened { object, access },
            protected: same_attributes && source.protected,
            name: source.name.clone(),
        };
        let closed = if close_source && !source.protected {
            slots.free.push(i);
            slots.entries[i].take()
        } else {
            None
        };
        let new = Self::put(&mut slots, entry);
        drop(slots);
        // 和 close 一样，放开锁以后才丢掉对象
        drop(closed);
        Ok(new)
    }

    /// 查一个真句柄。伪句柄（-1 到 -6）指什么，由用到它的调用自己决定，这里一律算无效。
    pub fn get(&self, handle: Handle) -> Result<Opened<T>, Status> {
        let slots = self.lock();
        let entry = index(handle).and_then(|i| slots.entries.get(i)?.as_ref());
        entry.map(|e| e.opened.clone()).ok_or(Status::INVALID_HANDLE)
    }

    /// 文档「SetHandleInformation」的 HANDLE_FLAG_PROTECT_FROM_CLOSE：保护以后关不掉。
    pub fn protect_from_close(&self, handle: Handle, protected: bool) -> Result<(), Status> {
        let mut slots = self.lock();
        let entry = index(handle).and_then(|i| slots.entries.get_mut(i)?.as_mut());
        entry.ok_or(Status::INVALID_HANDLE)?.protected = protected;
        Ok(())
    }

    /// `NtClose`。文档「NtClose function (winternl.h)」。
    ///
    /// -1、-2 是当前进程和线程，-4、-5、-6 是当前令牌（文档「GetCurrentProcessToken」等），关它们什么都不做、算成功；
    /// -3 没有文档，真 Windows 也算成功（NtClose/minus_3）。
    pub fn close(&self, handle: Handle) -> Status {
        if (-6..=-1).contains(&handle) {
            return Status::SUCCESS;
        }
        let closed = {
            let mut slots = self.lock();
            let Some(i) = index(handle) else { return Status::INVALID_HANDLE };
            let Some(slot) = slots.entries.get_mut(i) else { return Status::INVALID_HANDLE };
            match slot {
                None => return Status::INVALID_HANDLE,
                Some(entry) if entry.protected => return Status::HANDLE_NOT_CLOSABLE,
                Some(_) => {}
            }
            let closed = slot.take();
            slots.free.push(i);
            closed
        };
        // 放开锁以后才丢掉对象：关文件可能要等磁盘，不能让别的线程跟着等
        drop(closed);
        Status::SUCCESS
    }
}
