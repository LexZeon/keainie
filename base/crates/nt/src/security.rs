// SPDX-License-Identifier: LGPL-2.1-or-later
//! 对象的安全描述符：谁能对它要哪些权限（文档「Security Descriptors」「How AccessCheck Works」「Access Control Lists」）。
//! 行为照真 Windows 的答案（tools/nt-answers/chromium/secdup.c「SD/…」、secmap.c「SM/…」）。
//!
//! 结构都是公开的：SECURITY_DESCRIPTOR（分开放的：四个指针）、SECURITY_DESCRIPTOR_RELATIVE（挨着放的：四个偏移）、
//! ACL、ACCESS_ALLOWED_ACE、ACCESS_DENIED_ACE、SYSTEM_MANDATORY_LABEL_ACE、SID。
//!
//! 事件、信号量、互斥体、共享内存、计时器建的时候没给描述符、又没有名字的，就是没有：谁都能要（SD/section_none_*），
//! 查出来是空的（SD/query_section_none_*），也设不了（SM/bad_none 的 set）。作业总有；有名字的也总有（文档「CreateEventW」：
//! 没给的「gets a default security descriptor」），默认的照放在哪个目录定（[`default_dacl`]）。
//!
//! 几个进程共用的对象，描述符跟着共用的表里那一项走（[`Secured`]）：按名字打开的、别的进程改过的，看的都是同一份。

use crate::shared::{Gate, Link, Record};
use crate::token::Sid;
use crate::{Host, Memory, Object, Status};
use std::sync::{Arc, Mutex, PoisonError};

mod check;
mod usual;
pub use check::Mapping;

/// 文档「Standard Access Rights」「Access Mask Format」
pub const READ_CONTROL: u32 = 0x2_0000;
pub const WRITE_DAC: u32 = 0x4_0000;
pub const WRITE_OWNER: u32 = 0x8_0000;
const ACCESS_SYSTEM_SECURITY: u32 = 0x0100_0000;
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
/// 每类对象都有的几位：DELETE、READ_CONTROL、WRITE_DAC、WRITE_OWNER、SYNCHRONIZE
const STANDARD: u32 = 0x1F_0000;
const SYNCHRONIZE: u32 = 0x10_0000;
/// 每类对象自己定的那 16 位
const SPECIFIC: u32 = 0xFFFF;
/// 哪类对象都没有的几位（文档「Access Mask Format」里保留的）
const RESERVED: u32 = 0x0CE0_0000;

/// 文档「SECURITY_INFORMATION」
pub const OWNER: u32 = 1;
pub const GROUP: u32 = 2;
pub const DACL: u32 = 4;
pub const SACL: u32 = 8;
pub const LABEL: u32 = 0x10;

/// 文档「SECURITY_DESCRIPTOR_CONTROL」
const SE_DACL_PRESENT: u16 = 4;
const SE_DACL_AUTO_INHERIT_REQ: u16 = 0x100;
const SE_DACL_AUTO_INHERITED: u16 = 0x400;
const SE_DACL_PROTECTED: u16 = 0x1000;
const SE_SACL_PRESENT: u16 = 0x10;
const SE_SACL_AUTO_INHERITED: u16 = 0x800;
const SE_SELF_RELATIVE: u16 = 0x8000;

/// 文档「ACE_HEADER」：准、不准、完整性标签；INHERIT_ONLY_ACE 的只给下级用，自己不看
const ALLOWED: u8 = 0;
const DENIED: u8 = 1;
const MANDATORY_LABEL: u8 = 0x11;
const OBJECT_INHERIT: u8 = 1;
const CONTAINER_INHERIT: u8 = 2;
const NO_PROPAGATE: u8 = 4;
const INHERIT_ONLY: u8 = 8;

/// 一类对象：叫什么（[`crate::object`] 的第 2 类）、GENERIC_READ、WRITE、EXECUTE、ALL 各是哪些（SM/<种类>_80000000 这些）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Class {
    pub name: &'static str,
    generic: [u32; 4],
    /// 复制句柄时权限只能比源句柄少（SM/file_*、pipe_*、key_*）。别的看描述符准不准
    never_more: bool,
}

const fn class(name: &'static str, generic: [u32; 4]) -> Class {
    Class { name, generic, never_more: false }
}

pub(crate) const SECTION: Class = class("Section", [0x2_0005, 0x2_0002, 0x2_0008, 0xF_001F]);
// 文件、登记项的执行、全部只知道比 GENERIC_READ 开的多（SM/file_20000000、key_20000000）；照文档「File Access Rights
// Constants」「Registry Key Security and Access Rights」
const FILE: Class = Class { never_more: true, ..class("File", [0x12_0089, 0x12_0116, 0x12_00A0, 0x1F_01FF]) };
const KEY: Class = Class { never_more: true, ..class("Key", [0x2_0019, 0x2_0006, 0x2_0039, 0xF_003F]) };
const JOB: Class = class("Job", [0x2_0004, 0x2_000B, 0x12_0000, 0x1F_003F]);
const DIRECTORY: Class = class("Directory", [0x2_0003, 0x2_000C, 0x2_0003, 0xF_000F]);
/// 目录的权限（文档「Directory Object Access Rights」）：在里头建对象、建目录
const CREATE_OBJECT: u32 = 4;
const CREATE_SUBDIRECTORY: u32 = 8;
const EVENT: Class = class("Event", [0x2_0001, 0x2_0002, 0x12_0000, 0x1F_0003]);

pub(crate) const PROCESS: Class = class("Process", [0x2_1410, 0x2_3BEA, 0x12_1001, 0x1F_FFFF]);

/// 照文档「Desktop Security and Access Rights」「Window Station Security and Access Rights」
fn user_class(kind: crate::winstation::Kind) -> Class {
    match kind {
        crate::winstation::Kind::Desktop => class("Desktop", [0x2_0041, 0x2_00BE, 0x2_0100, 0xF_01FF]),
        crate::winstation::Kind::WindowStation => class("WindowStation", [0x2_0303, 0x2_001C, 0x2_0060, 0xF_037F]),
    }
}

impl Class {
    pub fn of<H: Host>(object: &Object<H>) -> Class {
        match object {
            Object::Section(_) => SECTION,
            Object::Event(_) => EVENT,
            Object::Mutant(_) => class("Mutant", [0x2_0001, 0x2_0000, 0x12_0000, 0x1F_0001]),
            Object::Semaphore(_) => class("Semaphore", EVENT.generic),
            Object::Timer(_) => class("Timer", EVENT.generic),
            Object::Completion(_) => class("IoCompletion", EVENT.generic),
            Object::Process(_) => PROCESS,
            Object::Thread(_) => class("Thread", [0x2_0848, 0x2_1437, 0x12_1800, 0x1F_FFFF]),
            Object::Token(_) => class("Token", crate::token::GENERIC),
            Object::File(_) => FILE,
            Object::Key(_) => KEY,
            Object::User(user) => user_class(user.kind()),
            // 目录、链接问过（NtCreateDirectoryObject/generic_*、NtCreateSymbolicLinkObject/generic_*），键控事件没问过
            Object::Directory(_) => DIRECTORY,
            Object::Link(_) => class("SymbolicLink", [0x2_0001, 0x2_0000, 0x2_0001, 0xF_0001]),
            Object::Job(_) => JOB,
            Object::Reserve(reserve) => {
                let all = crate::reserve::RESERVE_ALL_ACCESS;
                class(reserve.kind().name(), [0x2_0001, 0x2_0002, 0x2_0000, all])
            }
            // twenty/waitpacket2.c 的 `access …`、`type`
            Object::WaitPacket(_) => class("WaitCompletionPacket", [0x2_0001, 0x2_0001, 0x2_0001, 0xF_0001]),
            // twenty/inputsink.cpp 的 calls；通用权限那几格没问过
            Object::InputSink(_) => class("Composition", [0x2_0001, 0x2_0002, 0x2_0000, 0xF_0003]),
            // twenty/alpc.c 的 `object`；通用权限那几格照 Wine 的 server/alpc.c（LGPL），没问过
            Object::Port(_) => class("ALPC Port", [0x2_0001, 0x1_0001, 0, crate::alpc::ALPC_PORT_ALL_ACCESS]),
            // twenty/dbg2.c 的 `type`
            Object::Debug(_) => class("DebugObject", [0x2_0001, 0x2_0002, 0x12_0000, 0x1F_000F]),
            Object::Keyed(_) => class("KeyedEvent", [0x2_0001, 0x2_0002, 0x2_0000, 0xF_0003]),
            // 照 Wine 的 server/d3dkmt.c；没问过真 Windows
            Object::Dxgk(bundle) if bundle.is_sync() => {
                class("DxgkSharedSyncObject", [0x2_0001, 0x2_0002, 0x12_0000, 0x1F_0003])
            }
            Object::Dxgk(_) => class("DxgkSharedResource", [0x2_0000, 0x2_0001, 0x2_0000, 0xF_0001]),
        }
    }

    /// 新建的要这些，给哪些：不看它自己的描述符，MAXIMUM_ALLOWED 就是全部，这类对象没有的位不给
    /// （真 Windows：空的 DACL 配 MAXIMUM_ALLOWED 建事件给 1F0003，要 1FFFFF 也给 1F0003，要 400000 给 0）
    pub fn specific(&self, access: u32) -> u32 {
        self.map(access) & self.valid() | self.all(access)
    }

    /// 要了 MAXIMUM_ALLOWED 的，最多给到哪些
    fn all(&self, access: u32) -> u32 {
        if access & MAXIMUM_ALLOWED != 0 {
            self.generic[3]
        } else {
            0
        }
    }

    /// 打开时要 `access`，得到哪些：通用的换成自己的，有「查」「设」的连带有限的那一样
    pub(crate) fn opened(&self, access: u32) -> u32 {
        self.with_implied(self.specific(access))
    }

    /// 这类对象有的位
    fn valid(&self) -> u32 {
        STANDARD | self.generic[3] | ACCESS_SYSTEM_SECURITY
    }

    /// 通用权限换成这类对象的，别的位照原样（MAXIMUM_ALLOWED 也是，给多少由描述符定，[`Descriptor::check`]）
    fn map(&self, access: u32) -> u32 {
        let given = |i: usize| if access & (0x8000_0000 >> i) != 0 { self.generic[i] } else { 0 };
        access & 0x0FFF_FFFF | given(0) | given(1) | given(2) | given(3)
    }

    /// 描述符的条目里，通用权限换成哪些：和复制句柄时一样，只是进程、线程不带有限的那几样
    /// （`NtSetSecurityObject/generic_process` 读 20410、写 20BEA，`/generic_thread` 20048、20437）
    fn in_list(self) -> Class {
        let [_, _, execute, all] = self.generic;
        match self.name {
            "Process" => Class { generic: [0x2_0410, 0x2_0BEA, execute, all], ..self },
            "Thread" => Class { generic: [0x2_0048, 0x2_0437, execute, all], ..self },
            _ => self,
        }
    }

    /// 复制句柄时要 `wanted`，源句柄有 `has`，新句柄给哪些。
    ///
    /// 源句柄都有的直接给（SD/section_empty_from_full_00000006）；多要的连同已经有的整个去看描述符
    /// （SD/section_generic_read_00000006：2 源句柄有、4 描述符准，6 还是不给），没有描述符的都给。
    /// 低 16 位里这类对象没有的去掉，别的照给（DB/mutex_00100002：要 2，互斥体没有，给 100000；chromium/secname2.c 的
    /// `dup_strange`）；高的那几位里有不认的，整个不给（SM/section_00FFFFFF、DB/mutex_00200001）；MAXIMUM_ALLOWED 什么都换不来
    /// （SD/section_none_02000000 是 0）
    fn duplicated(&self, security: Option<&Secured>, has: u32, wanted: u32) -> Result<u32, Status> {
        let wanted = self.with_implied(self.map(wanted)) & !MAXIMUM_ALLOWED;
        let wanted = wanted & (self.generic[3] | !SPECIFIC);
        if wanted & !has == 0 {
            return Ok(wanted);
        }
        if self.never_more || self.strange(wanted) != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        match security.map_or(Ok(None), Secured::get)? {
            Some(descriptor) => descriptor.check(*self, wanted),
            None => Ok(wanted),
        }
    }

    /// 高 16 位里不认的。令牌、登记项没有 SYNCHRONIZE（DB/token_00100002、DB/key_bits_from_full）
    fn strange(&self, access: u32) -> u32 {
        access & if matches!(self.name, "Token" | "Key") { RESERVED | SYNCHRONIZE } else { RESERVED }
    }

    /// 进程、线程有「查」「设」的，连带有有限的那一样；线程的「挂起」连带「恢复」（文档「Process Security and Access Rights」
    /// 「Thread Security and Access Rights」；DB/process_bits 差 600，DB/thread_bits 差 62，DB/thread_00100002 得到 101002）
    fn with_implied(&self, access: u32) -> u32 {
        let pairs: &[(u32, u32)] = match self.name {
            "Process" => &[(0x200, 0x2000), (0x400, 0x1000)],
            "Thread" => &[(0x2, 0x1000), (0x20, 0x400), (0x40, 0x800)],
            _ => &[],
        };
        pairs.iter().filter(|(whole, _)| access & whole != 0).fold(access, |all, (_, limited)| all | limited)
    }
}

/// 访问控制表的一条。`body` 是 4 个字节的头后面的：掩码，再是 SID（别的种类的照原样留着）
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ace {
    kind: u8,
    flags: u8,
    body: Vec<u8>,
}

