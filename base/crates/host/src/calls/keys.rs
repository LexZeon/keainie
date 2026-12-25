// SPDX-License-Identifier: LGPL-2.1-or-later
//! 登记项的监看、删值、改名（文档「RegNotifyChangeKeyValue」「ZwNotifyChangeKey」「ZwDeleteValueKey」「RegRenameKey」）。
//! 规矩在 [`base_nt::registry`]，答什么照真 Windows 的答案（`tools/nt-answers/w_async.h` 的 notify_、rename_key）。

use super::*;
use base_nt::registry::{OpenKey, KEY_NOTIFY, KEY_SET_VALUE};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 键、事件、APC、它的参数、IO_STATUS_BLOCK、等什么、下面的也算吗、放变了什么的地方、多长、异步吗（文档「ZwNotifyChangeKey」）。
    /// 异步的马上回来、答 STATUS_PENDING，变了触发事件；不是的等到变了才回来，答 0（借来的 kernelbase 把别的
    /// 都当出错，文档「RegNotifyChangeKeyValue」：等到了答 ERROR_SUCCESS）。
    /// 异步的不去写 IO_STATUS_BLOCK：kernelbase 给的是它自己栈上的，那时早就没了
    pub(super) fn notify_change_key(&self, a: &Arguments) -> Status {
        let [filter, tree, later] = [a.get(5), a.get(6), a.get(9)];
        self.notify_key(a.handle(0), None, a.handle(1), a.get(2), filter as u32, tree as u8 != 0, later as u8 != 0)
    }

    /// 比 [`Self::notify_change_key`] 在键后面多两个：再等几把键、它们的 OBJECT_ATTRIBUTES（文档「NtNotifyChangeMultipleKeys」：
    /// 只能是一把）。不多等的和 [`Self::notify_change_key`] 一样
    pub(super) fn notify_change_multiple_keys(&self, a: &Arguments) -> Status {
        let other = match a.get(1) as u32 {
            0 => None,
            1 => Some(a.get(2)),
            _ => return Status::NOT_IMPLEMENTED,
        };
        let [filter, tree, later] = [a.get(7), a.get(8), a.get(11)];
        self.notify_key(a.handle(0), other, a.handle(3), a.get(4), filter as u32, tree as u8 != 0, later as u8 != 0)
    }

    /// `other` 是另一把一起等的键的 OBJECT_ATTRIBUTES 在哪
    #[allow(clippy::too_many_arguments)]
    fn notify_key(
        &self,
        key: Handle,
        other: Option<u64>,
        event: Handle,
        apc: u64,
        filter: u32,
        tree: bool,
        later: bool,
    ) -> Status {
        let watch = || {
            // 变了排一个调用给自己的还没做
            if apc != 0 {
                return Err(Status::NOT_IMPLEMENTED);
            }
            // 变了没有办法知道的（没给事件、也不等着）：C000000D（Window/notify_bad 的 no_event）
            if later && event == 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            // 别的进程改的也要听到：先听着，再追上现在，再开始等
            self.registry.listen();
            self.registry.fresh();
            let watched = registry::open_key_of(&self.handles, key, KEY_NOTIFY)?;
            let other = match other {
                None => None,
                Some(at) => {
                    let name = self.key_name(at, KEY_NOTIFY)?;
                    let key = self.registry.open(name.start.as_ref(), &name.text, name.flags)?;
                    Some(Arc::new(OpenKey::below(key, KEY_NOTIFY, name.high)))
                }
            };
            // 等着的不看程序给的事件（文档「RegNotifyChangeKeyValue」的 hEvent）
            let event = if later {
                wait::event_to_set(&self.handles, event)?
            } else {
                Arc::new(base_nt::Event::new(false, false))
            };
            // 文档「RegNotifyChangeKeyValue」：没说跟线程没关系的，登记它的线程结束了也算响
            let mine = later && filter & registry::REG_NOTIFY_THREAD_AGNOSTIC == 0;
            let me = mine.then(base_nt::thread::Thread::current).flatten();
            let owner = me.as_ref().map(|me| me.id());
            // 先记上哪几把：这条线程结束时要去响的
            if let Some(me) = &me {
                me.watches(watched.key());
                other.iter().for_each(|other| me.watches(other.key()));
            }
            match other {
                None => watched.watch(owner, filter, tree, event.clone())?,
                Some(other) => watched.watch_both(other, owner, filter, tree, event.clone())?,
            }
            // 刚才别的线程把句柄关了：`watched` 是最后一个，出去就丢，那时响。等着以前一定要丢掉它
            Ok(event)
        };
        let event = match watch() {
            Ok(event) => event,
            Err(status) => return status,
        };
        if later {
            return Status::PENDING;
        }
        loop {
            let seen = wait::generation();
            if event.is_set() {
                return Status::SUCCESS;
            }
            wait::wait_for_change_on(seen, None, &[wait::key_of(&*event)]);
        }
    }

    /// 键、值的名字（文档「ZwDeleteValueKey」）：要 KEY_SET_VALUE
    pub(super) fn delete_value_key(&self, a: &Arguments) -> Status {
        let delete = || {
            let key = self.key_at(a.handle(0), KEY_SET_VALUE)?;
            self.registry.delete_value(&key, &self.unicode_string(a.get(1))?)
        };
        delete().err().unwrap_or(Status::SUCCESS)
    }

    /// 键、新名字（文档「RegRenameKey」：键要用 KEY_WRITE 打开）
    pub(super) fn rename_key(&self, a: &Arguments) -> Status {
        let rename = || {
            let key = self.key_at(a.handle(0), registry::KEY_WRITE)?;
            self.registry.rename(&key, &self.unicode_string(a.get(1))?)
        };
        rename().err().unwrap_or(Status::SUCCESS)
    }
}
