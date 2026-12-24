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
    fn put_new(&self, out: u64, access: u32, attributes: u64, object: Object<H>) -> Result<Status, Status> {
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

    /// 句柄放在哪、权限、OBJECT_ATTRIBUTES（一定要给，NtCreateSymbolicLinkObject/unnamed 是 C0000005）、目标的 UNICODE_STRING
    pub(super) fn create_symbolic_link(&self, a: &Arguments) -> Status {
        let create = || {
            if a.get(2) == 0 {
                return Err(Status::ACCESS_VIOLATION);
            }
            let link = Link::to(base_nt::link::target_given(&self.memory, a.get(3))?);
            self.put_new(a.get(0), a.get(1) as u32, a.get(2), Object::Link(Arc::new(link)))
        };
        create().unwrap_or_else(|status| status)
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

    /// 一个句柄：以后不再是永久的（文档「ZwMakeTemporaryObject」）。程序建不出永久的（[`OBJ_PERMANENT`]），本来就都是临时的，什么都不用变；
    /// 要 DELETE 权限（NtMakeTemporaryObject/no_delete），没有名字的也行（/unnamed）
    pub(super) fn make_temporary(&self, a: &Arguments) -> Status {
        match self.handles.get(a.handle(0)) {
            Ok(Opened { access, .. }) if access & DELETE == 0 => Status::ACCESS_DENIED,
            Ok(_) => Status::SUCCESS,
            Err(status) => status,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::names::OBJ_CASE_INSENSITIVE;

    struct TestHost;
    impl Host for TestHost {
        type File = crate::files::MacFile;
        type Process = NoOther;
        type Pages = crate::pages::MacPages;
    }
    enum NoOther {}
    impl process::Process for NoOther {
        fn is_this_process(&self) -> bool {
            match *self {}
        }
        fn end(&self, _: u32) -> Result<(), Status> {
            match *self {}
        }
    }
    struct Alone;
    impl ThisProcess for Alone {
        fn end_other_threads(&self, _: u32) {}
        fn exit(&self, _: u32) -> ! {
            panic!("这里不该结束进程")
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
}