impl Ace {
    fn new(kind: u8, mask: u32, sid: &Sid) -> Ace {
        Ace { kind, flags: 0, body: [&mask.to_le_bytes()[..], &sid.bytes()].concat() }
    }
    /// 掩码和是谁，只有准、不准这两种有
    fn rule(&self) -> Option<(u32, Sid)> {
        let known = matches!(self.kind, ALLOWED | DENIED | MANDATORY_LABEL);
        let (mask, sid) = self.body.split_first_chunk::<4>().filter(|_| known)?;
        Some((u32::from_le_bytes(*mask), Sid::parse(sid)?))
    }
}

/// 文档「ACL」：版本 2 到 4（SM/bad_acl_revision_1、_5）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acl {
    revision: u8,
    aces: Vec<Ace>,
    /// 条目后面空着的，程序说表多大就多大（chromium/sdbits.c 的 `roomy`、`NtQueryInformationToken/dacl_now`：查出来还是 0x100）
    room: Vec<u8>,
}

impl Acl {
    fn new(aces: Vec<Ace>) -> Acl {
        Acl { revision: 2, aces, room: Vec::new() }
    }
    /// 一条条都是准的：掩码、准谁
    pub(crate) fn allowing(entries: &[(u32, &Sid)]) -> Acl {
        Acl::new(entries.iter().map(|&(mask, sid)| Ace::new(ALLOWED, mask, sid)).collect())
    }
    /// 最后多一条准 `sid` 的
    pub(crate) fn allow(&mut self, mask: u32, sid: &Sid) {
        self.aces.push(Ace::new(ALLOWED, mask, sid));
    }
    /// 从程序的内存里读
    pub fn read(memory: &impl Memory, at: u64) -> Result<Acl, Status> {
        let read = |len: usize| {
            let mut bytes = vec![0; len];
            memory.read(at, &mut bytes).then_some(bytes).ok_or(Status::ACCESS_VIOLATION)
        };
        let head = read(8)?;
        let size = usize::from(u16::from_le_bytes([head[2], head[3]]));
        Acl::parse(&read(size.max(8))?)
    }

    /// 从 `bytes` 开头读。版本不对、装不下、准和不准的那两种 SID 不对都是 C0000077；不认识的种类不管（SM/bad_ace_type）
    pub(crate) fn parse(bytes: &[u8]) -> Result<Acl, Status> {
        let parse = || {
            let half = |at: usize| Some(usize::from(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?])));
            let revision = *bytes.first().filter(|r| (2..=4).contains(*r))?;
            let mut rest = bytes.get(8..half(2)?)?;
            let mut aces = Vec::new();
            for _ in 0..half(4)? {
                let size = usize::from(u16::from_le_bytes([*rest.get(2)?, *rest.get(3)?]));
                let ace = Ace { kind: rest[0], flags: rest[1], body: rest.get(4..size)?.to_vec() };
                if matches!(ace.kind, ALLOWED | DENIED) {
                    ace.rule()?;
                }
                aces.push(ace);
                rest = &rest[size..];
            }
            Some(Acl { revision, aces, room: rest.to_vec() })
        };
        parse().ok_or(Status::INVALID_ACL)
    }

    pub(crate) fn bytes(&self) -> Vec<u8> {
        let mut out = vec![self.revision, 0, 0, 0, 0, 0, 0, 0];
        for ace in &self.aces {
            out.extend([ace.kind, ace.flags]);
            out.extend((ace.body.len() as u16 + 4).to_le_bytes());
            out.extend(&ace.body);
        }
        out.extend(&self.room);
        let (size, count) = (out.len() as u16, self.aces.len() as u16);
        out[2..4].copy_from_slice(&size.to_le_bytes());
        out[4..6].copy_from_slice(&count.to_le_bytes());
        out
    }

    /// 放到这类对象上：条目里的通用权限换成它的（文档「Generic Access Rights」；SD/section_generic_read_80000000 要得到 20005），
    /// 它没有的位去掉（`NtSetSecurityObject/generic_*` 的 0xffffff；DS/share_station_there：窗口站没有 80，桌面有）。
    /// 只往下传的（INHERIT_ONLY_ACE）不动，既自己用又往下传的照换（chromium/sdbits.c 的 `event D:P(A;OICI…` 这些）
    fn mapped(mut self, class: Class) -> Acl {
        let class = class.in_list();
        let own = |ace: &&mut Ace| matches!(ace.kind, ALLOWED | DENIED) && ace.flags & INHERIT_ONLY == 0;
        for ace in self.aces.iter_mut().filter(own) {
            if let Some(mask) = ace.body.first_chunk_mut::<4>() {
                *mask = (class.map(u32::from_le_bytes(*mask)) & class.generic[3]).to_le_bytes();
            }
        }
        self
    }

    /// 目录的这张表往下传给里头新建的哪几条（文档「ACE Inheritance Rules」，chromium/secdirs.c 的 `inside_*`）：目录要 CONTAINER_INHERIT，
    /// 别的要 OBJECT_INHERIT；写着 CREATOR OWNER、CREATOR GROUP 的换成新对象的属主、组。传给目录的接着往下传：换了人、有通用权限的
    /// 拆成两条，自己用的一条，照原样只往下传的一条；NO_PROPAGATE_INHERIT 的到它为止。这类对象一位都没有的去掉（`inside_deny link`）。
    /// 一条都没有的 `None`（都去掉了的没问过，也当没有）
    fn handed_down(&self, class: Class, owner: &Sid, group: &Sid) -> Option<Acl> {
        const GENERIC: u32 = 0xF000_0000;
        let directory = class == DIRECTORY;
        let (creator_owner, creator_group) = (Sid::new(3, &[0]), Sid::new(3, &[1]));
        let mut aces = Vec::new();
        for ace in &self.aces {
            let further = match directory && ace.flags & NO_PROPAGATE == 0 {
                true => ace.flags & (OBJECT_INHERIT | CONTAINER_INHERIT),
                false => 0,
            };
            let mine = ace.flags & if directory { CONTAINER_INHERIT } else { OBJECT_INHERIT } != 0;
            let (own, split) = match ace.rule() {
                Some((mask, sid)) if sid == creator_owner => (Ace::new(ace.kind, mask, owner), true),
                Some((mask, sid)) if sid == creator_group => (Ace::new(ace.kind, mask, group), true),
                rule => (ace.clone(), rule.is_some_and(|(mask, _)| mask & GENERIC != 0)),
            };
            match (mine, further) {
                (true, further) if further == 0 || !split => aces.push(Ace { flags: further, ..own }),
                (true, further) => {
                    aces.push(Ace { flags: 0, ..own });
                    aces.push(Ace { flags: further | INHERIT_ONLY, ..ace.clone() });
                }
                (false, 0) => {}
                (false, further) => aces.push(Ace { flags: further | INHERIT_ONLY, ..ace.clone() }),
            }
        }
        let mut down = Acl::new(aces).mapped(class);
        down.aces.retain(|ace| ace.flags & INHERIT_ONLY != 0 || ace.rule().is_none_or(|(mask, _)| mask != 0));
        (!down.aces.is_empty()).then_some(down)
    }
}

/// 程序给的描述符。外层的 `None` 是没给；表的里一层 `None` 是给了空指针：谁都准（文档「Null DACLs and Empty DACLs」）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Given {
    owner: Option<Sid>,
    group: Option<Sid>,
    dacl: Option<Option<Acl>>,
    sacl: Option<Option<Acl>>,
    /// 标志，照原样
    control: u16,
}

impl Given {
    /// 文档「ZwCreateKey」「OBJECT_ATTRIBUTES」：按键的权限展开通用位，本地和记账用同一份。
    pub(crate) fn for_key(self) -> Vec<u8> {
        Descriptor::new(self, KEY).whole()
    }
    /// 空的 DACL：谁都不准（测试用）
    #[cfg(test)]
    pub(crate) fn nobody() -> Given {
        Given { dacl: Some(Some(Acl::new(Vec::new()))), ..Given::default() }
    }
    /// 谁都准 `mask` 这些（测试用）
    #[cfg(test)]
    pub(crate) fn everyone(mask: u32) -> Given {
        Given { dacl: Some(Some(Acl::allowing(&[(mask, &Sid::new(1, &[0]))]))), ..Given::default() }
    }
    /// 要改标签时，新的不能比程序自己的（`integrity`）高
    fn label_fits(&self, what: u32, integrity: u32) -> Result<(), Status> {
        if what & LABEL != 0 && self.level().is_some_and(|level| level > integrity) {
            return Err(Status::INVALID_LABEL);
        }
        Ok(())
    }

    /// 标签说的完整性（文档「Well-known SIDs」：S-1-16-级别）
    fn level(&self) -> Option<u32> {
        let labels = self.sacl.as_ref()?.as_ref()?.aces.iter().filter(|ace| ace.kind == MANDATORY_LABEL);
        labels.filter_map(|ace| ace.rule()?.1.parts.first().copied()).max()
    }

    /// 从程序的内存里读，分开放、挨着放的都认。没对齐 80000002、版本不是 1 是 C0000058、读不了 C0000005、
    /// SID 不对 C0000078、表不对 C0000077（SM/bad_*）
    pub fn read(memory: &impl Memory, at: u64) -> Result<Given, Status> {
        if !at.is_multiple_of(4) {
            return Err(Status::DATATYPE_MISALIGNMENT);
        }
        let read = |at: u64, len: usize| {
            let mut bytes = vec![0; len];
            if memory.read(at, &mut bytes) {
                Ok(bytes)
            } else {
                Err(Status::ACCESS_VIOLATION)
            }
        };
        let head = read(at, 4)?;
        if head[0] != 1 {
            return Err(Status::UNKNOWN_REVISION);
        }
        let control = u16::from_le_bytes([head[2], head[3]]);
        let relative = control & SE_SELF_RELATIVE != 0;
        // 次序：属主、组、SACL、DACL
        let rest = if relative { read(at.wrapping_add(4), 16)? } else { read(at.wrapping_add(8), 32)? };
        let part = |i: usize| -> u64 {
            if !relative {
                return u64::from_le_bytes(rest[i * 8..i * 8 + 8].try_into().unwrap());
            }
            match u32::from_le_bytes(rest[i * 4..i * 4 + 4].try_into().unwrap()) {
                0 => 0,
                offset => at.wrapping_add(offset.into()),
            }
        };
        let sid = |at: u64| -> Result<Option<Sid>, Status> {
            if at == 0 {
                return Ok(None);
            }
            Sid::read(memory, at).map(Some)
        };
        let list = |present: u16, at: u64| -> Result<Option<Option<Acl>>, Status> {
            if control & present == 0 {
                return Ok(None);
            }
            if at == 0 {
                return Ok(Some(None));
            }
            Acl::read(memory, at).map(|acl| Some(Some(acl)))
        };
        let (owner, group) = (sid(part(0))?, sid(part(1))?);
        Ok(Given {
            owner,
            group,
            sacl: list(SE_SACL_PRESENT, part(2))?,
            dacl: list(SE_DACL_PRESENT, part(3))?,
            control,
        })
    }

    /// OBJECT_ATTRIBUTES 里指着的（64 位里在 0x20），没给是 `None`
    pub fn of_attributes(memory: &impl Memory, attributes: u64) -> Result<Option<Given>, Status> {
        if attributes == 0 {
            return Ok(None);
        }
        match memory.read_i64(attributes.wrapping_add(0x20)).ok_or(Status::ACCESS_VIOLATION)? as u64 {
            0 => Ok(None),
            at => Given::read(memory, at).map(Some),
        }
    }
}

/// 对象上的描述符
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Descriptor {
    owner: Sid,
    group: Sid,
    /// `None` 是空指针：谁都准
    dacl: Option<Acl>,
    /// 跟着 DACL 的标志：不从上面继承（SE_DACL_PROTECTED）、是继承来的（SE_DACL_AUTO_INHERITED）
    dacl_control: u16,
    /// 完整性标签这一条（文档「Mandatory Integrity Control」）。程序放在 SACL 里的别的条目是审计，要特权，不收
    label: Option<Acl>,
    /// 标签是系统给的，不是程序放的：查出来带 SE_SACL_AUTO_INHERITED（`TS/token` 是 8810，`TS/token_after` 是 8010）
    label_inherited: bool,
    /// 程序没说 DACL，上面的是默认的：放进哪个目录才知道是哪一份（[`Object::secure_by_name`]）
    by_default: bool,
}

const GENERIC_ALL: u32 = 0x1000_0000;

/// 没说 DACL、目录也没往下传的（`Global\` 里的、没名字的）照令牌的 TokenDefaultDacl（文档「TOKEN_DEFAULT_DACL」）：
/// chromium/secdirs.c 的 token_default_dacl、in_global、inside_null 三处都是用户、管理员、SYSTEM。
fn default_dacl() -> Acl {
    crate::token::default_dacl(&crate::token::identity().user)
}

/// 会话的 BaseNamedObjects 往下传的（chromium/secdirs.c 的 `session_directory`）：SYSTEM、建它的人、这次登录都是全部，
/// 里头的目录谁都能查、能走过。目录自己的别的几条还没做
fn session_dacl() -> Acl {
    const EVERYTHING_INSIDE: u8 = OBJECT_INHERIT | CONTAINER_INHERIT | INHERIT_ONLY;
    let down = |flags, mask, sid: &Sid| Ace { flags, ..Ace::new(ALLOWED, mask, sid) };
    Acl::new(vec![
        down(EVERYTHING_INSIDE, GENERIC_ALL, &Sid::new(5, &[18])),
        down(EVERYTHING_INSIDE, GENERIC_ALL, &Sid::new(3, &[0])),
        down(EVERYTHING_INSIDE, GENERIC_ALL, &crate::token::identity().logon),
        down(CONTAINER_INHERIT, 3, &Sid::new(1, &[0])),
    ])
}

