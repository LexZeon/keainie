// SPDX-License-Identifier: LGPL-2.1-or-later
//! 登记项的监看、删值、改名（文档「RegNotifyChangeKeyValue」「ZwNotifyChangeKey」「ZwDeleteValueKey」「RegRenameKey」）。
//! 规矩在 [`base_nt::registry`]，答什么照真 Windows 的答案（`tools/nt-answers/w_async.h` 的 notify_、rename_key）。

use super::*;
use base_nt::registry::{OpenKey, KEY_NOTIFY, KEY_SET_VALUE};

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 键、事件、APC、它的参数、IO_STATUS_BLOCK、等什么、下面的也算吗、放变了什么的地方、多长、异步吗（文档「ZwNotifyChangeKey」）。
    /// 异步的马上回来、答 STATUS_PENDING，变了触发事件；不是的等到变了才回来，答 0（借来的 kernelbase 把别的
    /// 都当出错，文档「RegNotifyChangeKeyValue」：等到了答 ERROR_SUCCESS）。
    /// 只给事件的不去写 IO_STATUS_BLOCK：kernelbase 给的是它自己栈上的，那时早就没了
    pub(super) fn notify_change_key(&self, a: &Arguments) -> Status {
        let (filter, tree, later) = (a.u32(5), a.boolean(6), a.boolean(9));
        self.notify_key(a.handle(0), None, a.handle(1), [a.get(2), a.get(3), a.get(4)], filter, tree, later)
    }

    /// 比 [`Self::notify_change_key`] 在键后面多两个：再等几把键、它们的 OBJECT_ATTRIBUTES（文档「NtNotifyChangeMultipleKeys」：
    /// 只能是一把）。不多等的和 [`Self::notify_change_key`] 一样
    pub(super) fn notify_change_multiple_keys(&self, a: &Arguments) -> Status {
        let other = match a.get(1) as u32 {
            0 => None,
            1 => Some(a.get(2)),
            _ => return Status::INVALID_PARAMETER, // 真 Windows：keyapc.c 第 4 题
        };
        let (filter, tree, later) = (a.u32(7), a.boolean(8), a.boolean(11));
        self.notify_key(a.handle(0), other, a.handle(3), [a.get(4), a.get(5), a.get(6)], filter, tree, later)
    }

    /// `other` 是另一把一起等的键的 OBJECT_ATTRIBUTES 在哪
    #[allow(clippy::too_many_arguments)]
    fn notify_key(
        &self,
        key: Handle,
        other: Option<u64>,
        event: Handle,
        [function, context, block]: [u64; 3],
        filter: u32,
        tree: bool,
        later: bool,
    ) -> Status {
        let watch = || {
            // 文档「ZwNotifyChangeKey」：同步时忽略 APC。异步给了函数可以不给事件。
            let apc = if later && function != 0 {
                let me = base_nt::thread::Thread::current().ok_or(Status::UNSUCCESSFUL)?;
                let thread = Arc::downgrade(&me);
                let block = crate::request::program_block(block);
                if !self.memory.can_write(block, if base_nt::wow::is_on() { 8 } else { 16 }) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                // 真 Windows（keyapc.c）：状态块一开始就写成「还在等」，后来没登记成的也是；变了是 NOTIFY_ENUM_DIR，
                // 键的句柄关了是 NOTIFY_CLEANUP；调用的第三个参数是 0。这里只排队，回程序时才执行
                crate::request::put_block(block, Status::PENDING, 0);
                Some(registry::NotifyApc(Arc::new(move |status| {
                    if let Some(me) = thread.upgrade().filter(|me| me.exit_code().is_none()) {
                        let status = if status == Status::SUCCESS { Status::NOTIFY_ENUM_DIR } else { status };
                        crate::request::put_block(block, status, 0);
                        me.apcs().push(base_nt::apc::Apc { function, arguments: [context, block, 0] });
                    }
                })))
            } else {
                None
            };
            // 变了没有办法知道的（没给事件、也不等着）：C000000D（Window/notify_bad 的 no_event）
            if later && event == 0 && apc.is_none() {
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
                    // 文档「NtNotifyChangeMultipleKeys」：不能在同一配置单元（keyapc.c 第 0 题）
                    if watched.key().same_hive(&key) {
                        return Err(Status::INVALID_PARAMETER);
                    }
                    Some(Arc::new(OpenKey::below(key, KEY_NOTIFY, name.high)))
                }
            };
            // 等着的不看程序给的事件（文档「RegNotifyChangeKeyValue」的 hEvent）
            let event = if later && event != 0 {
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
            crate::proxy::watch(watched.key(), &self.registry, self.token.user());
            watched.notify(other, owner, filter, tree, event.clone(), apc)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};

    /// probe.c 的 too_small、header_only 和 q_regenum.h 的 full_short、full_header_only。
    /// 逐字节加长缓冲区，连没写的部分一起对照改前的交付规则（ADR 0198、0200）。
    #[test]
    fn value_buffers_keep_the_full_length() -> Result<(), Status> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let path: Vec<_> = r"\Registry\Machine\Software\Sizes".encode_utf16().collect();
        let key = calls.registry.create(None, &path, &[], 0, registry::REG_OPTION_VOLATILE)?.0;
        let access = registry::KEY_QUERY_VALUE;
        let handle = calls.handles.insert(Object::Key(Arc::new(OpenKey::new(key.clone(), access))), access);
        let name = [97u16, 98, 99];
        let text = [6 | (6 << 16), name.as_ptr() as u64];
        for data in [&[][..], &[1, 2, 3, 4, 5]] {
            key.set_value(&name, 3, data)?;
            for class in 0..=2 {
                let full = key.query_value(&name, class)?;
                for len in 0..=full.bytes.len() + 1 {
                    let (status, written) = if len < full.fixed {
                        (Status::BUFFER_TOO_SMALL, 0)
                    } else if len < full.bytes.len() {
                        (Status::BUFFER_OVERFLOW, full.fixed)
                    } else {
                        (Status::SUCCESS, full.bytes.len())
                    };
                    for list in [false, true] {
                        let mut need = u32::MAX;
                        let mut buf = [0x99u8; 48];
                        let which = if list { 0 } else { text.as_ptr() as u64 };
                        let args = [
                            handle as u64,
                            which,
                            class as u64,
                            buf.as_mut_ptr() as u64,
                            len as u64,
                            &mut need as *mut _ as u64,
                        ];
                        let a = Arguments::over(&args);
                        let got = if list { calls.enumerate_value_key(&a) } else { calls.query_value_key(&a) };
                        assert_eq!((got, need as usize), (status, full.bytes.len()), "{list} {class} {len}");
                        assert_eq!(buf[..written], full.bytes[..written]);
                        assert!(buf[written..].iter().all(|&b| b == 0x99));
                    }
                }
            }
        }
        Ok(())
    }

    /// regshare.c 的 rename、back 和 wowmark.c 的 classes_none_low。把换名或删除排在
    /// 算好 32 位路径之后、查树之前。旧名下放齐中间各层，不能靠缺父目录挡住误写。
    #[test]
    fn redirected_child_follows_the_original_parent() -> Result<(), Status> {
        let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let path = wide(r"\REGISTRY\MACHINE\SOFTWARE\Classes");
        for remove in [false, true] {
            let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
            let tree = &calls.registry;
            let parent = tree.create(None, &path, &[], 0, 0)?.0;
            let handle = calls.handles.insert(Object::Key(Arc::new(OpenKey::new(parent.clone(), 0))), KEY_NOTIFY);
            let child = wide("CLSID");
            let len = (child.len() * 2) as u64;
            let name = [len | len << 16, child.as_ptr() as u64];
            let attrs = [48, handle as u64, name.as_ptr() as u64, 0x40, 0, 0];
            let pending = calls.key_name(attrs.as_ptr() as u64, registry::view::KEY_WOW64_32KEY)?;
            let node = wide("WOW6432Node");
            if remove {
                tree.delete(&parent)?;
            } else {
                tree.create(Some(&parent), &node, &[], 0, 0)?;
                tree.rename(&parent, &wide("改名后"))?;
            }
            let fresh = tree.create(None, &path, &[], 0, 0)?.0;
            let other = tree.create(Some(&fresh), &node, &[], 0, 0)?.0;
            let created = tree.create(pending.start.as_ref(), &pending.text, &[], pending.flags, 0);
            assert!(matches!(tree.open(Some(&other), &child, 0), Err(Status::OBJECT_NAME_NOT_FOUND)));
            if remove {
                assert!(matches!(created, Err(Status::KEY_DELETED)));
            } else {
                let intended = tree.open(Some(&parent), &wide(r"WOW6432Node\CLSID"), 0)?;
                assert!(Arc::ptr_eq(&intended, &created?.0));
            }
        }
        Ok(())
    }

    /// wowmark.c 的 64 位卷：同时拿着同一把根键的三次打开，轮流往下找，再在找到的那一边建键。
    /// 用户的 CLSID 只在 64 位那边有，选了另一边就该找不到，不能退回去。
    #[test]
    fn shared_parent_keeps_the_selected_view() -> Result<(), Status> {
        check_parent_views(|_, handle| Ok(handle))
    }

    /// 文档「DuplicateHandle」说两份句柄指同一对象。把 wowmark.c 的父键传给另一棵树，
    /// 关掉原句柄，再把副本传回来。照同一份答案查子键，验新键只写到了选中的一边。
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn copied_parent_keeps_the_selected_view() -> Result<(), Status> {
        use crate::peer::key_tests::transfer;
        let other = Registry::new("S-1");
        check_parent_views(|calls, handle| {
            let source = registry::open_key_of(&calls.handles, handle, registry::KEY_READ)?;
            let (there, _) = other.create(None, &source.key().path(), &[], 0, 0)?;
            let copy = transfer(source.clone(), &other)?;
            assert!(Arc::ptr_eq(copy.key(), &there));
            assert_eq!(copy.view_flags(), source.view_flags());
            assert_eq!(copy.query_key(7)?.bytes, source.query_key(7)?.bytes);
            assert_eq!(calls.handles.close(handle), Status::SUCCESS);
            let back = transfer(copy, &calls.registry)?;
            assert!(Arc::ptr_eq(back.key(), source.key()));
            assert_eq!(back.tags(), source.tags());
            Ok(calls.handles.insert(Object::Key(back), registry::KEY_READ))
        })
    }

    fn check_parent_views(
        transfer: impl Fn(&Calls<TestHost, Alone>, Handle) -> Result<Handle, Status>,
    ) -> Result<(), Status> {
        use registry::view::{KEY_WOW64_32KEY as LOW, KEY_WOW64_64KEY as HIGH};
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let machine = r"\REGISTRY\MACHINE";
        let classes = r"\REGISTRY\MACHINE\SOFTWARE\Classes";
        let own = r"\REGISTRY\USER\S-1_Classes";
        for path in [
            r"\REGISTRY\MACHINE\SOFTWARE\Microsoft",
            r"\REGISTRY\MACHINE\SOFTWARE\Wow6432Node",
            r"\REGISTRY\MACHINE\SOFTWARE\Wow6432Node\Microsoft",
            classes,
            r"\REGISTRY\MACHINE\SOFTWARE\Classes\CLSID",
            r"\REGISTRY\MACHINE\SOFTWARE\Classes\WOW6432Node",
            r"\REGISTRY\MACHINE\SOFTWARE\Classes\WOW6432Node\CLSID",
            own,
            r"\REGISTRY\USER\S-1_Classes\CLSID",
        ] {
            calls.registry.create(None, &wide(path), &[], 0, 0)?;
        }
        let get = |root: Handle, path: &str, view: u32, create: bool| {
            let text = wide(path);
            let len = (text.len() * 2) as u64;
            let name = [len | len << 16, text.as_ptr() as u64];
            let object = [48, root as u64, name.as_ptr() as u64, 0x40, 0, 0];
            let mut handle: Handle = 0;
            let args =
                [&raw mut handle as u64, (registry::KEY_ALL_ACCESS | view) as u64, object.as_ptr() as u64, 0, 0, 0, 0];
            let args = Arguments::over(&args);
            let status = if create { calls.create_key(&args) } else { calls.open_key(&args) };
            if status == Status::SUCCESS {
                Ok(handle)
            } else {
                Err(status)
            }
        };
        let answers = include_str!("../../../../../tools/nt-answers/wowmark/windows-2025.tsv");
        let check = |id: &str, h: Handle| -> Result<(), Status> {
            let path = String::from_utf16_lossy(&calls.key_at(h, 0)?.path()).replace("S-1_", "*_");
            let line = format!("Mark/{id}\t0 {path}");
            assert!(answers.lines().any(|s| s == line), "{line}");
            Ok(())
        };
        for (id, root, child) in
            [("classes", classes, "CLSID"), ("root", machine, r"SOFTWARE\Microsoft"), ("own_classes", own, "CLSID")]
        {
            let parent = |view| transfer(&calls, get(0, root, view, false)?);
            let low = parent(LOW)?;
            let plain = parent(0)?;
            let high = parent(HIGH)?;
            check(&format!("{id}_low_high"), get(low, child, HIGH, false)?)?;
            check(&format!("{id}_none_none"), get(plain, child, 0, false)?)?;
            check(&format!("{id}_high_none"), get(high, child, 0, false)?)?;
            let next = get(low, child, 0, false);
            if root == own {
                assert_eq!(next, Err(Status::OBJECT_NAME_NOT_FOUND));
                continue;
            }
            let next = next?;
            check(&format!("{id}_low_none"), next)?;
            check(&format!("{id}_high_low"), get(high, child, LOW, false)?)?;
            let made = get(next, "Child", 0, true)?;
            let low_child = get(low, child, LOW, false)?;
            let reopened = get(low_child, "Child", 0, false)?;
            assert!(Arc::ptr_eq(&calls.key_at(made, 0)?, &calls.key_at(reopened, 0)?));
            let other = get(plain, child, 0, false)?;
            assert_eq!(get(other, "Child", 0, false), Err(Status::OBJECT_NAME_NOT_FOUND));
        }
        Ok(())
    }

    /// Server 2025 reboot.c「删」、w_async.h 的 notify_，ADR 0318、0321。
    /// 盘符记不下，调用者要收到失败，等着看值的也不能醒。恢复后写同一笔才通知。
    #[test]
    #[ignore = "要把 KEAINIE_BASE_HOME 指到尚未建立的临时目录，单独跑"]
    fn failed_drive_record_does_not_notify() -> std::io::Result<()> {
        let home = std::env::var_os("KEAINIE_BASE_HOME").map(std::path::PathBuf::from);
        let home = home.filter(|path| path.is_absolute()).ok_or(std::io::ErrorKind::InvalidInput)?;
        // 只用本题新建的家，事件也可能在里面建进程共享表，最后一起清掉。
        std::fs::create_dir(&home)?;
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let mut key = calls.registry.open(None, &wide(r"\Registry\Machine\System"), 0).unwrap();
        for part in ["CurrentControlSet", "Control", "Session Manager"] {
            key = calls.registry.create(Some(&key), &wide(part), &[], 0, 0).unwrap().0;
        }
        let access = KEY_NOTIFY | KEY_SET_VALUE;
        let handle = calls.handles.insert(Object::Key(Arc::new(OpenKey::new(key.clone(), access))), access);
        let event = Arc::new(base_nt::Event::new(true, false));
        let signal = calls.handles.insert(Object::Event(event.clone()), base_nt::EVENT_ALL_ACCESS);
        let watch = [handle as u64, signal as u64, 0, 0, 0, 4, 0, 0, 0, 1];
        assert_eq!(calls.notify_change_key(&Arguments::over(&watch)), Status::PENDING);
        let name = wide(base_nt::reboot::LIST);
        let len = (2 * name.len()) as u64;
        let text = [len | len << 16, name.as_ptr() as u64];
        let list = wide("\\??\\Q:\\doc\0\0\0");
        let args = [handle as u64, text.as_ptr() as u64, 0, 7, list.as_ptr() as u64, (2 * list.len()) as u64];
        let write = || calls.set_value_key(&Arguments::over(&args));
        let path = home.join("reboot.drives");
        std::fs::create_dir(&path)?;
        assert_eq!(write(), Status::REGISTRY_IO_FAILED);
        assert_eq!(key.value(&name), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert!(!event.take());
        std::fs::remove_dir(&path)?;
        assert_eq!(write(), Status::SUCCESS);
        assert!(event.take());
        assert_eq!(key.value(&name).unwrap(), (7, list.into_iter().flat_map(u16::to_le_bytes).collect()));
        std::fs::remove_dir_all(home)
    }

    /// 文档「NtNotifyChangeMultipleKeys」和 keyapc.c：两把键跨配置单元，先改从键只排一份。
    #[test]
    fn multiple_keys_share_a_single_completion() -> Result<(), Status> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let me = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = me.enter();
        let master = calls.registry.open(None, &r"\Registry\Machine\Software".encode_utf16().collect::<Vec<_>>(), 0)?;
        let slave: Vec<u16> = r"\Registry\Machine\System".encode_utf16().collect();
        let other = calls.registry.open(None, &slave, 0)?;
        let handle = calls.handles.insert(Object::Key(Arc::new(OpenKey::new(master.clone(), KEY_NOTIFY))), KEY_NOTIFY);
        let len = (slave.len() * 2) as u64;
        let name = [len | (len << 16), slave.as_ptr() as u64];
        let object = [48, 0, name.as_ptr() as u64, 0x40, 0, 0];
        let mut block = [u64::MAX; 2];
        let at = block.as_mut_ptr() as u64;
        let args = [handle as u64, 1, object.as_ptr() as u64, 0, 17, 22, at, 4, 0, 0, 0, 1];
        assert_eq!(calls.notify_change_multiple_keys(&Arguments::over(&args)), Status::PENDING);
        other.set_value(&[118], 4, &42u32.to_le_bytes())?;
        assert_eq!(me.apcs().pop(), Some(base_nt::apc::Apc { function: 17, arguments: [22, at, 0] }));
        master.set_value(&[118], 4, &42u32.to_le_bytes())?;
        assert!(me.apcs().is_empty());
        Ok(())
    }

    /// keyapc.c：不给事件也能排给登记线程，完成后状态块和两个参数都在。
    #[test]
    fn registry_change_queues_the_call_on_the_registering_thread() -> Result<(), Status> {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        let me = Arc::new(base_nt::thread::Thread::new(0));
        let _entered = me.enter();
        let open = |path: &str| calls.registry.open(None, &path.encode_utf16().collect::<Vec<_>>(), 0);
        let key = open(r"\Registry\Machine\Software")?;
        let side = calls.registry.create(Some(&key), &[120], &[], 0, 0)?.0;
        assert!(key.same_hive(&side));
        let system = open(r"\Registry\Machine\System")?;
        assert!(!key.same_hive(&system));
        let handle = calls.handles.insert(Object::Key(Arc::new(OpenKey::new(key.clone(), KEY_NOTIFY))), KEY_NOTIFY);
        let mut block = [u64::MAX; 2];
        let at = block.as_mut_ptr() as u64;
        let args = [handle as u64, 0, 17, 22, at, 4, 1, 0, 0, 1];
        assert_eq!(calls.notify_change_key(&Arguments::over(&args)), Status::PENDING);
        assert!(me.apcs().is_empty());
        side.set_value(&[118], 4, &42u32.to_le_bytes())?;
        assert_eq!(me.apcs().pop(), Some(base_nt::apc::Apc { function: 17, arguments: [22, at, 0] }));
        assert_eq!((block[0] as u32, block[1]), (Status::NOTIFY_ENUM_DIR.0, 0));
        assert!(me.apcs().is_empty());
        Ok(())
    }
}
