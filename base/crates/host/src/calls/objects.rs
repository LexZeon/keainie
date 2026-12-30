// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序自己建的对象目录、符号链接，有名字的完成端口，预留（规矩在 [`base_nt::names`]、[`base_nt::link`]、[`base_nt::completion`]、
//! [`base_nt::reserve`]）。
//!
//! 依据：文档「Kernel object namespaces」「Object Directories」「ZwCreateDirectoryObject function」「ZwMakeTemporaryObject function」
//! 「I/O Completion Ports」，和 tools/nt-answers/q_dirs.h 的题（题目名写在规则旁边）。没有公开文档的参数照 Wine 的 winternl.h（LGPL，只取接口）。

use super::*;
use base_nt::link::Link;
use base_nt::names::{Directory, OBJ_PERMANENT};
use base_nt::reserve::{self, InUse, Reserve, RESERVE_ALL_ACCESS, RESERVE_USE};
use base_nt::security::Given;

/// 文档「Standard Access Rights」
const DELETE: u32 = 0x1_0000;
/// NtQueryIoCompletion 的第 0 类：里头有几个包，4 个字节
const PACKETS_WAITING: u32 = 0;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 建对象都有的那几步：句柄放在 `out`、要 `access`、OBJECT_ATTRIBUTES 在 `attributes`（0 是没给）。
    /// 名字长度是 0 的当没有名字，给没给目录都一样（NtCreateDirectoryObject/empty_name、NtCreateSymbolicLinkObject/no_name、/empty_name）。
    /// 一点权限都不要也建得出来，句柄什么都做不了（/access_0）
    pub(super) fn put_new(&self, out: u64, access: u32, attributes: u64, object: Object<H>) -> Result<Status, Status> {
        let given = if attributes == 0 { None } else { Some(Name::read(&self.memory, attributes)?) };
        let flags = given.as_ref().map_or(0, |name| name.flags);
        if flags & OBJ_PERMANENT != 0 {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        if !self.memory.can_write(out, 8) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let object = object.secure(Given::of_attributes(&self.memory, attributes)?);
        let name = given.filter(Self::has_name);
        let (handle, status) = self.insert_new(name, object, access, HandleFlags::from_attributes(flags))?;
        self.memory.write(out, &handle.to_ne_bytes());
        Ok(status)
    }

    /// 句柄放在哪、权限、OBJECT_ATTRIBUTES
    pub(super) fn create_directory(&self, a: &Arguments) -> Status {
        let directory = Object::Directory(Arc::new(Directory::made()));
        self.put_new(a.get(0), a.get(1) as u32, a.get(2), directory).unwrap_or_else(|status| status)
    }

    /// 句柄放在哪、权限、OBJECT_ATTRIBUTES（一定要给，NtCreateSymbolicLinkObject/unnamed 是 C0000005）、目标的 UNICODE_STRING。
    /// 盘符那个目录里永久的是借来的 kernelbase 的 DefineDosDevice 在加盘符。真 Windows 上 DefineDosDevice 加得上，程序直接这样建答 C0000061：
    /// 加盘符还没做，说一声，照程序直接建的答
    pub(super) fn create_symbolic_link(&self, a: &Arguments) -> Status {
        let create = || {
            if a.get(2) == 0 {
                return Err(Status::ACCESS_VIOLATION);
            }
            let link = Link::to(base_nt::link::target_given(&self.memory, a.get(3))?);
            let name = Name::read(&self.memory, a.get(2))?;
            if name.flags & OBJ_PERMANENT != 0 && Self::among_drives(&name) {
                self.not_done("NtCreateSymbolicLinkObject", 0, Some("DefineDosDevice 加盘符"));
            }
            self.put_new(a.get(0), a.get(1) as u32, a.get(2), Object::Link(Arc::new(link)))
        };
        create().unwrap_or_else(|status| status)
    }

    /// 名字写在盘符那个目录里（文档「MS-DOS Device Names」：`\DosDevices`、`\??`）
    fn among_drives(name: &Name) -> bool {
        let text = String::from_utf16_lossy(name.text.as_deref().unwrap_or_default()).to_ascii_uppercase();
        name.root == 0 && ["\\DOSDEVICES\\", "\\??\\", "\\GLOBAL??\\"].iter().any(|start| text.starts_with(start))
    }

    /// NtCreateIoCompletion 的 4 个参数：句柄放在哪、权限、OBJECT_ATTRIBUTES、同时跑几个线程（不管，v5-22）。
    /// 有名字的只有这个进程按名字找得到（别的进程的包放不进来），会说一声；名字写全的、相对一个目录句柄的都一样
    pub(super) fn create_io_completion(&self, a: &Arguments) -> Status {
        let port = Object::Completion(Arc::default());
        let made = self.put_new(a.get(0), a.get(1) as u32, a.get(2), port);
        let named = || a.get(2) != 0 && Name::read(&self.memory, a.get(2)).is_ok_and(|name| Self::has_name(&name));
        if made.is_ok() && named() {
            self.not_done("NtCreateIoCompletion", 0, Some("别的进程按名字打开这个端口，它只在这个进程里"));
        }
        made.unwrap_or_else(|status| status)
    }

    /// 和打开事件一样（NtOpenIoCompletion/*）
    pub(super) fn open_io_completion(&self, a: &Arguments) -> Status {
        self.open_named(a, Kind::Completion, a.get(1) as u32)
    }

    /// 端口、第几类、放在哪、多长、实际多长（可以不要）。先看类，再看长度，再看句柄（NtQueryIoCompletion/class_1_short、/bad_handle_short）
    pub(super) fn query_io_completion(&self, a: &Arguments) -> Status {
        let query = || {
            if a.get(1) as u32 != PACKETS_WAITING {
                return Err(Status::INVALID_INFO_CLASS);
            }
            if a.get(3) as u32 != 4 {
                return Err(Status::INFO_LENGTH_MISMATCH);
            }
            if !self.memory.can_write(a.get(2), 4) || a.get(4) != 0 && !self.memory.can_write(a.get(4), 4) {
                return Err(Status::ACCESS_VIOLATION);
            }
            let port = self.port(a.handle(0), completion::IO_COMPLETION_QUERY_STATE)?;
            let waiting = u32::try_from(port.len()).unwrap_or(u32::MAX);
            self.memory.write(a.get(2), &waiting.to_le_bytes());
            if a.get(4) != 0 {
                self.memory.write(a.get(4), &4u32.to_le_bytes());
            }
            Ok(Status::SUCCESS)
        };
        query().unwrap_or_else(|status| status)
    }

    /// 端口、预留、键、值、状态、Information：和 NtSetIoCompletion 一样放一个包，装在预留里
    pub(super) fn set_io_completion_ex(&self, a: &Arguments) -> Status {
        let post = || {
            let port = self.port(a.handle(0), completion::IO_COMPLETION_MODIFY_STATE)?;
            let reserve = self.claim(a.handle(1), reserve::Kind::Packet)?;
            let (key, value, information) = (a.get(2), a.get(3), a.get(5));
            port.post_with(Packet { key, value, status: Status(a.get(4) as u32), information }, Some(reserve));
            Ok(Status::SUCCESS)
        };
        post().unwrap_or_else(|status| status)
    }

    /// 句柄放在哪、OBJECT_ATTRIBUTES、哪一种。不能有名字（NtAllocateReserveObject/named）
    pub(super) fn allocate_reserve(&self, a: &Arguments) -> Status {
        let create = || {
            if a.get(1) != 0 && Self::has_name(&Name::read(&self.memory, a.get(1))?) {
                return Err(Status::OBJECT_NAME_INVALID);
            }
            let reserve = Object::Reserve(Arc::new(Reserve::new(reserve::Kind::from_number(a.get(2) as u32)?)));
            self.put_new(a.get(0), RESERVE_ALL_ACCESS, a.get(1), reserve)
        };
        create().unwrap_or_else(|status| status)
    }

    /// 拿 `handle` 这个预留装一样 `kind` 的（[`Reserve::claim`]）。没给的也是坏句柄（NtSetIoCompletionEx/no_reserve）
    pub(super) fn claim(&self, handle: Handle, kind: reserve::Kind) -> Result<InUse, Status> {
        match self.handles.get(handle)? {
            Opened { object: Object::Reserve(_), access } if access & RESERVE_USE == 0 => Err(Status::ACCESS_DENIED),
            Opened { object: Object::Reserve(reserve), .. } => reserve.claim(kind),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    /// 句柄放在哪、权限、OBJECT_ATTRIBUTES（文档「NtCreateWaitCompletionPacket」）
    pub(super) fn create_wait_packet(&self, a: &Arguments) -> Status {
        let packet = Object::WaitPacket(Arc::default());
        self.put_new(a.get(0), a.get(1) as u32, a.get(2), packet).unwrap_or_else(|status| status)
    }

    fn wait_packet(&self, handle: Handle) -> Result<Arc<wait::WaitPacket>, Status> {
        match self.handles.get(handle)? {
            Opened { object: Object::WaitPacket(_), access } if access & wait::WAIT_PACKET_USE == 0 => {
                Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::WaitPacket(packet), .. } => Ok(packet),
            _ => Err(Status::OBJECT_TYPE_MISMATCH),
        }
    }

    /// 包、端口、等什么、键、值、状态、Information、放是不是已经触发着的地方（BOOLEAN，可以不给；文档「NtAssociateWaitCompletionPacket」）。
    /// 照参数的次序查句柄（twenty/waitpacket2.c 的 `order …`）；最后那个地方写不了也照样算成（`bad-sig`）
    pub(super) fn associate_wait_packet(&self, a: &Arguments) -> Status {
        let associate = || {
            let packet = self.wait_packet(a.handle(0))?;
            let port = self.port(a.handle(1), completion::IO_COMPLETION_MODIFY_STATE)?;
            let (key, value, information) = (a.get(3), a.get(4), a.get(6));
            let what = Packet { key, value, status: Status(a.get(5) as u32), information };
            packet.associate(&self.handles, &port, a.handle(2), what)
        };
        match associate() {
            Ok(already) => {
                if a.get(7) != 0 {
                    self.memory.write(a.get(7), &[already.into()]);
                }
                Status::SUCCESS
            }
            Err(status) => status,
        }
    }

    /// 包、已经进了端口的要不要也拿出来（文档「NtCancelWaitCompletionPacket」）
    pub(super) fn cancel_wait_packet(&self, a: &Arguments) -> Status {
        self.wait_packet(a.handle(0)).map_or_else(|status| status, |packet| packet.cancel(a.boolean(1)))
    }

    /// 一个句柄：以后不再是永久的（文档「ZwMakeTemporaryObject」）。程序建不出永久的（[`OBJ_PERMANENT`]），本来就都是临时的，什么都不用变；
    /// 要 DELETE 权限（NtMakeTemporaryObject/no_delete），没有名字的也行（/unnamed）。
    ///
    /// 系统放的链接是永久的：借来的 kernelbase 的 DefineDosDevice 就这样拿掉盘符，真 Windows 上句柄一关名字就真的没了。
    /// 这里还拿掉不了（找文件的盘符也要一起改），答没做，不答假成功
    pub(super) fn make_temporary(&self, a: &Arguments) -> Status {
        match self.handles.get(a.handle(0)) {
            Ok(Opened { access, .. }) if access & DELETE == 0 => Status::ACCESS_DENIED,
            Ok(Opened { object: Object::Link(link), .. }) if link.is_the_systems() => {
                self.not_done("NtMakeTemporaryObject", 0, Some("拿掉系统放的链接（DefineDosDevice 拿掉盘符）"));
                Status::NOT_IMPLEMENTED
            }
            Ok(_) => Status::SUCCESS,
            Err(status) => status,
        }
    }
}

#[cfg(test)]
pub(in crate::calls) mod tests {
    use super::*;
    use base_nt::names::OBJ_CASE_INSENSITIVE;

    pub(in crate::calls) struct TestHost;
    impl Host for TestHost {
        type File = crate::files::MacFile;
        type Process = NoOther;
        type Pages = crate::pages::MacPages;
    }
    pub(in crate::calls) enum NoOther {}
    impl process::Process for NoOther {
        fn is_this_process(&self) -> bool {
            match *self {}
        }
        fn end(&self, _: u32) -> Result<(), Status> {
            match *self {}
        }
    }
    pub(in crate::calls) struct Alone;
    impl ThisProcess for Alone {
        fn end_other_threads(&self, _: u32) {}
        fn exit(&self, _: u32) -> ! {
            panic!("这里不该结束进程")
        }
    }

    /// attrs.c 的五种属性。相同的错误码也可能一个清句柄，另一个留着原值。
    #[test]
    fn bad_attributes_only_clear_the_documented_outputs() {
        type Here = Calls<TestHost, Alone>;
        let calls = Here::new(Alone, crate::pages::MacPages::without_low());
        let empty = [0u64; 2];
        let invalid = Status::INVALID_PARAMETER;
        let bad_path = Status::OBJECT_PATH_SYNTAX_BAD;
        let fault = Status::ACCESS_VIOLATION;
        for (len, string, general, key) in [
            (44, 0, invalid, fault),
            (0, 0, invalid, fault),
            (48, 0, bad_path, fault),
            (48, empty.as_ptr() as u64, bad_path, bad_path),
            (u64::MAX, 0, invalid, fault),
        ] {
            let attributes = [len, 0, string, OBJ_CASE_INSENSITIVE.into(), 0, 0];
            let at = if len == u64::MAX { 0 } else { attributes.as_ptr() as u64 };
            let check = |run: fn(&Here, &Arguments) -> Status, status: Status, result: u64| {
                let mut handle = 0x1234u64;
                let words = [(&raw mut handle) as u64, 1, at, 0, 0, 0, 0];
                assert_eq!(run(&calls, &Arguments::over(&words)), status);
                assert_eq!(handle, result);
            };
            for open in [Here::open_keyed_event, Here::open_directory, Here::open_section, Here::open_symbolic_link] {
                check(open, general, 0);
            }
            for open in [Here::open_key, Here::open_key_ex, Here::create_key] {
                check(open, key, 0);
            }
            check(Here::open_job, general, 0x1234);
            if len < 48 {
                check(Here::create_job, invalid, 0);
                check(Here::create_keyed_event, invalid, 0);
                check(Here::create_section, invalid, 0x1234);
            }
        }
    }

    /// 别的进程按名字打不开的端口，建的时候要说一声：名字相对一个目录给的也说，没有名字的不说
    #[test]
    fn a_named_port_says_it_stays_in_this_process() {
        let told = |name: &str, in_directory: bool| {
            let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
            let call = |run: fn(&Calls<TestHost, Alone>, &Arguments) -> Status, attributes: u64| {
                let mut handle = 0u64;
                let arguments = [(&raw mut handle) as u64, 0x1f_0003, attributes, 0];
                assert_eq!(run(&calls, &Arguments::over(&arguments)), Status::SUCCESS);
                handle
            };
            let root = if in_directory { call(Calls::create_directory, 0) } else { 0 };
            let text: Vec<u16> = name.encode_utf16().collect();
            let length = text.len() as u64 * 2;
            let string = [length | length << 16, text.as_ptr() as u64];
            let attributes = [0x30, root, string.as_ptr() as u64, OBJ_CASE_INSENSITIVE.into(), 0, 0];
            call(Calls::create_io_completion, attributes.as_ptr() as u64);
            let told = calls.subcodes_told.lock().unwrap().contains(&("NtCreateIoCompletion", 0));
            told
        };
        assert!(told("\\BaseNamedObjects\\kn_said_port", false));
        assert!(told("kn_said_port", true));
        assert!(!told("", false));
    }

    /// 系统放的链接（盘符、`Local`）拿掉不了，不能答成功；程序自己建的照旧（NtMakeTemporaryObject 的题）
    #[test]
    fn a_links_name_kept_by_the_system_is_not_said_to_go() {
        let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
        calls.names.add_drive(b'q');
        let open = |path: &str, access: u32| {
            let name = Name::absolute(path, OBJ_CASE_INSENSITIVE);
            calls.names.open(&calls.handles, &name, Kind::Link, access).unwrap()
        };
        let temporary = |handle: Handle| calls.make_temporary(&Arguments::over(&[handle as u64]));
        const QUERY: u32 = base_nt::link::SYMBOLIC_LINK_QUERY;
        for path in ["\\GLOBAL??\\Q:", "\\??\\q:", "\\BaseNamedObjects\\Local"] {
            assert_eq!(temporary(open(path, DELETE | QUERY)), Status::NOT_IMPLEMENTED, "{path}");
            // 没有 DELETE 的先答不准（/no_delete）
            assert_eq!(temporary(open(path, QUERY)), Status::ACCESS_DENIED);
        }
        assert!(calls.told_not_done("NtMakeTemporaryObject", 0));
        let made = Name::absolute("\\BaseNamedObjects\\kn_mine", 0);
        let mine = Object::Link(Arc::new(Link::to(vec![b'x'.into()])));
        let (mine, _) = calls.names.insert(&calls.handles, &made, mine, DELETE | QUERY).unwrap();
        assert_eq!(temporary(mine), Status::SUCCESS);
        let unnamed = calls.handles.insert(Object::Event(Arc::new(base_nt::Event::new(false, false))), 0x1f_0003);
        assert_eq!(temporary(unnamed), Status::SUCCESS);
    }

    /// 加盘符（DefineDosDevice 建 `\DosDevices\<名>` 的永久链接）：照旧答没有特权，但要说一声；别处的永久链接不说
    #[test]
    fn adding_a_drive_letter_says_it_is_not_done() {
        let told = |path: &str, flags: u32| {
            let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
            let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
            let string = |text: &[u16]| {
                let length = text.len() as u64 * 2;
                [length | length << 16, text.as_ptr() as u64]
            };
            let (name, target) = (units(path), units("\\??\\C:\\x"));
            let (name, target) = (string(&name), string(&target));
            let attributes = [0x30, 0, name.as_ptr() as u64, flags.into(), 0, 0];
            let mut handle = 0u64;
            let arguments = [(&raw mut handle) as u64, 0xf_0001, attributes.as_ptr() as u64, target.as_ptr() as u64];
            assert_eq!(calls.create_symbolic_link(&Arguments::over(&arguments)), Status::PRIVILEGE_NOT_HELD);
            calls.told_not_done("NtCreateSymbolicLinkObject", 0)
        };
        assert!(told("\\DosDevices\\Q:", OBJ_CASE_INSENSITIVE | OBJ_PERMANENT));
        assert!(told("\\??\\Q:", OBJ_CASE_INSENSITIVE | OBJ_PERMANENT));
        assert!(!told("\\BaseNamedObjects\\x", OBJ_PERMANENT));
    }
}