impl Descriptor {
    /// 新对象的：给了的照给的，没给的属主、组、DACL 照这个用户的（文档「Default DACL」「TOKEN_DEFAULT_DACL」；
    /// 给了描述符、没说 DACL 的也是，三条，SD/query_section_no_dacl_7）
    fn new(given: Given, class: Class) -> Descriptor {
        let me = crate::token::identity();
        let labels = |acl: Acl| Acl {
            revision: acl.revision,
            ..Acl::new(acl.aces.into_iter().filter(|a| a.kind == MANDATORY_LABEL).collect())
        };
        Descriptor {
            owner: given.owner.unwrap_or_else(|| me.user.clone()),
            group: given.group.unwrap_or_else(|| me.group.clone()),
            by_default: given.dacl.is_none(),
            // 建的时候给的只留「不准改」那一位（chromium/sdbits.c 的 `made D:PARAI…` 是 9004）
            dacl_control: given.control & SE_DACL_PROTECTED,
            dacl: given.dacl.unwrap_or_else(|| Some(default_dacl())).map(|acl| acl.mapped(class)),
            label: given.sacl.flatten().map(labels).filter(|acl| !acl.aces.is_empty()),
            label_inherited: false,
        }
    }

    /// 要的权限（通用的换过了）给哪些，照文档「How AccessCheck Works」：一条条看，准的攒上还没被挡掉的位，不准的挡掉还没攒到的位；
    /// 要的没攒齐就不给。属主一开始就有读描述符、改 DACL（SD/section_empty_00060000）；ACCESS_SYSTEM_SECURITY 要特权
    /// （SD/section_empty_01000000）。要 MAXIMUM_ALLOWED 的，另外的位照样要攒齐，再给上攒到的全部（真 Windows：
    /// 先不准 2 再准全部的事件给 1F0001，空的 DACL 给 60000，空的 DACL 又要 2 的不给）；一点也没有的不给。
    /// 空指针的 DACL 谁都准，这类对象没有的位去掉（要 1FFFFF 给 1F0003），保留的几位不给
    fn check(&self, class: Class, wanted: u32) -> Result<u32, Status> {
        let me = crate::token::identity();
        if wanted & ACCESS_SYSTEM_SECURITY != 0 {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        let need = wanted & !MAXIMUM_ALLOWED;
        let Some(dacl) = &self.dacl else { return anyone(class, wanted) };
        let mut got = if me.is(&self.owner, false) { READ_CONTROL | WRITE_DAC } else { 0 };
        let mut blocked = 0;
        for ace in dacl.aces.iter().filter(|ace| ace.flags & INHERIT_ONLY == 0) {
            match ace.rule() {
                Some((mask, sid)) if ace.kind == ALLOWED && me.is(&sid, false) => got |= mask & !blocked,
                Some((mask, sid)) if ace.kind == DENIED && me.is(&sid, true) => blocked |= mask & !got,
                _ => {}
            }
        }
        // 准了「查」就有「有限的查」，条目里不写（`generic_process`）
        let got = class.with_implied(got);
        let given = need | got & class.all(wanted);
        if need & !got != 0 || given == 0 && wanted != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        Ok(given)
    }

    /// 从表里读回来（[`Descriptor::bytes`] 放的那样，四样都有）。不是那样的是 `None`
    fn read_back(bytes: &[u8]) -> Option<Descriptor> {
        let Given { owner, group, dacl, sacl, control } = Given::read(&Handed(bytes), 0).ok()?;
        Some(Descriptor {
            owner: owner?,
            group: group?,
            dacl: dacl?,
            dacl_control: control & (SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED),
            label: sacl.flatten(),
            label_inherited: control & SE_SACL_AUTO_INHERITED != 0,
            by_default: false,
        })
    }

    /// 挨着放的样子，几样都放
    fn whole(&self) -> Vec<u8> {
        self.bytes(OWNER | GROUP | DACL | LABEL)
    }

    /// 挨着放的样子（SECURITY_DESCRIPTOR_RELATIVE），只放 `what` 要的几样
    fn bytes(&self, what: u32) -> Vec<u8> {
        let mut control = SE_SELF_RELATIVE;
        let mut out = vec![0; 20];
        let mut part = |slot: usize, bytes: Vec<u8>| {
            let at = out.len() as u32;
            out[4 + slot * 4..8 + slot * 4].copy_from_slice(&at.to_le_bytes());
            out.extend(bytes);
        };
        if what & LABEL != 0 {
            control |= if self.label_inherited { SE_SACL_AUTO_INHERITED } else { 0 };
            if let Some(label) = &self.label {
                control |= SE_SACL_PRESENT;
                part(2, label.bytes());
            }
        }
        if what & DACL != 0 {
            control |= SE_DACL_PRESENT | self.dacl_control;
            if let Some(dacl) = &self.dacl {
                part(3, dacl.bytes());
            }
        }
        if what & OWNER != 0 {
            part(0, self.owner.bytes());
        }
        if what & GROUP != 0 {
            part(1, self.group.bytes());
        }
        out[0] = 1;
        out[2..4].copy_from_slice(&control.to_le_bytes());
        out
    }
}

/// 谁都准的（没有描述符、DACL 是空指针）要这些，给哪些
fn anyone(class: Class, wanted: u32) -> Result<u32, Status> {
    if wanted & RESERVED != 0 {
        return Err(Status::ACCESS_DENIED);
    }
    Ok(wanted & class.valid() | class.all(wanted))
}

/// 要改的几样（[`set`]）
struct Change {
    what: u32,
    new: Descriptor,
}

impl Change {
    /// 说要改属主、组却没给的 C0000079（`NtSetSecurityObject/owner_missing`）；说要改 DACL 却没给的是去掉，谁都准
    /// （chromium/sdbits.c 的 `no_dacl`）。「是继承来的」要连着要求一起说才留（`inherited` 8004、`request_inherited` 8404）
    fn new(class: Class, what: u32, given: Given) -> Result<Change, Status> {
        if what & OWNER != 0 && given.owner.is_none() || what & GROUP != 0 && given.group.is_none() {
            return Err(Status::INVALID_SECURITY_DESCR);
        }
        const INHERITED: u16 = SE_DACL_AUTO_INHERIT_REQ | SE_DACL_AUTO_INHERITED;
        let inherited = if given.control & INHERITED == INHERITED { SE_DACL_AUTO_INHERITED } else { 0 };
        let given = Given { dacl: Some(given.dacl.flatten()), ..given };
        let mut new = Descriptor::new(given, class);
        new.dacl_control |= inherited;
        Ok(Change { what, new })
    }
    fn apply(&self, old: &Descriptor) -> Descriptor {
        let from = |which: u32| if self.what & which != 0 { &self.new } else { old };
        Descriptor {
            owner: from(OWNER).owner.clone(),
            group: from(GROUP).group.clone(),
            dacl: from(DACL).dacl.clone(),
            dacl_control: from(DACL).dacl_control,
            label: from(LABEL).label.clone(),
            label_inherited: from(LABEL).label_inherited,
            by_default: false,
        }
    }
}

/// 对象上放描述符的地方，没有就是谁都准。几个进程共用的对象放在表里它那一项上（[`crate::shared::Shelf::security`]）：
/// 真 Windows 上对象只有一份描述符，一个进程改了，别的进程再打开、再查看到的就是新的
#[derive(Default)]
pub struct Secured(Mutex<Place>);

enum Place {
    /// 只在这个进程里
    Here(Option<Arc<Descriptor>>),
    /// 在表里，读写都进那一项的门
    Table { link: Link, gate: Gate },
}

impl std::fmt::Debug for Secured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &*self.lock() {
            Place::Here(descriptor) => write!(f, "Secured({descriptor:?})"),
            Place::Table { link, .. } => write!(f, "Secured(第 {} 项)", link.index),
        }
    }
}

impl Default for Place {
    fn default() -> Place {
        Place::Here(None)
    }
}

impl Place {
    fn of(record: &Record) -> Place {
        Place::Table { link: Link::of(record), gate: Gate::shared(record) }
    }
}

/// 表里那一项上的，门锁着时调。没有是 `Ok(None)`；写到一半的进程没了、认不出来的不能当「谁都准」，不给
fn in_table(link: &Link) -> Result<Option<Descriptor>, Status> {
    let bytes = link.shelf.security(link.index).ok_or(Status::ACCESS_DENIED)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    Descriptor::read_back(&bytes).map(Some).ok_or(Status::ACCESS_DENIED)
}

impl Secured {
    pub const fn new() -> Secured {
        Secured(Mutex::new(Place::Here(None)))
    }
    /// 几个进程共用的对象的
    pub(crate) fn shared(record: &Record) -> Secured {
        Secured(Mutex::new(Place::of(record)))
    }
    /// 窗口站、桌面的：总有一份，没给的照默认的
    pub(crate) fn of_user(kind: crate::winstation::Kind, given: Option<Given>) -> Secured {
        let place = Secured::new();
        place.assign(user_class(kind), Some(given.unwrap_or_default()));
        place
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Place> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// 新建的：程序给的（文档「OBJECT_ATTRIBUTES」的 SecurityDescriptor）放上去；没给的就是没有
    fn assign(&self, class: Class, given: Option<Given>) {
        *self.lock() = Place::Here(given.map(|given| Arc::new(Descriptor::new(given, class))));
    }
    /// 交给别的进程、放进表里时的样子，没有是空的。已经在表里的也是空的：说是哪一项就行
    pub(crate) fn handed(&self) -> Vec<u8> {
        match &*self.lock() {
            Place::Here(Some(descriptor)) => descriptor.whole(),
            _ => Vec::new(),
        }
    }
    /// 换成 [`Secured::handed`] 交出来的那一份。认不出来的不换
    pub(crate) fn take_over(&self, handed: &[u8]) {
        if let Some(descriptor) = Descriptor::read_back(handed) {
            *self.lock() = Place::Here(Some(Arc::new(descriptor)));
        }
    }
    /// 对象搬到共用的表里（[`crate::Event::share`]）：`make` 拿着描述符去表里建一项，以后都看那一项上的。
    /// 搬的时候别的线程改不了，改了的不会丢
    pub(crate) fn move_to(&self, make: impl FnOnce(Vec<u8>) -> Option<Record>) -> Option<Record> {
        let mut place = self.lock();
        let Place::Here(now) = &*place else { return None };
        let record = make(now.as_ref().map_or_else(Vec::new, |d| d.whole()))?;
        *place = Place::of(&record);
        Some(record)
    }
    /// 改一份（[`Change`]）。`usual` 是没人动过时的样子，本来就没有描述符的是 `None`
    fn change(&self, change: &Change, usual: Option<Descriptor>) -> Result<(), Status> {
        match &mut *self.lock() {
            Place::Here(now) => {
                let old = now.as_deref().or(usual.as_ref()).ok_or(Status::NO_SECURITY_ON_OBJECT)?;
                *now = Some(Arc::new(change.apply(old)));
            }
            // 总有描述符、不放在对象上的（进程、线程、令牌）不进这张表，不看 `usual`
            Place::Table { link, gate } => {
                let _gate = gate.lock();
                let old = in_table(link)?.ok_or(Status::NO_SECURITY_ON_OBJECT)?;
                if !link.shelf.set_security(link.index, &change.apply(&old).whole()) {
                    return Err(Status::INSUFFICIENT_RESOURCES);
                }
            }
        }
        Ok(())
    }
    fn get(&self) -> Result<Option<Arc<Descriptor>>, Status> {
        match &*self.lock() {
            Place::Here(now) => Ok(now.clone()),
            Place::Table { link, gate } => {
                let _gate = gate.lock();
                Ok(in_table(link)?.map(Arc::new))
            }
        }
    }
}

#[cfg(test)]
impl Secured {
    /// 现在放着的，挨着放的样子
    pub(crate) fn read(&self) -> Result<Option<Vec<u8>>, Status> {
        Ok(self.get()?.map(|descriptor| descriptor.whole()))
    }
}

impl<H: Host> Object<H> {
    /// 能带描述符的几种
    fn secured(&self) -> Option<&Secured> {
        match self {
            Object::Event(event) => Some(&event.security),
            Object::Semaphore(semaphore) => Some(&semaphore.security),
            Object::Mutant(mutant) => Some(&mutant.security),
            Object::Section(section) => Some(&section.security),
            Object::Job(job) => Some(&job.security),
            Object::Timer(timer) => Some(&timer.security),
            Object::User(user) => Some(&user.security),
            Object::Thread(thread) => Some(&thread.security),
            Object::Token(token) => Some(&token.security),
            Object::Process(process) => crate::process::Process::security(&**process),
            Object::Key(open) => Some(&open.key().security),
            Object::WaitPacket(port) => Some(&port.security),
            Object::Port(port) => Some(&port.security),
            Object::Debug(port) => Some(&port.security),
            Object::Completion(port) => Some(&port.security),
            Object::Keyed(keyed) => Some(&keyed.security),
            Object::File(file) if !file.is_on_disk() => Some(&file.security),
            Object::Directory(directory) => Some(&directory.security),
            Object::Link(link) => Some(&link.security),
            Object::Dxgk(bundle) => Some(&bundle.security),
            _ => None,
        }
    }

    /// 总有描述符的几种，没人动过时的样子。进程、线程、令牌是系统给的：属主是这个用户，完整性是中等；进程、线程的标签连读也管
    /// （`TS/process`、`TS/thread` 的掩码是 3，`TS/token` 是 1）
    fn usual(&self) -> Option<Descriptor> {
        let class = Class::of(self);
        let mask = match self {
            Object::Process(_) | Object::Thread(_) => 3,
            Object::Token(_) => 1,
            Object::File(file) => return Some(usual::file(file, class)),
            Object::Key(open) => return Some(usual::key(&open.key().path())),
            _ => return None,
        };
        let usual = Descriptor::new(Given::default(), class);
        Some(Descriptor { label: Some(medium(mask)), label_inherited: true, ..usual })
    }

    /// 现在的描述符：放着的，没人动过的照 [`Object::usual`]。里一层 `None` 是没有描述符；还没做的种类 C0000002
    fn descriptor(&self) -> Result<Option<Descriptor>, Status> {
        let kept = match (self, self.secured()) {
            // 存着的认不出来就当没存过
            (Object::File(file), None) => {
                crate::file::Storage::security(file.storage()).and_then(|bytes| Descriptor::read_back(&bytes))
            }
            (_, Some(place)) => place.get()?.map(Arc::unwrap_or_clone),
            (_, None) => return Err(Status::NOT_IMPLEMENTED),
        };
        // 程序建的总有（[`Object::secure`]、[`Object::secure_by_name`]）；系统放的真 Windows 上也有（chromium/secdirs.c 最后几行），还没做
        if kept.is_none() && matches!(self, Object::Directory(_) | Object::Link(_)) {
            return Err(Status::NOT_IMPLEMENTED);
        }
        Ok(kept.or_else(|| self.usual()))
    }

    /// 新建的，程序给了描述符。作业、目录没给也有，照令牌默认的（chromium/secdirs.c 的 `unnamed directory`；别的几种没名字又没给就是没有）
    pub fn secure(self, given: Option<Given>) -> Object<H> {
        if let Some(place) = self.secured() {
            let always = matches!(self, Object::Job(_) | Object::Directory(_));
            let given = if always { given.or_else(|| Some(Given::default())) } else { given };
            place.assign(Class::of(&self), given);
        }
        self
    }

    /// 刚建好的，把程序给的放上去：盘上的文件存在文件上，别的跟着对象
    pub fn keep(&self, given: Given) -> Result<(), Status> {
        let class = Class::of(self);
        match (self, self.secured()) {
            (_, Some(place)) => place.assign(class, Some(given)),
            (Object::File(file), None) => {
                crate::file::Storage::set_security(file.storage(), &Descriptor::new(given, class).whole())?
            }
            (_, None) => return Err(Status::NOT_IMPLEMENTED),
        }
        Ok(())
    }

    /// 新建的要放进目录里了，`directory` 是目录的描述符。程序建的目录的 DACL 要准在里头建（chromium/secdirs.c 的 `shut`、`right_*`：
    /// 目录要一样、别的要另一样；句柄有没有不看，NtCreateDirectoryObject/handle_with_only_*；系统放的没有描述符，叫的人看）。
    /// 没给描述符的也有一份，没说 DACL 的照这个目录往下传的定（[`Acl::handed_down`]），`session` 是会话的 BaseNamedObjects
    pub(crate) fn secure_by_name(&self, directory: &Secured, session: bool) -> Result<(), Status> {
        let class = Class::of(self);
        let above = directory.get()?;
        if let Some(above) = &above {
            above.check(DIRECTORY, if class == DIRECTORY { CREATE_SUBDIRECTORY } else { CREATE_OBJECT })?;
        }
        let Some(place) = self.secured() else { return Ok(()) };
        let mut place = place.lock();
        let Place::Here(now) = &mut *place else { return Ok(()) };
        let mut settled = now.as_deref().cloned().unwrap_or_else(|| Descriptor::new(Given::default(), class));
        if settled.by_default {
            let above = match &above {
                Some(above) => above.dacl.clone(),
                None => session.then(session_dacl),
            };
            let down = above.and_then(|dacl| dacl.handed_down(class, &settled.owner, &settled.group));
            settled.dacl = Some(down.unwrap_or_else(|| default_dacl().mapped(class)));
        }
        *now = Some(Arc::new(settled));
        Ok(())
    }

    /// 按名字打开的、名字已经有了又打开原来的：要这些（通用的还没换），给哪些（SD/named_open_modify、named_create_again）。
    /// 系统放的没有描述符，只给 `allowed` 里的（真 Windows 的 `\KnownDlls\ntdll.dll`：MAXIMUM_ALLOWED 给 2000F，要 1F 不给）
    pub(crate) fn open_with(&self, access: u32, allowed: u32) -> Result<u32, Status> {
        let Some(place) = self.secured() else {
            return if access & !allowed != 0 { Err(Status::ACCESS_DENIED) } else { Ok(access) };
        };
        let class = Class::of(self);
        let wanted = class.map(access);
        if wanted & !MAXIMUM_ALLOWED & !allowed != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        let given = match place.get()? {
            Some(descriptor) => descriptor.check(class, wanted),
            None => anyone(class, wanted),
        };
        given.map(|given| given & allowed)
    }

    /// 新建、有名字的要这些，给哪些（[`Class::specific`]）。ACCESS_SYSTEM_SECURITY 要特权（真 Windows 的 CreateEventExW 答 1314）
    pub(crate) fn new_with(&self, access: u32) -> Result<u32, Status> {
        if access & ACCESS_SYSTEM_SECURITY != 0 {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        Ok(Class::of(self).specific(access))
    }

    /// 复制句柄时要 `wanted`，源句柄有 `has`，新句柄给哪些（[`Class::duplicated`]）
    pub fn duplicated_access(&self, has: u32, wanted: u32) -> Result<u32, Status> {
        // 登记项的 KEY_WOW64_32KEY、KEY_WOW64_64KEY 是说看哪一边的，不是权限
        let views = if matches!(self, Object::Key(_)) { crate::registry::KEY_WOW64_VIEWS } else { 0 };
        let got = Class::of(self).duplicated(self.secured(), has, wanted & !views)?;
        // 总有描述符的几种：看审计的那张表要特权（DB/process_01000001、thread_、token_；作业的放在对象上，上面看过了）
        let always = matches!(self, Object::Process(_) | Object::Thread(_) | Object::Token(_));
        if always && got & !has & ACCESS_SYSTEM_SECURITY != 0 {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        Ok(got)
    }

    /// 交给别的进程、放进共用的表时带着的描述符，没有是空的（[`Secured::handed`]）
    pub fn handed_security(&self) -> Vec<u8> {
        self.secured().map_or_else(Vec::new, Secured::handed)
    }

    /// 别的进程交过来的：带着描述符的照样放上，没带的不动（共用的对象在表里那一项上）
    pub fn with_handed_security(self, bytes: &[u8]) -> Result<Object<H>, Status> {
        if bytes.is_empty() {
            return Ok(self);
        }
        let given = Given::read(&Handed(bytes), 0)?;
        Ok(self.secure(Some(given)))
    }
}

/// 交过来的描述符也照程序内存里的那样读：地址就是第几个字节
pub(crate) struct Handed<'a>(pub(crate) &'a [u8]);

impl Memory for Handed<'_> {
    fn read_i64(&self, at: u64) -> Option<i64> {
        let mut bytes = [0; 8];
        self.read(at, &mut bytes).then(|| i64::from_le_bytes(bytes))
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        let from = usize::try_from(at).ok();
        let found = from.and_then(|from| self.0.get(from..from.checked_add(out.len())?));
        found.map(|bytes| out.copy_from_slice(bytes)).is_some()
    }
    fn can_read(&self, at: u64, len: usize) -> bool {
        usize::try_from(at).ok().and_then(|from| self.0.get(from..from.checked_add(len)?)).is_some()
    }
    fn can_write(&self, _: u64, _: usize) -> bool {
        false
    }
    fn write(&self, _: u64, _: &[u8]) -> bool {
        false
    }
}

/// 文档「NtQuerySecurityObject」（winternl.h）：句柄、要哪几样、放在哪、多大、实际多大放在哪（一定要给，SD/query_null_need）。
/// 属主、组、DACL、标签要 READ_CONTROL（没有的 C0000022，什么都不写，SD/query_no_right_4），SACL 要 ACCESS_SYSTEM_SECURITY。
/// 放不下 C0000023，照样说要多大（SD/query_short）。
///
/// 进程、线程、令牌、文件、登记项没人动过时照 [`Object::usual`]
pub fn query<H: Host>(
    memory: &impl Memory,
    opened: Result<(Object<H>, u32), Status>,
    what: u32,
    at: u64,
    length: u32,
    need_at: u64,
) -> Status {
    let query = || {
        if !memory.can_write(need_at, 4) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let (object, access) = opened?;
        let needs = if what & SACL != 0 { ACCESS_SYSTEM_SECURITY } else { 0 }
            | if what & (OWNER | GROUP | DACL | LABEL) != 0 { READ_CONTROL } else { 0 };
        if access & needs != needs {
            return Err(Status::ACCESS_DENIED);
        }
        let bytes = match object.descriptor()? {
            Some(descriptor) => descriptor.bytes(what),
            // 没有描述符：只有头，标志只有「挨着放的」（SD/query_event_none_7）
            None => [1, 0, 0, 0x80].into_iter().chain([0; 16]).collect(),
        };
        if !memory.write(need_at, &(bytes.len() as u32).to_le_bytes()) {
            return Err(Status::ACCESS_VIOLATION);
        }
        if (length as usize) < bytes.len() {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        if memory.write(at, &bytes) {
            Ok(())
        } else {
            Err(Status::ACCESS_VIOLATION)
        }
    };
    query().err().unwrap_or(Status::SUCCESS)
}

/// 普通用户的程序是中等（文档「Mandatory Integrity Control」；SID 是 S-1-16-8192，掩码 1 是低的不能写高的，2 是不能读）
fn medium(mask: u32) -> Acl {
    Acl::new(vec![Ace::new(MANDATORY_LABEL, mask, &Sid::new(16, &[0x2000]))])
}

/// 文档「NtSetSecurityObject」（ntifs.h 公开文档「ZwSetSecurityObject」）：句柄、改哪几样、新的在哪。先看新的那个读不读得了、对不对
/// （SM/bad_* 的 set，对象没有描述符也先说这个），再看句柄的权限：DACL 要 WRITE_DAC（SD/set_no_right），属主、组、标签要
/// WRITE_OWNER。标签不能比程序自己的（`integrity`）高（C0000446，`TS/set_token_up`）。对象没有描述符的 C00000D7（SM/bad_none）。改了以后的看新的，已经有的句柄不变（SD/after_set_full）
pub fn set<H: Host>(
    memory: &impl Memory,
    opened: Result<(Object<H>, u32), Status>,
    what: u32,
    at: u64,
    integrity: u32,
    registry: &crate::registry::Registry,
) -> Status {
    let set = || {
        // ADR 0318、regshare.c 的 gone_guard：取程序给的字节不占账锁。已删的键仍先报错。
        let given = Given::read(memory, at);
        let edit = match &opened {
            Ok((Object::Key(open), _)) => Some(registry.prepare_security(open.key())?),
            _ => None,
        };
        let given = given?;
        let (object, access) = opened.as_ref().map_err(|error| *error)?;
        let needs = if what & DACL != 0 { WRITE_DAC } else { 0 }
            | if what & (OWNER | GROUP | LABEL) != 0 { WRITE_OWNER } else { 0 }
            | if what & SACL != 0 { ACCESS_SYSTEM_SECURITY } else { 0 };
        if access & needs != needs {
            return Err(Status::ACCESS_DENIED);
        }
        given.label_fits(what, integrity)?;
        let change = Change::new(Class::of(object), what, given)?;
        match (object, object.secured()) {
            (Object::File(file), None) => {
                let old = object.descriptor()?.ok_or(Status::NO_SECURITY_ON_OBJECT)?;
                crate::file::Storage::set_security(file.storage(), &change.apply(&old).whole())
            }
            (_, Some(place)) => {
                if let Some(mut edit) = edit {
                    // 登记项的描述符只在本地和账上。先把副本写全，再替换，期间不放账锁。
                    let old = object.descriptor()?.ok_or(Status::NO_SECURITY_ON_OBJECT)?;
                    let new = change.apply(&old);
                    edit.record(new.whole())?;
                    *place.lock() = Place::Here(Some(Arc::new(new)));
                    return Ok(());
                }
                object.descriptor()?;
                place.change(&change, object.usual())
            }
            // 别的进程的还没做
            (_, None) => Err(Status::NOT_IMPLEMENTED),
        }
    };
    set().err().unwrap_or(Status::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::{FakeShelf, Store};
    fn given(dacl: Option<Option<Acl>>) -> Option<Given> {
        Some(Given { dacl, ..Given::default() })
    }
    fn acl(aces: &[(u8, u32, &Sid)]) -> Option<Option<Acl>> {
        Some(Some(Acl::new(aces.iter().map(|&(kind, mask, sid)| Ace::new(kind, mask, sid)).collect())))
    }
    /// 一个事件
    struct Made(Secured);
    impl Made {
        fn duplicated_access(&self, has: u32, wanted: u32) -> Result<u32, Status> {
            EVENT.duplicated(Some(&self.0), has, wanted)
        }
    }
    fn event(given: Option<Given>) -> Made {
        let place = Secured::default();
        place.assign(EVENT, given);
        Made(place)
    }
    const DENIED_: Result<u32, Status> = Err(Status::ACCESS_DENIED);

    /// SD/event_none_*、event_empty_*、section_generic_read_00000006、SM/event_*
    #[test]
    fn more_rights_than_the_source_are_checked_against_the_descriptor() {
        let sync = 0x10_0000;
        let free = event(None);
        for (wanted, got) in [(2, 2), (0x1F_0003, 0x1F_0003), (0x8000_0000, 0x2_0001), (0x2000_0000, 0x12_0000)] {
            assert_eq!(free.duplicated_access(sync, wanted), Ok(got));
        }
        assert_eq!(free.duplicated_access(sync, 0x0200_0000), Ok(0), "MAXIMUM_ALLOWED 换不来");
        assert_eq!(free.duplicated_access(sync, 0x00FF_FFFF), DENIED_, "哪种对象都没有的位");
        assert_eq!(free.duplicated_access(sync, 0x0100_0000), Ok(0x0100_0000));
        let empty = event(given(acl(&[])));
        for wanted in [1, 2, 3, 0x10_0002, 0x1F_0003, 0x8_0000, 0x4000_0000] {
            assert_eq!(empty.duplicated_access(sync, wanted), DENIED_, "{wanted:x}");
        }
        assert_eq!(empty.duplicated_access(sync, sync), Ok(sync), "源句柄有的");
        assert_eq!(empty.duplicated_access(sync, 0x6_0000), Ok(0x6_0000), "属主");
        assert_eq!(empty.duplicated_access(3, 2), Ok(2));
        assert_eq!(empty.duplicated_access(sync, 0x0100_0000), Err(Status::PRIVILEGE_NOT_HELD));
        // 源句柄有 2、描述符准 1：3 整个去看，不给
        let me = &crate::token::identity().user;
        let one = event(given(acl(&[(ALLOWED, 1, me)])));
        assert_eq!((one.duplicated_access(2, 1), one.duplicated_access(2, 3)), (Ok(1), DENIED_));
        // 空指针：谁都准
        assert_eq!(event(given(Some(None))).duplicated_access(0, 0x1F_0003), Ok(0x1F_0003));
        // 没说 DACL 的照默认的：这个用户都行
        assert_eq!(event(given(None)).duplicated_access(0, 0x1F_0003), Ok(0x1F_0003));
    }

    /// 真 Windows（Server 2025，tools/nt-answers/chromium/secname2.c 的 `dup_strange`）：这类对象没有的位不给，保留的位拒绝。
    /// 事件、共享内存没有描述符，作业是默认的那个
    #[test]
    fn bits_a_class_does_not_have_are_dropped() {
        let mutant = Class::of::<crate::bare::Bare<crate::bare::NoProcess>>(&Object::Mutant(crate::Mutant::new(false)));
        let timer = Class { name: "Timer", ..EVENT };
        for (class, short, all, system) in [
            (EVENT, 3, 0x1F_0003, 0x100_0002),
            (mutant, 1, 0x1F_0001, 0x100_0000),
            (timer, 3, 0x1F_0003, 0x100_0002),
            (SECTION, 0x1F, 0x1F_001F, 0x100_0002),
        ] {
            for (wanted, got) in [(0xFFFF, short), (0x1F_FFFF, all), (0x100_0002, system), (0x200_0000, 0)] {
                assert_eq!(class.duplicated(None, 0x10_0000, wanted), Ok(got), "{} {wanted:x}", class.name);
            }
            for wanted in [0x20_0000, 0x40_0000, 0x80_0000, 0xFF_FFFF, 0xC00_0000] {
                assert_eq!(class.duplicated(None, 0x10_0000, wanted), DENIED_, "{} {wanted:x}", class.name);
            }
        }
        let job = Secured::default();
        job.assign(JOB, given(None));
        let ask = |wanted| JOB.duplicated(Some(&job), 0x10_0000, wanted);
        assert_eq!((ask(0xFFFF), ask(0x1F_FFFF)), (Ok(0x3F), Ok(0x1F_003F)));
        assert_eq!((ask(0x100_0002), ask(0x40_0000)), (Err(Status::PRIVILEGE_NOT_HELD), DENIED_));
    }

    /// SD/section_deny_write_*、section_allow_first_*、section_guests_*：一条条按次序看
    #[test]
    fn the_first_matching_entry_wins() {
        let (me, everyone, guests) = (&crate::token::identity().user, &Sid::new(1, &[0]), &Sid::new(5, &[32, 546]));
        let denied = event(given(acl(&[(DENIED, 2, me), (ALLOWED, 0x1F_0003, everyone)])));
        assert_eq!((denied.duplicated_access(0, 1), denied.duplicated_access(0, 2)), (Ok(1), DENIED_));
        let allowed = event(given(acl(&[(ALLOWED, 0x1F_0003, everyone), (DENIED, 2, me)])));
        assert_eq!(allowed.duplicated_access(0, 2), Ok(2));
        let others = event(given(acl(&[(ALLOWED, 3, guests)])));
        assert_eq!(others.duplicated_access(0, 1), DENIED_);
        let mut inherit = Acl::new(vec![Ace::new(ALLOWED, 3, me)]);
        inherit.aces[0].flags = INHERIT_ONLY;
        assert_eq!(event(given(Some(Some(inherit)))).duplicated_access(0, 1), DENIED_, "只给下级用的");
    }

    /// 交给别的进程、再读回来，还是那个；程序给的坏的照 SM/bad_*
    #[test]
    fn descriptors_read_back_and_bad_ones_are_refused() {
        let me = &crate::token::identity().user;
        let object = event(given(acl(&[(ALLOWED, 0x8000_0000, me), (0x77, 5, me)])));
        let bytes = object.0.handed();
        let there = event(Some(Given::read(&Handed(&bytes), 0).unwrap()));
        assert_eq!(there.0.handed(), bytes);
        assert_eq!(there.duplicated_access(0, 0x2_0001), Ok(0x2_0001), "通用权限换过了");
        assert_eq!(event(None).0.handed(), Vec::<u8>::new());

        let good = {
            let mut bytes = vec![1, 0, 4, 0x80];
            bytes.extend([0, 0, 0, 20].iter().flat_map(|v: &u32| v.to_le_bytes()));
            bytes.extend(Acl::new(vec![Ace::new(ALLOWED, 1, me)]).bytes());
            bytes
        };
        let read = |change: &dyn Fn(&mut Vec<u8>)| {
            let mut bytes = good.clone();
            change(&mut bytes);
            Given::read(&Handed(&bytes), 0).map(|_| ())
        };
        assert_eq!(read(&|_| ()), Ok(()));
        assert_eq!(read(&|b| b[0] = 2), Err(Status::UNKNOWN_REVISION));
        assert_eq!(read(&|b| b[16] = 0xF0), Err(Status::ACCESS_VIOLATION));
        assert_eq!(read(&|b| b[20] = 1), Err(Status::INVALID_ACL), "表的版本");
        assert_eq!(read(&|b| b[22] = 4), Err(Status::INVALID_ACL), "表比头还小");
        assert_eq!(read(&|b| b[30] = 0), Err(Status::INVALID_ACL), "条目长 0");
        assert_eq!(read(&|b| b[30] = 200), Err(Status::INVALID_ACL), "条目伸出去");
        assert_eq!(read(&|b| b[36] = 3), Err(Status::INVALID_ACL), "SID 的版本");
        assert_eq!(read(&|b| b[28] = 0x77), Ok(()), "不认识的种类");
        assert_eq!(read(&|b| b[4] = 20), Err(Status::INVALID_SID), "属主指着表");
        assert_eq!(Given::read(&Handed(&[]), 1), Err(Status::DATATYPE_MISALIGNMENT));
    }

    /// SD/set_empty、after_set_*、after_null_*、SM/bad_none
    #[test]
    fn a_new_dacl_counts_from_now_on() {
        let me = &crate::token::identity().user;
        let empty = || Given { owner: Some(me.clone()), ..given(acl(&[])).unwrap() };
        let change = |object: &Made, what, given| object.0.change(&Change::new(EVENT, what, given)?, None);
        assert_eq!(change(&event(None), DACL, empty()), Err(Status::NO_SECURITY_ON_OBJECT));
        let object = event(given(None));
        assert_eq!(object.duplicated_access(0, 2), Ok(2));
        assert_eq!(change(&object, OWNER, empty()), Ok(()));
        assert_eq!(object.duplicated_access(0, 2), Ok(2), "只改属主");
        assert_eq!(change(&object, DACL, empty()), Ok(()));
        assert_eq!(object.duplicated_access(0, 2), DENIED_);
        assert_eq!(object.duplicated_access(0x1F_0003, 2), Ok(2), "已经有的不变");
        assert_eq!(change(&object, DACL, given(Some(None)).unwrap()), Ok(()));
        assert_eq!(object.duplicated_access(0, 2), Ok(2));
        // 说要改 DACL 却没给的是去掉：谁都准（chromium/sdbits.c 的 `no_dacl`）；属主、组没给的不行（`no_owner`、`no_group`）
        assert_eq!((change(&object, DACL, empty()), object.duplicated_access(0, 2)), (Ok(()), DENIED_));
        assert_eq!((change(&object, DACL, Given::default()), object.duplicated_access(0, 2)), (Ok(()), Ok(2)));
        for what in [OWNER, GROUP, OWNER | DACL] {
            assert_eq!(change(&object, what, Given::default()), Err(Status::INVALID_SECURITY_DESCR));
        }
    }

    /// 哪几位记着（chromium/sdbits.c）：「不准改」总记着；「是继承来的」设的时候连着要求一起说才记，建的时候给的不记；
    /// 改属主不动 DACL 的位。表后面空着的留着，只往下传的条目不换
    #[test]
    fn the_bits_and_room_of_a_dacl_are_kept_like_windows() {
        let world = Sid::new(1, &[0]);
        let with = |control| Given { control, ..Given::everyone(0x1000_0000) };
        let control = |descriptor: &Descriptor| u16::from_le_bytes(descriptor.bytes(DACL)[2..4].try_into().unwrap());
        let old = Descriptor::new(Given::default(), EVENT);
        for (given, set, made) in [
            (SE_DACL_PRESENT, 0x8004, 0x8004),
            (SE_DACL_PROTECTED, 0x9004, 0x9004),
            (SE_DACL_AUTO_INHERITED, 0x8004, 0x8004),
            (SE_DACL_AUTO_INHERIT_REQ, 0x8004, 0x8004),
            (SE_DACL_AUTO_INHERIT_REQ | SE_DACL_AUTO_INHERITED, 0x8404, 0x8004),
            (SE_DACL_PROTECTED | SE_DACL_AUTO_INHERIT_REQ | SE_DACL_AUTO_INHERITED, 0x9404, 0x9004),
        ] {
            let changed = Change::new(EVENT, DACL, with(given)).unwrap().apply(&old);
            assert_eq!((control(&changed), control(&Descriptor::new(with(given), EVENT))), (set, made), "{given:x}");
            let owner = Given { owner: Some(world.clone()), ..Given::default() };
            let owned = Change::new(EVENT, OWNER, owner).unwrap().apply(&changed);
            assert_eq!((control(&owned), Descriptor::read_back(&changed.whole())), (set, Some(changed.clone())));
        }
        let down = Ace { flags: INHERIT_ONLY | 3, ..Ace::new(ALLOWED, 0x1000_0000, &world) };
        let both = Ace { flags: 3, ..Ace::new(ALLOWED, 0x1000_0000, &world) };
        let list = Acl { room: vec![7; 20], ..Acl::new(vec![down, both, Ace::new(DENIED, 0xFF_FFFF, &world)]) };
        let list = Acl::parse(&list.bytes()).unwrap().mapped(EVENT);
        let masks: Vec<u32> = list.aces.iter().map(|ace| ace.rule().unwrap().0).collect();
        assert_eq!((masks, list.room.len()), (vec![0x1000_0000, 0x1F_0003, 0x1F_0003], 20));
        // 标签那张重新拼过，不留（`TS/token_after`：给了 100 个字节的，查出来是 48）
        let label = Given { sacl: Some(Some(Acl { room: vec![0; 72], ..medium(1) })), ..Given::default() };
        assert_eq!(Descriptor::new(label, EVENT).bytes(LABEL).len(), 48);
    }

    /// `NtSetSecurityObject/generic_*`：通用的四样各换成哪些，全开的只剩这类对象有的
    #[test]
    fn generic_rights_in_a_list_become_the_objects_own() {
        let kind = |name, generic| class(name, generic);
        for (class, masks) in [
            (EVENT, [0x2_0001, 0x2_0002, 0x12_0000, 0x1F_0003, 0x1F_0003]),
            (SECTION, [0x2_0005, 0x2_0002, 0x2_0008, 0xF_001F, 0xF_001F]),
            (FILE, [0x12_0089, 0x12_0116, 0x12_00A0, 0x1F_01FF, 0x1F_01FF]),
            (
                kind("Process", [0x2_1410, 0x2_3BEA, 0x12_1001, 0x1F_FFFF]),
                [0x2_0410, 0x2_0BEA, 0x12_1001, 0x1F_FFFF, 0x1F_FFFF],
            ),
            (
                kind("Thread", [0x2_0848, 0x2_1437, 0x12_1800, 0x1F_FFFF]),
                [0x2_0048, 0x2_0437, 0x12_1800, 0x1F_FFFF, 0x1F_FFFF],
            ),
        ] {
            for (mask, want) in [0x8000_0000, 0x4000_0000, 0x2000_0000, 0x1000_0000, 0xFF_FFFF].into_iter().zip(masks) {
                let list = Acl::allowing(&[(mask, &Sid::new(1, &[0]))]).mapped(class);
                assert_eq!(list.aces[0].rule().unwrap().0, want, "{} {mask:x}", class.name);
            }
        }
        // 只准「查」的，「有限的查」也给
        let process = kind("Process", [0x2_1410, 0x2_3BEA, 0x12_1001, 0x1F_FFFF]);
        let one = Descriptor::new(Given::everyone(0x8000_0000), process);
        assert_eq!(one.check(process, 0x1400), Ok(0x1400));
    }

    /// 没人动过的文件、登记项（`NtQuerySecurityObject/file`、`/file_label`、`/nul`、`/key`、`/machine_key`）
    #[test]
    fn untouched_files_and_keys_have_the_usual_ones() {
        use crate::file::{File, Kind, Storage, Stream};
        struct Blank;
        #[rustfmt::skip]
        impl Storage for Blank {
            fn write_here(&self, _: u64, _: u32) -> Result<(), Status> { Err(Status::NOT_IMPLEMENTED) }
            fn write_at(&self, _: u64, _: u32, _: u64) -> Result<(), Status> { Err(Status::NOT_IMPLEMENTED) }
            fn append(&self, _: u64, _: u32) -> Result<(), Status> { Err(Status::NOT_IMPLEMENTED) }
            fn set_position(&self, _: u64) {}
            fn position(&self) -> u64 { 0 }
            fn read_here(&self, _: u64, _: u32) -> Result<u32, Status> { Err(Status::NOT_IMPLEMENTED) }
            fn read_at(&self, _: u64, _: u32, _: u64) -> Result<u32, Status> { Err(Status::NOT_IMPLEMENTED) }
        }
        let of = |kind| usual::file(&File::new(Blank, kind), FILE);
        let control = |d: &Descriptor, what| u16::from_le_bytes(d.bytes(what)[2..4].try_into().unwrap());
        let (disk, folder) = (of(Kind::Disk { keeps_position: true }), of(Kind::Folder));
        assert_eq!((control(&disk, 7), control(&disk, LABEL)), (0x8004, 0x8800));
        let flags = |d: &Descriptor| d.dacl.as_ref().unwrap().aces.iter().map(|ace| ace.flags).collect::<Vec<_>>();
        assert_eq!((flags(&disk), flags(&folder)), (vec![0; 3], vec![3; 3]));
        let null = of(Kind::Stream(Stream::Null));
        assert_eq!((flags(&null).len(), null.group), (4, Sid::new(5, &[18])));
        assert_eq!(of(Kind::Stream(Stream::Pipe)), Descriptor::new(Given::default(), FILE));
        let path = |path: &str| usual::key(&path.encode_utf16().collect::<Vec<_>>());
        let (mine, machine) = (path("\\Registry\\User\\S-1-5-21"), path("\\REGISTRY\\MACHINE\\Software"));
        assert_eq!((control(&mine, 7), control(&machine, 7)), (0x9004, 0x9404));
        assert_eq!((mine.owner, machine.owner), (Sid::new(5, &[18]), Sid::new(5, &[32, 544])));
    }

    /// `TS/set_token_up` 这些：标签不能比自己高，没说要改标签的不看
    #[test]
    fn a_label_is_not_above_the_one_who_sets_it() {
        let given = |level| {
            let label = Acl::new(vec![Ace::new(MANDATORY_LABEL, 1, &Sid::new(16, &[level]))]);
            Given { sacl: Some(Some(label)), ..Given::default() }
        };
        let fits = |level, what| given(level).label_fits(what, 0x2000);
        assert_eq!((fits(0x1000, LABEL), fits(0x2000, LABEL)), (Ok(()), Ok(())));
        assert_eq!(fits(0x2001, LABEL), Err(Status::INVALID_LABEL));
        assert_eq!((fits(0x3000, DACL), Given::default().label_fits(LABEL, 0)), (Ok(()), Ok(())));
    }

    /// 进程、令牌没人动过时有系统给的那份：头一回改从它改起，没说要改的不动
    #[test]
    fn the_first_change_starts_from_the_usual_one() {
        let place = Secured::default();
        let class = class("Token", crate::token::GENERIC);
        let new = || Descriptor::new(Given::default(), class);
        let usual = || Descriptor { label: Some(medium(1)), label_inherited: true, ..new() };
        let given = Given { sacl: Some(Some(medium(3))), ..Given::default() };
        assert_eq!(place.change(&Change::new(class, LABEL, given).unwrap(), Some(usual())), Ok(()));
        let now = place.get().unwrap().unwrap();
        assert_eq!(*now, Descriptor { label: Some(medium(3)), by_default: false, ..new() });
        assert_eq!(
            (now.bytes(LABEL)[2..4].to_vec(), usual().bytes(LABEL)[2..4].to_vec()),
            (vec![0x10, 0x80], vec![0x10, 0x88])
        );
        assert_eq!(now.bytes(OWNER | GROUP | DACL), usual().bytes(OWNER | GROUP | DACL));
    }

    /// DB/*：一位一位要
    #[test]
    fn rights_the_kind_does_not_have_are_dropped() {
        let sync = SYNCHRONIZE;
        let mutex = class("Mutant", [0x2_0001, 0x2_0000, 0x12_0000, 0x1F_0001]);
        let ask = |class: &Class, has, wanted| class.duplicated(None, has, wanted);
        assert_eq!(ask(&mutex, sync, 0x10_0002), Ok(sync));
        assert_eq!(ask(&mutex, sync, 0x10_FFFF), Ok(0x10_0001));
        assert_eq!(ask(&mutex, sync, 0x8000_0002), Ok(0x2_0001));
        for strange in [0x20_0001, 0x3F_0001, 0x180_0000, 0x400_0001] {
            assert_eq!(ask(&mutex, sync, strange), DENIED_, "{strange:x}");
        }
        let (token, key) = (class("Token", crate::token::GENERIC), class("Key", [0, 0, 0, 0xF_003F]));
        assert_eq!((ask(&token, 8, 0x10_0002), ask(&token, 8, 0xF_01FF)), (DENIED_, Ok(0xF_01FF)));
        assert_eq!(ask(&key, 0xF_003F, sync), DENIED_);
        // 只能变少的：要的正好都是没有的位，等于什么都没要
        assert_eq!((ask(&FILE, sync, 0x200), ask(&FILE, sync, 1)), (Ok(0), DENIED_));
        // DB/mutex_ffff_*：描述符只准低 16 位，SYNCHRONIZE 源句柄有
        let place = Secured::default();
        place.assign(mutex, given(acl(&[(ALLOWED, 0xFFFF, &Sid::new(1, &[0]))])));
        assert_eq!(mutex.duplicated(Some(&place), sync, 0x10_0002), Ok(sync));
        assert_eq!(mutex.duplicated(Some(&place), sync, 0x10_FFFF), DENIED_);
        let process = class("Process", [0x2_1410, 0x2_3BEA, 0x12_1001, 0x1F_FFFF]);
        let thread = class("Thread", [0x2_0848, 0x2_1437, 0x12_1800, 0x1F_FFFF]);
        let bits =
            |class: &Class| (0..16).filter(|i| ask(class, sync, 1 << i) != Ok(1 << i)).fold(0, |all, i| all | 1 << i);
        assert_eq!((bits(&process), bits(&thread)), (0x600, 0x62));
        assert_eq!(ask(&thread, sync, 0x10_0002), Ok(0x10_1002));
    }

    type Bare = crate::bare::Bare<crate::bare::NoProcess>;
    use crate::bare::Block;
    use crate::handles::{Handle, Handles};
    use crate::names::{Kind, Name, Names, OBJ_OPENIF};
    const KINDS: [(&str, Kind, u32); 6] = [
        ("event", Kind::Event, 0x1F_0003),
        ("mutex", Kind::Mutant, 0x1F_0001),
        ("semaphore", Kind::Semaphore, 0x1F_0003),
        ("section", Kind::Section, 0xF_001F),
        ("job", Kind::Job, 0x1F_003F),
        ("timer", Kind::Timer, 0x1F_0003),
    ];
    const SESSION: &str = "\\Sessions\\1\\BaseNamedObjects\\";

    /// 一个进程：句柄和名字树
    #[derive(Default)]
    struct One {
        handles: Handles<Object<Bare>>,
        names: Names<Bare>,
    }
    impl One {
        /// 和别的进程看同一张表
        fn at(slot: u32, store: &'static Store) -> One {
            let one = One::default();
            one.names.share_with(FakeShelf::leak(slot, store));
            one
        }
        fn fresh(kind: Kind, given: Option<Given>) -> Object<Bare> {
            let object = match kind {
                Kind::Event => Object::Event(Arc::default()),
                Kind::Mutant => Object::Mutant(crate::Mutant::new(false)),
                Kind::Semaphore => Object::Semaphore(Arc::new(crate::Semaphore::new(0, 9).unwrap())),
                Kind::Section => Object::Section(Arc::new(crate::section::Section::for_test(Block, 4096, 4, false))),
                Kind::Timer => Object::Timer(Arc::new(crate::timer::Timer::new(false))),
                Kind::Directory => Object::Directory(Arc::new(crate::names::Directory::made())),
                Kind::Link => Object::Link(Arc::new(crate::link::Link::new("\\BaseNamedObjects"))),
                _ => Object::Job(Arc::default()),
            };
            object.secure(given)
        }
        fn make(&self, kind: Kind, given: Option<Given>, path: &str, access: u32) -> Result<(Handle, Status), Status> {
            let name = Name::absolute(path, OBJ_OPENIF);
            self.names.insert(&self.handles, &name, One::fresh(kind, given), access)
        }
        /// 打开的句柄有哪些权限
        fn open(&self, kind: Kind, path: &str, access: u32) -> Result<u32, Status> {
            let handle = self.names.open(&self.handles, &Name::absolute(path, 0), kind, access)?;
            Ok(self.close(handle))
        }
        fn close(&self, handle: Handle) -> u32 {
            let access = self.handles.get(handle).unwrap().access;
            assert_eq!(self.handles.close(handle), Status::SUCCESS);
            access
        }
        /// 查出来的：标志、属主、DACL 的一条条
        fn look(&self, handle: Handle) -> (u16, Option<Sid>, Vec<(u8, u32, Sid)>) {
            let opened = self.handles.get(handle).map(|o| (o.object, u32::MAX));
            let page = Page::default();
            assert_eq!(query(&page, opened, OWNER | GROUP | DACL, 0, 1000, 1000), Status::SUCCESS);
            let bytes = page.0.borrow().clone();
            let given = Given::read(&Handed(&bytes), 0).unwrap();
            let aces = given.dacl.flatten().map_or_else(Vec::new, |acl| acl.aces);
            let aces = aces.iter().map(|ace| ace.rule().map(|(mask, sid)| (ace.kind, mask, sid)).unwrap()).collect();
            (u16::from_le_bytes([bytes[2], bytes[3]]), given.owner, aces)
        }
        fn set_dacl(&self, handle: Handle, dacl: Option<Acl>) -> Status {
            let object = self.handles.get(handle).unwrap().object;
            let new = Descriptor::new(Given { dacl: Some(dacl), ..Given::default() }, Class::of(&object));
            set(
                &Handed(&new.bytes(DACL)),
                Ok((object, u32::MAX)),
                DACL,
                0,
                0x2000,
                &crate::registry::Registry::new("S-1-5-21-1"),
            )
        }
    }
    /// 程序的一页内存
    struct Page(std::cell::RefCell<Vec<u8>>);
    impl Default for Page {
        fn default() -> Page {
            Page(vec![0; 4096].into())
        }
    }
    impl Memory for Page {
        fn read_i64(&self, _: u64) -> Option<i64> {
            None
        }
        fn read(&self, _: u64, _: &mut [u8]) -> bool {
            false
        }
        fn can_read(&self, _: u64, _: usize) -> bool {
            false
        }
        fn can_write(&self, at: u64, len: usize) -> bool {
            at as usize + len <= 4096
        }
        fn write(&self, at: u64, bytes: &[u8]) -> bool {
            self.0.borrow_mut()[at as usize..at as usize + bytes.len()].copy_from_slice(bytes);
            true
        }
    }
    fn everyone() -> Sid {
        Sid::new(1, &[0])
    }

    /// 真 Windows（Server 2025）：有名字的总有描述符，会话目录里是 SYSTEM、这个用户、这次登录，三条都是全部；
    /// `Global\` 里的、没名字又没说 DACL 的照令牌默认的；没名字又没给的只有作业有
    #[test]
    fn named_objects_always_have_a_descriptor() {
        let me = crate::token::identity();
        let system = Sid::new(5, &[18]);
        for (what, kind, all) in KINDS {
            let one = One::default();
            let session = vec![(0, all, system.clone()), (0, all, me.user.clone()), (0, all, me.logon.clone())];
            let token = vec![(0, all, me.user.clone()), (0, all, Sid::new(5, &[32, 544])), (0, all, system.clone())];
            let no_dacl = || Some(Given::default());
            for (given, path, dacl) in [
                (None, format!("{SESSION}none"), &session),
                (no_dacl(), format!("{SESSION}no-dacl"), &session),
                (None, "\\BaseNamedObjects\\none".into(), &token),
                (no_dacl(), "\\BaseNamedObjects\\no-dacl".into(), &token),
            ] {
                let (handle, _) = one.make(kind, given, &path, 0x1000_0000).unwrap();
                assert_eq!(one.look(handle), (0x8004, Some(me.user.clone()), dacl.clone()), "{what} {path}");
                assert_eq!(one.set_dacl(handle, None), Status::SUCCESS, "{what}");
                assert_eq!(one.look(handle).2, []);
            }
            let bare = one.handles.insert(One::fresh(kind, None), all);
            if kind == Kind::Job {
                assert_eq!(one.look(bare), (0x8004, Some(me.user.clone()), token.clone()));
                assert_eq!(one.set_dacl(bare, None), Status::SUCCESS);
            } else {
                assert_eq!(one.look(bare), (0x8000, None, vec![]), "{what}");
                assert_eq!(one.set_dacl(bare, None), Status::NO_SECURITY_ON_OBJECT, "{what}");
            }
            let bare = one.handles.insert(One::fresh(kind, no_dacl()), all);
            assert_eq!(one.look(bare).2, token, "{what}");
        }
    }

    /// 真 Windows（Server 2025，chromium/secdirs.c 的 `dir_*`、`inside_*`、`deeper_*`）：在会话目录里建一个目录，写着第一样；再在它里头建
    /// 事件、目录、链接，在里头的目录里建事件。各得到哪几条：种类.标志.掩码.谁（`T` 是令牌默认的三条，`-` 是建不了）
    const DOWN: &str = "\
none|0.0.F000F.S 0.B.10000000.S 0.0.F000F.M 0.B.10000000.O 0.0.F000F.L 0.B.10000000.L 0.2.3.W|0.0.1F0003.S 0.0.1F0003.M 0.0.1F0003.L|=|\
0.0.F0001.S 0.0.F0001.M 0.0.F0001.L|0.0.1F0003.S 0.0.1F0003.M 0.0.1F0003.L
null||T|T|T|T
0.0.10000000.W|0.0.F000F.W|T|T|T|T
0.3.10000000.W|0.3.F000F.W|0.0.F0003.W|=|0.0.F0001.W|0.0.F0003.W
0.2.10000000.W 0.1.80000000.W|0.2.F000F.W 0.1.20003.W|0.0.20003.W|0.2.F000F.W 0.9.20003.W|0.0.20001.W|0.0.20003.W
0.B.10000000.W 0.0.10000000.W|0.B.10000000.W 0.0.F000F.W|0.0.1F0003.W|0.0.F000F.W 0.B.10000000.W|0.0.F0001.W|0.0.1F0003.W
0.7.10000000.W|0.7.F000F.W|0.0.F0003.W|0.0.F000F.W|0.0.F0001.W|T
0.3.10000000.O 0.0.10000000.W|0.3.F000F.O 0.0.F000F.W|0.0.F0003.M|0.0.F000F.M 0.B.F000F.O|0.0.F0001.M|0.0.F0003.M
0.B.10000000.G 0.0.10000000.W|0.B.10000000.G 0.0.F000F.W|0.0.1F0003.P|0.0.F000F.P 0.B.10000000.G|0.0.F0001.P|0.0.1F0003.P
1.3.2.W 0.3.10000000.W|1.3.2.W 0.3.F000F.W|1.0.2.W 0.0.F0003.W|=|0.0.F0001.W|1.0.2.W 0.0.F0003.W
0.B.20001.W 0.0.10000000.W|0.B.20001.W 0.0.F000F.W|0.0.20001.W|0.3.20001.W|0.0.20001.W|-
0.1.10000000.O 0.0.10000000.W|0.1.F000F.O 0.0.F000F.W|0.0.F0003.M|0.9.F000F.O|0.0.F0001.M|-";

    #[test]
    fn what_a_directory_hands_down() {
        let me = crate::token::identity();
        let who = |letter: &str| match letter {
            "W" => everyone(),
            "S" => Sid::new(5, &[18]),
            "O" => Sid::new(3, &[0]),
            "G" => Sid::new(3, &[1]),
            "M" => me.user.clone(),
            "P" => me.group.clone(),
            _ => me.logon.clone(),
        };
        let aces = |text: &str| -> Vec<Ace> {
            let ace = |text: &str| {
                let [kind, flags, mask, sid] = text.split('.').collect::<Vec<_>>()[..] else { panic!("{text}") };
                let number = |text| u32::from_str_radix(text, 16).unwrap();
                Ace { flags: number(flags) as u8, ..Ace::new(number(kind) as u8, number(mask), &who(sid)) }
            };
            text.split_whitespace().map(ace).collect()
        };
        for row in DOWN.lines() {
            let one = One::default();
            let [given, own, event, inner, link, deeper] = row.split('|').collect::<Vec<_>>()[..] else {
                panic!("{row}")
            };
            let given = match given {
                "none" => None,
                "null" => Some(Given { dacl: Some(None), ..Given::default() }),
                text => Some(Given { dacl: Some(Some(Acl::new(aces(text)))), ..Given::default() }),
            };
            let look = |kind, given, path: &str| {
                let (handle, _) = one.make(kind, given, &format!("{SESSION}{path}"), 0x0200_0000)?;
                let descriptor = one.handles.get(handle).unwrap().object.descriptor().unwrap().unwrap();
                Ok(descriptor.dacl.map_or_else(Vec::new, |acl| acl.aces))
            };
            let same = |what: &str, got: Result<Vec<Ace>, Status>, want: &str, class: Class| match want {
                "-" => assert_eq!(got, Err(Status::ACCESS_DENIED), "{row} {what}"),
                "T" => assert_eq!(got, Ok(default_dacl().mapped(class).aces), "{row} {what}"),
                want => assert_eq!(got, Ok(aces(want)), "{row} {what}"),
            };
            same("目录", look(Kind::Directory, given, "room"), own, DIRECTORY);
            same("事件", look(Kind::Event, None, "room\\event"), event, EVENT);
            same("没说 DACL 的事件", look(Kind::Event, Some(Given::default()), "room\\no-dacl"), event, EVENT);
            same(
                "里头的目录",
                look(Kind::Directory, None, "room\\sub"),
                if inner == "=" { own } else { inner },
                DIRECTORY,
            );
            same("链接", look(Kind::Link, None, "room\\link"), link, Class::of(&One::fresh(Kind::Link, None)));
            same("再里头的事件", look(Kind::Event, None, "room\\sub\\event"), deeper, EVENT);
            // 程序给了 DACL 的就是它
            let said = Some(Given { dacl: Some(Some(Acl::new(aces("0.0.80000000.W")))), ..Given::default() });
            same("自己说的", look(Kind::Event, said, "room\\said"), "0.0.20001.W", EVENT);
        }
        // 没名字的目录也有一份，照令牌默认的；放在 `Global\` 里的也是；系统放的还没做
        let one = One::default();
        let bare = One::fresh(Kind::Directory, None);
        assert_eq!(bare.descriptor().unwrap().unwrap().dacl, Some(default_dacl().mapped(DIRECTORY)));
        let (global, _) = one.make(Kind::Directory, None, "\\BaseNamedObjects\\room", 1).unwrap();
        let global = one.handles.get(global).unwrap().object;
        assert_eq!(global.descriptor().unwrap().unwrap().dacl, Some(default_dacl().mapped(DIRECTORY)));
        let kept = one.names.open(&one.handles, &Name::absolute("\\BaseNamedObjects", 0), Kind::Directory, 1).unwrap();
        assert_eq!(one.handles.get(kept).unwrap().object.descriptor(), Err(Status::NOT_IMPLEMENTED));
    }

    /// 真 Windows（同上的 `shut`、`right_*`、`later`）：在里头建要目录的 DACL 准，建目录、建别的各要一样；走过它、打开里头的不看。
    /// 名字已经有了的先算有了，别的进程看到的一样
    #[test]
    fn creating_inside_needs_the_directorys_leave() {
        let store: &'static Store = Box::leak(Box::default());
        let (a, b) = (One::at(1, store), One::at(2, store));
        let only = |mask| acl(&[(ALLOWED, mask, &everyone())]);
        const REFUSED: Result<(), Status> = Err(Status::ACCESS_DENIED);
        for (mask, event, directory) in [
            (1, REFUSED, REFUSED),
            (2, REFUSED, REFUSED),
            (4, Ok(()), REFUSED),
            (6, Ok(()), REFUSED),
            (8, REFUSED, Ok(())),
        ] {
            let room = format!("{SESSION}room-{mask}");
            a.make(Kind::Directory, given(only(0x1000_0000)), &room, 0xF_000F).unwrap();
            a.make(Kind::Event, None, &format!("{room}\\early"), 0x1F_0003).unwrap();
            let (handle, _) = a.make(Kind::Directory, None, &room, WRITE_DAC).unwrap();
            assert_eq!(a.set_dacl(handle, only(mask).unwrap()), Status::SUCCESS);
            for (who, one) in [("自己", &a), ("别的进程", &b)] {
                let new =
                    |kind, last: &str| one.make(kind, None, &format!("{room}\\{who}-{last}"), 0xF_0001).map(|_| ());
                assert_eq!(new(Kind::Event, "event"), event, "{mask} {who}");
                assert_eq!(new(Kind::Directory, "sub"), directory, "{mask} {who}");
                // 已经有的：打开原来的，看的是它自己的描述符
                let early = format!("{room}\\early");
                assert_eq!(one.open(Kind::Event, &early, 0x1F_0003), Ok(0x1F_0003), "{mask} {who}");
                let again = one.make(Kind::Event, None, &early, 0x1F_0003).map(|(_, status)| status);
                assert_eq!(again, Ok(Status::OBJECT_NAME_EXISTS), "{mask} {who}");
                assert_eq!(one.open(Kind::Directory, &room, 0xF_000F), Err(Status::ACCESS_DENIED), "{mask} {who}");
                assert_eq!(one.open(Kind::Directory, &room, READ_CONTROL), Ok(READ_CONTROL), "{mask} {who}");
                assert_eq!(one.open(Kind::Directory, &room, MAXIMUM_ALLOWED), Ok(0x6_0000 | mask), "{mask} {who}");
            }
        }
    }

    /// 真 Windows（Server 2025）按名字打开给多少：一行是哪一类、建的时候给的 DACL、要的 → 给的（`err5` 是不给）
    const OPENED: &str = "\
event none 80000000:20001 40000000:20002 20000000:120000 10000000:1F0003 2000000:1F0003 2000002:1F0003 82000000:1F0003 1FFFFF:err5
event GA 80000000:20001 40000000:20002 20000000:120000 10000000:1F0003 2000000:1F0003 2000002:1F0003 82000000:1F0003 1FFFFF:err5
event GR 80000000:20001 40000000:err5 20000000:err5 10000000:err5 2000000:60001 2000002:err5 82000000:60001 1FFFFF:err5
event sync 80000000:err5 40000000:err5 20000000:120000 10000000:err5 2000000:160000 2000002:err5 82000000:err5 1FFFFF:err5
event empty 80000000:err5 40000000:err5 20000000:err5 10000000:err5 2000000:60000 2000002:err5 82000000:err5 1FFFFF:err5
event deny2 80000000:20001 40000000:err5 20000000:120000 10000000:err5 2000000:1F0001 2000002:err5 82000000:1F0001 1FFFFF:err5
event null 2000000:1F0003 80000000:20001 1FFFFF:1F0003 400000:err5 1000000:err1314 3000000:err1314 60000:60000 E0000:E0000
event deny_owner 2000000:1F0003 80000000:20001 1FFFFF:err5 400000:err5 1000000:err1314 3000000:err1314 60000:60000 E0000:E0000
event none 400000:err5 1000000:err1314 3000000:err1314 60000:60000 E0000:E0000
mutex none 80000000:20001 40000000:20000 20000000:120000 10000000:1F0001 2000000:1F0001 2000002:err5 82000000:1F0001 1FFFFF:err5
mutex GA 80000000:20001 40000000:20000 20000000:120000 10000000:1F0001 2000000:1F0001 2000002:err5 82000000:1F0001 1FFFFF:err5
mutex GR 80000000:20001 40000000:20000 20000000:err5 10000000:err5 2000000:60001 2000002:err5 82000000:60001 1FFFFF:err5
mutex sync 80000000:err5 40000000:20000 20000000:120000 10000000:err5 2000000:160000 2000002:err5 82000000:err5 1FFFFF:err5
mutex empty 80000000:err5 40000000:20000 20000000:err5 10000000:err5 2000000:60000 2000002:err5 82000000:err5 1FFFFF:err5
mutex deny2 80000000:20001 40000000:20000 20000000:120000 10000000:1F0001 2000000:1F0001 2000002:err5 82000000:1F0001 1FFFFF:err5
semaphore none 80000000:20001 40000000:20002 20000000:120000 10000000:1F0003 2000000:1F0003 2000002:1F0003 82000000:1F0003 1FFFFF:err5
semaphore GA 80000000:20001 40000000:20002 20000000:120000 10000000:1F0003 2000000:1F0003 2000002:1F0003 82000000:1F0003 1FFFFF:err5
semaphore GR 80000000:20001 40000000:err5 20000000:err5 10000000:err5 2000000:60001 2000002:err5 82000000:60001 1FFFFF:err5
semaphore sync 80000000:err5 40000000:err5 20000000:120000 10000000:err5 2000000:160000 2000002:err5 82000000:err5 1FFFFF:err5
semaphore empty 80000000:err5 40000000:err5 20000000:err5 10000000:err5 2000000:60000 2000002:err5 82000000:err5 1FFFFF:err5
semaphore deny2 80000000:20001 40000000:err5 20000000:120000 10000000:err5 2000000:1F0001 2000002:err5 82000000:1F0001 1FFFFF:err5
section none 80000000:20005 40000000:20002 20000000:20008 10000000:F001F 2000000:F001F 2000002:F001F 82000000:F001F 1FFFFF:err5
section GA 80000000:20005 40000000:20002 20000000:20008 10000000:F001F 2000000:F001F 2000002:F001F 82000000:F001F 1FFFFF:err5
section GR 80000000:20005 40000000:err5 20000000:err5 10000000:err5 2000000:60005 2000002:err5 82000000:60005 1FFFFF:err5
section sync 80000000:err5 40000000:err5 20000000:err5 10000000:err5 2000000:60000 2000002:err5 82000000:err5 1FFFFF:err5
section empty 80000000:err5 40000000:err5 20000000:err5 10000000:err5 2000000:60000 2000002:err5 82000000:err5 1FFFFF:err5
section deny2 80000000:20005 40000000:err5 20000000:20008 10000000:err5 2000000:F001D 2000002:err5 82000000:F001D 1FFFFF:err5
job none 80000000:20004 40000000:2000B 20000000:120000 10000000:1F003F 2000000:1F003F 2000002:1F003F 82000000:1F003F 1FFFFF:err5
job GA 80000000:20004 40000000:2000B 20000000:120000 10000000:1F003F 2000000:1F003F 2000002:1F003F 82000000:1F003F 1FFFFF:err5
job GR 80000000:20004 40000000:err5 20000000:err5 10000000:err5 2000000:60004 2000002:err5 82000000:60004 1FFFFF:err5
job sync 80000000:err5 40000000:err5 20000000:120000 10000000:err5 2000000:160000 2000002:err5 82000000:err5 1FFFFF:err5
job empty 80000000:err5 40000000:err5 20000000:err5 10000000:err5 2000000:60000 2000002:err5 82000000:err5 1FFFFF:err5
job deny2 80000000:20004 40000000:err5 20000000:120000 10000000:err5 2000000:1F003D 2000002:err5 82000000:1F003D 1FFFFF:err5
timer none 80000000:20001 40000000:20002 20000000:120000 10000000:1F0003 2000000:1F0003 2000002:1F0003 82000000:1F0003 1FFFFF:err5
timer GA 80000000:20001 40000000:20002 20000000:120000 10000000:1F0003 2000000:1F0003 2000002:1F0003 82000000:1F0003 1FFFFF:err5
timer GR 80000000:20001 40000000:err5 20000000:err5 10000000:err5 2000000:60001 2000002:err5 82000000:60001 1FFFFF:err5
timer sync 80000000:err5 40000000:err5 20000000:120000 10000000:err5 2000000:160000 2000002:err5 82000000:err5 1FFFFF:err5
timer empty 80000000:err5 40000000:err5 20000000:err5 10000000:err5 2000000:60000 2000002:err5 82000000:err5 1FFFFF:err5
timer deny2 80000000:20001 40000000:err5 20000000:120000 10000000:err5 2000000:1F0001 2000002:err5 82000000:1F0001 1FFFFF:err5";

    #[test]
    fn opening_by_name_maps_generic_rights_and_grants_the_maximum() {
        for line in OPENED.lines() {
            let mut words = line.split(' ');
            let (what, dacl) = (words.next().unwrap(), words.next().unwrap());
            let (_, kind, all) = *KINDS.iter().find(|(name, ..)| *name == what).unwrap();
            let one = One::default();
            let who = everyone();
            let class = Class::of(&One::fresh(kind, None));
            let given = match dacl {
                "none" => None,
                "GA" => given(acl(&[(ALLOWED, 0x1000_0000, &who)])),
                "GR" => given(acl(&[(ALLOWED, 0x8000_0000, &who)])),
                "sync" => given(acl(&[(ALLOWED, 0x10_0000, &who)])),
                "empty" => given(acl(&[])),
                "deny2" => given(acl(&[(DENIED, 2, &who), (ALLOWED, 0x1000_0000, &who)])),
                "null" => given(Some(None)),
                "deny_owner" => given(acl(&[(DENIED, 0x6_0000, &who), (ALLOWED, 0x1000_0000, &who)])),
                _ => unreachable!(),
            };
            let path = format!("{SESSION}it");
            let (kept, _) = one.make(kind, given, &path, 0x0200_0000).unwrap();
            assert_eq!(one.handles.get(kept).unwrap().access, all, "新建的不看自己的描述符：{class:?}");
            for word in words {
                let (ask, got) = word.split_once(':').unwrap();
                let hex = |text| u32::from_str_radix(text, 16).unwrap();
                let got = match got {
                    "err5" => Err(Status::ACCESS_DENIED),
                    "err1314" => Err(Status::PRIVILEGE_NOT_HELD),
                    got => Ok(hex(got)),
                };
                assert_eq!(one.open(kind, &path, hex(ask)), got, "{what} {dacl} {ask}");
            }
        }
    }

    /// 真 Windows（Server 2025）的 again_*、new_*：再建一次照描述符给，新建的不看自己的描述符
    #[test]
    fn creating_again_is_checked_and_creating_anew_is_not() {
        let one = One::default();
        let make = |given, name: &str, access| {
            let path = format!("{SESSION}{name}");
            one.make(Kind::Event, given, &path, access).map(|(handle, status)| (handle, status == Status::SUCCESS))
        };
        let (kept, _) = make(given(acl(&[(ALLOWED, 0x10_0002, &everyone())])), "again", 0x1F_0003).unwrap();
        for (ask, got) in [
            (0x1F_0003, Err(Status::ACCESS_DENIED)),
            (0x0200_0000, Ok((0x16_0002, false))),
            (0x2000_0000, Ok((0x12_0000, false))),
        ] {
            assert_eq!(make(None, "again", ask).map(|(h, new)| (one.close(h), new)), got, "{ask:x}");
        }
        one.close(kept);
        for (name, dacl, ask, got) in [
            ("maximum", false, 0x0200_0000, 0x1F_0003),
            ("read", false, 0x8000_0000, 0x2_0001),
            ("empty-maximum", true, 0x0200_0000, 0x1F_0003),
            ("empty-modify", true, 2, 2),
            ("strange", false, 0x1F_FFFF, 0x1F_0003),
            ("reserved", false, 0x40_0000, 0),
        ] {
            let (handle, new) = make(dacl.then(|| given(acl(&[])).unwrap()), name, ask).unwrap();
            assert_eq!((one.close(handle), new), (got, true), "{name}");
        }
        assert_eq!(make(None, "privilege", 0x0100_0000), Err(Status::PRIVILEGE_NOT_HELD));
        assert_eq!(one.open(Kind::Event, &format!("{SESSION}privilege"), 1), Err(Status::OBJECT_NAME_NOT_FOUND));
    }

    /// 真 Windows（Server 2025）的 `\\KnownDlls\\ntdll.dll`：系统放的只给那几样，MAXIMUM_ALLOWED 给的就是那几样
    #[test]
    fn known_dlls_grant_only_what_they_allow() {
        let one = One::default();
        // chromium/secdirs.c 的 knowndlls maximum 是目录本身，下面的节另外算。
        assert_eq!(one.open(Kind::Directory, r"\KnownDlls", MAXIMUM_ALLOWED), Ok(0x2_0003));
        one.names.keep("\\KnownDlls\\ntdll.dll", One::fresh(Kind::Section, None), 0x2_000F).unwrap();
        for (ask, got) in [
            (0x0200_0000, Some(0x2_000F)),
            (0x8000_0000, Some(0x2_0005)),
            (0x4000_0000, Some(0x2_0002)),
            (0x2000_0000, Some(0x2_0008)),
            (0x1000_0000, None),
            (0xF, Some(0xF)),
            (0x2_000F, Some(0x2_000F)),
            (0x1F, None),
            (0x0200_0001, Some(0x2_000F)),
        ] {
            let opened = one.open(Kind::Section, "\\KnownDlls\\ntdll.dll", ask);
            assert_eq!(opened, got.ok_or(Status::ACCESS_DENIED), "{ask:x}");
        }
    }

    const SHARED: [(Kind, u32, u32, u32, u32); 4] = [
        (Kind::Event, 0x1F_0003, 0x10_0001, 2, 0x16_0001),
        (Kind::Mutant, 0x1F_0001, 0x10_0000, 1, 0x16_0000),
        (Kind::Semaphore, 0x1F_0003, 0x10_0001, 2, 0x16_0001),
        (Kind::Section, 0xF_001F, 5, 2, 0x6_0005),
    ];

    /// 真 Windows（Server 2025）的 kid open_*、create_again_*、sees_default、open_later_*：别的进程按名字打开、再建一次也看描述符，
    /// 哪边改了两边都看到，已经有的句柄不变
    #[test]
    fn another_process_sees_the_same_descriptor() {
        for (kind, all, dacl, modify, most) in SHARED {
            let store: &'static Store = Box::leak(Box::default());
            let (a, b) = (One::at(1, store), One::at(2, store));
            let path = format!("{SESSION}ro");
            a.make(kind, given(acl(&[(ALLOWED, dacl, &everyone())])), &path, all).unwrap();
            assert_eq!(b.open(kind, &path, modify), DENIED_, "{kind:?}");
            assert_eq!(b.open(kind, &path, 0x0200_0000), Ok(most));
            assert_eq!(b.make(kind, None, &path, all), Err(Status::ACCESS_DENIED));

            let path = format!("{SESSION}default");
            let (mine, _) = a.make(kind, None, &path, all).unwrap();
            let (theirs, status) = b.make(kind, None, &path, all).unwrap();
            assert_eq!(status, Status::OBJECT_NAME_EXISTS);
            assert_eq!(b.look(theirs), a.look(mine));
            assert_eq!(b.look(theirs).2.len(), 3);
            assert_eq!(b.set_dacl(theirs, Some(Acl::new(vec![]))), Status::SUCCESS);
            assert_eq!(a.look(mine).2, []);
            assert_eq!(a.open(kind, &path, modify), DENIED_, "乙改了，甲看到");
            assert_eq!(a.set_dacl(mine, None), Status::SUCCESS);
            assert_eq!(b.open(kind, &path, modify), Ok(modify), "甲改了，乙看到");
        }
    }

    /// 没名字、复制句柄交给别的进程的：搬到表里以后也是同一份，搬以前就有的句柄也是。没有描述符的两边都没有
    #[test]
    fn a_handed_over_object_keeps_one_descriptor() {
        let store: &'static Store = Box::leak(Box::default());
        let (here, there) = (FakeShelf::leak(1, store), FakeShelf::leak(2, store));
        use crate::shared::Shelf;
        for (kind, all, dacl, modify, _) in SHARED.into_iter().filter(|(kind, ..)| *kind != Kind::Section) {
            for given in [given(acl(&[(ALLOWED, dacl, &everyone())])), None] {
                let bare = given.is_none();
                let (a, b) = (One::default(), One::default());
                let mine = a.handles.insert(One::fresh(kind, given), all);
                let moved = match a.handles.get(mine).unwrap().object {
                    Object::Event(event) => event.share(here),
                    Object::Semaphore(semaphore) => semaphore.share(here),
                    Object::Mutant(mutant) => mutant.share(here),
                    _ => unreachable!(),
                };
                let record = there.adopt(moved.unwrap().index, moved.unwrap().serial).unwrap();
                let object: Object<Bare> = match kind {
                    Kind::Event => Object::Event(Arc::new(crate::Event::shared(&record))),
                    Kind::Semaphore => Object::Semaphore(Arc::new(crate::Semaphore::shared(&record))),
                    _ => Object::Mutant(crate::Mutant::shared(&record)),
                };
                let theirs = b.handles.insert(object, all);
                let more = |one: &One, handle| one.handles.get(handle).unwrap().object.duplicated_access(0, modify);
                assert_eq!(a.look(mine), b.look(theirs), "{kind:?}");
                if bare {
                    assert_eq!((a.look(mine).0, more(&b, theirs)), (0x8000, Ok(modify)));
                    assert_eq!(b.set_dacl(theirs, None), Status::NO_SECURITY_ON_OBJECT);
                    continue;
                }
                assert_eq!((more(&a, mine), more(&b, theirs)), (DENIED_, DENIED_));
                assert_eq!(b.set_dacl(theirs, None), Status::SUCCESS);
                assert_eq!((more(&a, mine), more(&b, theirs)), (Ok(modify), Ok(modify)));
            }
        }
    }

    /// 表里的写坏了（写到一半的进程没了）：不当「谁都准」
    #[test]
    fn a_broken_descriptor_lets_nobody_in() {
        for broken in [vec![0xff], vec![1, 2, 3]] {
            let store: &'static Store = Box::leak(Box::default());
            let (a, b) = (One::at(1, store), One::at(2, store));
            let path = format!("{SESSION}broken");
            let (mine, _) = a.make(Kind::Event, None, &path, 0x1F_0003).unwrap();
            store.break_security(0, broken);
            assert_eq!(b.open(Kind::Event, &path, 2), DENIED_);
            assert_eq!(a.open(Kind::Event, &path, 2), DENIED_);
            assert_eq!(a.set_dacl(mine, None), Status::ACCESS_DENIED);
        }
    }

    /// SM/file_*、key_*、pipe_*：只能比源句柄少
    #[test]
    fn files_and_keys_never_gain_rights() {
        assert_eq!(FILE.duplicated(None, 0x12_0089, 0x8000_0000), Ok(0x12_0089));
        assert_eq!(FILE.duplicated(None, 0x12_0089, 1), Ok(1));
        for wanted in [0x4000_0000, 0x2000_0000, 0x1000_0000, 2] {
            assert_eq!(FILE.duplicated(None, 0x12_0089, wanted), DENIED_);
        }
    }
}
