// SPDX-License-Identifier: LGPL-2.1-or-later
//! 对象的安全描述符：谁能对它要哪些权限（文档「Security Descriptors」「How AccessCheck Works」「Access Control Lists」）。
//! 行为照真 Windows 的答案（tools/nt-answers/chromium/secdup.c「SD/…」、secmap.c「SM/…」）。
//!
//! 结构都是公开的：SECURITY_DESCRIPTOR（分开放的：四个指针）、SECURITY_DESCRIPTOR_RELATIVE（挨着放的：四个偏移）、
//! ACL、ACCESS_ALLOWED_ACE、ACCESS_DENIED_ACE、SYSTEM_MANDATORY_LABEL_ACE、SID。
//!
//! 事件、信号量、互斥体、共享内存、作业建的时候没给描述符、又没有名字的，就是没有：谁都能要（SD/section_none_*），
//! 查出来是空的（SD/query_section_none_*），也设不了（SM/bad_none 的 set）。

use crate::token::Sid;
use crate::{Host, Memory, Object, Status};
use std::sync::{Arc, Mutex, PoisonError};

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

/// 文档「SECURITY_INFORMATION」
pub const OWNER: u32 = 1;
pub const GROUP: u32 = 2;
pub const DACL: u32 = 4;
pub const SACL: u32 = 8;
pub const LABEL: u32 = 0x10;

/// 文档「SECURITY_DESCRIPTOR_CONTROL」
const SE_DACL_PRESENT: u16 = 4;
const SE_SACL_PRESENT: u16 = 0x10;
const SE_SACL_AUTO_INHERITED: u16 = 0x800;
const SE_SELF_RELATIVE: u16 = 0x8000;

/// 文档「ACE_HEADER」：准、不准、完整性标签；INHERIT_ONLY_ACE 的只给下级用，自己不看
const ALLOWED: u8 = 0;
const DENIED: u8 = 1;
const MANDATORY_LABEL: u8 = 0x11;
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

const SECTION: Class = class("Section", [0x2_0005, 0x2_0002, 0x2_0008, 0xF_001F]);
// 文件、登记项的执行、全部只知道比 GENERIC_READ 开的多（SM/file_20000000、key_20000000）；照文档「File Access Rights
// Constants」「Registry Key Security and Access Rights」
const FILE: Class = Class { never_more: true, ..class("File", [0x12_0089, 0x12_0116, 0x12_00A0, 0x1F_01FF]) };
const JOB: Class = class("Job", [0x2_0004, 0x2_000B, 0x12_0000, 0x1F_003F]);
const EVENT: Class = class("Event", [0x2_0001, 0x2_0002, 0x12_0000, 0x1F_0003]);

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
            Object::Process(_) => class("Process", [0x2_1410, 0x2_3BEA, 0x12_1001, 0x1F_FFFF]),
            Object::Thread(_) => class("Thread", [0x2_0848, 0x2_1437, 0x12_1800, 0x1F_FFFF]),
            Object::Token(_) => class("Token", crate::token::GENERIC),
            Object::File(_) => FILE,
            Object::Key(_) => Class { never_more: true, ..class("Key", [0x2_0019, 0x2_0006, 0x2_0039, 0xF_003F]) },
            Object::User(user) => user_class(user.kind()),
            // 这三种没问过：目录、链接照文档「ZwOpenDirectoryObject」「ZwOpenSymbolicLinkObject」的权限常数
            Object::Directory(_) => class("Directory", [0x2_0003, 0x2_000C, 0x2_0003, 0xF_000F]),
            Object::Link(_) => class("SymbolicLink", [0x2_0001, 0x2_0000, 0x2_0001, 0xF_0001]),
            Object::Job(_) => JOB,
            Object::Keyed(_) => class("KeyedEvent", [0x2_0001, 0x2_0002, 0x2_0000, 0xF_0003]),
        }
    }

    /// 建、打开时要的权限换成具体的：MAXIMUM_ALLOWED 照全部给（没有描述符的谁都准，有的由描述符再看）
    pub fn specific(&self, access: u32) -> u32 {
        let all = if access & MAXIMUM_ALLOWED != 0 { self.generic[3] } else { 0 };
        self.map(access) & !MAXIMUM_ALLOWED | all
    }

    /// 通用权限换成这类对象的，别的位照原样
    fn map(&self, access: u32) -> u32 {
        let given = |i: usize| if access & (0x8000_0000 >> i) != 0 { self.generic[i] } else { 0 };
        access & 0x0FFF_FFFF | given(0) | given(1) | given(2) | given(3)
    }

    /// 复制句柄时要 `wanted`，源句柄有 `has`，新句柄给哪些。
    ///
    /// 源句柄都有的直接给（SD/section_empty_from_full_00000006）；多要的连同已经有的整个去看描述符
    /// （SD/section_generic_read_00000006：2 源句柄有、4 描述符准，6 还是不给），没有描述符的都给。
    /// 低 16 位里这类对象没有的去掉，别的照给（DB/mutex_00100002：要 2，互斥体没有，给 100000）；高的那几位里有不认的，
    /// 整个不给（SM/section_00FFFFFF、DB/mutex_00200001）；MAXIMUM_ALLOWED 什么都换不来（SD/section_none_02000000 是 0）
    fn duplicated(&self, security: Option<&Secured>, has: u32, wanted: u32) -> Result<u32, Status> {
        let wanted = self.with_implied(self.map(wanted)) & !MAXIMUM_ALLOWED;
        let wanted = wanted & (self.generic[3] | !SPECIFIC);
        if wanted & !has == 0 {
            return Ok(wanted);
        }
        if self.never_more || self.strange(wanted) != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        security.map_or(Ok(()), |place| place.open(wanted)).map(|()| wanted)
    }

    /// 高 16 位里不认的。令牌、登记项没有 SYNCHRONIZE（DB/token_00100002、DB/key_bits_from_full）
    fn strange(&self, access: u32) -> u32 {
        let standard = if matches!(self.name, "Token" | "Key") { STANDARD & !SYNCHRONIZE } else { STANDARD };
        access & !(SPECIFIC | standard | ACCESS_SYSTEM_SECURITY | MAXIMUM_ALLOWED)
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

/// 打开作业时要的权限换成具体的
pub fn job_access(access: u32) -> u32 {
    JOB.specific(access)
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
}

impl Acl {
    fn new(aces: Vec<Ace>) -> Acl {
        Acl { revision: 2, aces }
    }
    /// 一条条都是准的：掩码、准谁
    pub(crate) fn allowing(entries: &[(u32, &Sid)]) -> Acl {
        Acl::new(entries.iter().map(|&(mask, sid)| Ace::new(ALLOWED, mask, sid)).collect())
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
            Some(Acl { revision, aces })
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
        let (size, count) = (out.len() as u16, self.aces.len() as u16);
        out[2..4].copy_from_slice(&size.to_le_bytes());
        out[4..6].copy_from_slice(&count.to_le_bytes());
        out
    }

    /// 放到这类对象上：条目里的通用权限换成它的（文档「Generic Access Rights」；SD/section_generic_read_80000000 要得到 20005）
    fn mapped(mut self, class: Class) -> Acl {
        for ace in self.aces.iter_mut().filter(|ace| matches!(ace.kind, ALLOWED | DENIED)) {
            if let Some(mask) = ace.body.first_chunk_mut::<4>() {
                *mask = class.map(u32::from_le_bytes(*mask)).to_le_bytes();
            }
        }
        self
    }
}

/// 程序给的描述符。外层的 `None` 是没给；表的里一层 `None` 是给了空指针：谁都准（文档「Null DACLs and Empty DACLs」）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Given {
    owner: Option<Sid>,
    group: Option<Sid>,
    dacl: Option<Option<Acl>>,
    sacl: Option<Option<Acl>>,
}

impl Given {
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
        Ok(Given { owner, group, sacl: list(SE_SACL_PRESENT, part(2))?, dacl: list(SE_DACL_PRESENT, part(3))? })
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
    /// 完整性标签这一条（文档「Mandatory Integrity Control」）。程序放在 SACL 里的别的条目是审计，要特权，不收
    label: Option<Acl>,
    /// 标签是系统给的，不是程序放的：查出来带 SE_SACL_AUTO_INHERITED（`TS/token` 是 8810，`TS/token_after` 是 8010）
    label_inherited: bool,
}

impl Descriptor {
    /// 新对象的：给了的照给的，没给的属主、组、DACL 照这个用户的（文档「Default DACL」「TOKEN_DEFAULT_DACL」；
    /// 给了描述符、没说 DACL 的也是，三条，SD/query_section_no_dacl_7）
    fn new(given: Given, class: Class) -> Descriptor {
        let me = crate::token::identity();
        let allow = |mask, sid: &Sid| Ace::new(ALLOWED, mask, sid);
        let default = || {
            // 用户和 SYSTEM 全部，这次登录的能读能执行
            Some(Acl::new(vec![
                allow(0x1000_0000, &me.user),
                allow(0x1000_0000, &Sid::new(5, &[18])),
                allow(0xA000_0000, &me.logon),
            ]))
        };
        let labels =
            |acl: Acl| Acl { aces: acl.aces.into_iter().filter(|a| a.kind == MANDATORY_LABEL).collect(), ..acl };
        Descriptor {
            owner: given.owner.unwrap_or_else(|| me.user.clone()),
            group: given.group.unwrap_or_else(|| me.group.clone()),
            dacl: given.dacl.unwrap_or_else(default).map(|acl| acl.mapped(class)),
            label: given.sacl.flatten().map(labels).filter(|acl| !acl.aces.is_empty()),
            label_inherited: false,
        }
    }

    /// 要的权限（通用的换过了）给不给，照文档「How AccessCheck Works」：一条条看，不准的那条里有还没得到的就不给，
    /// 准的一条条攒，攒齐了就给，看完了没攒齐不给。属主总能读描述符、改 DACL（SD/section_empty_00060000）；
    /// ACCESS_SYSTEM_SECURITY 要特权（SD/section_empty_01000000）
    fn check(&self, wanted: u32) -> Result<(), Status> {
        let me = crate::token::identity();
        if wanted & ACCESS_SYSTEM_SECURITY != 0 {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        let Some(dacl) = &self.dacl else { return Ok(()) };
        let mut left = wanted;
        if me.is(&self.owner) {
            left &= !(READ_CONTROL | WRITE_DAC);
        }
        for ace in dacl.aces.iter().filter(|ace| ace.flags & INHERIT_ONLY == 0) {
            if left == 0 {
                break;
            }
            let rule = ace.rule();
            match &rule {
                Some((mask, sid)) if me.is(sid) && ace.kind == ALLOWED => left &= !mask,
                Some((mask, sid)) if me.is(sid) && ace.kind == DENIED && *mask & left != 0 => break,
                _ => {}
            }
        }
        if left == 0 {
            Ok(())
        } else {
            Err(Status::ACCESS_DENIED)
        }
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
            if let Some(label) = &self.label {
                control |= SE_SACL_PRESENT | if self.label_inherited { SE_SACL_AUTO_INHERITED } else { 0 };
                part(2, label.bytes());
            }
        }
        if what & DACL != 0 {
            control |= SE_DACL_PRESENT;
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

/// 对象上放描述符的地方，没有就是谁都准
#[derive(Debug, Default)]
pub struct Secured(Mutex<Option<Arc<Descriptor>>>);

impl Secured {
    pub const fn new() -> Secured {
        Secured(Mutex::new(None))
    }
    /// 程序给的（文档「OBJECT_ATTRIBUTES」的 SecurityDescriptor）放上去；没给的就是没有
    fn assign(&self, class: Class, given: Option<Given>) {
        self.set(given.map(|given| Arc::new(Descriptor::new(given, class))));
    }
    /// 窗口站、桌面的：总有一份，没给的照默认的
    pub(crate) fn assign_user(&self, kind: crate::winstation::Kind, given: Option<Given>) {
        self.assign(user_class(kind), Some(given.unwrap_or_default()));
    }
    /// 按名字打开、再建一次时要这些（换过了）给不给
    fn open(&self, access: u32) -> Result<(), Status> {
        self.get().map_or(Ok(()), |descriptor| descriptor.check(access))
    }
    /// 交给别的进程时的样子，没有是空的
    fn handed(&self) -> Vec<u8> {
        self.get().map_or_else(Vec::new, |d| d.bytes(OWNER | GROUP | DACL | LABEL))
    }
    /// 改 `what` 那几样（[`set`]）。`usual` 是没人动过时的样子，本来就没有描述符的是 `None`
    fn change(&self, class: Class, what: u32, given: Given, usual: Option<Descriptor>) -> Result<(), Status> {
        let old = self.get().or(usual.map(Arc::new)).ok_or(Status::NO_SECURITY_ON_OBJECT)?;
        let new = Descriptor::new(given, class);
        let pick = |which: u32| what & which != 0;
        self.set(Some(Arc::new(Descriptor {
            owner: if pick(OWNER) { new.owner } else { old.owner.clone() },
            group: if pick(GROUP) { new.group } else { old.group.clone() },
            dacl: if pick(DACL) { new.dacl } else { old.dacl.clone() },
            label: if pick(LABEL) { new.label } else { old.label.clone() },
            label_inherited: !pick(LABEL) && old.label_inherited,
        })));
        Ok(())
    }
    fn get(&self) -> Option<Arc<Descriptor>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
    fn set(&self, descriptor: Option<Arc<Descriptor>>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = descriptor;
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
            Object::User(user) => Some(&user.security),
            Object::Thread(thread) => Some(&thread.security),
            Object::Token(token) => Some(&token.security),
            Object::Process(process) => crate::process::Process::security(&**process),
            _ => None,
        }
    }

    /// 进程、线程、令牌总有描述符。没人动过时是系统给的：属主是这个用户，完整性是中等；进程、线程的标签连读也管
    /// （`TS/process`、`TS/thread` 的掩码是 3，`TS/token` 是 1）
    fn usual(&self) -> Option<Descriptor> {
        let mask = match self {
            Object::Process(_) | Object::Thread(_) => 3,
            Object::Token(_) => 1,
            _ => return None,
        };
        let usual = Descriptor::new(Given::default(), Class::of(self));
        Some(Descriptor { label: Some(medium(mask)), label_inherited: true, ..usual })
    }

    /// 新建的，程序给了描述符
    pub fn secure(self, given: Option<Given>) -> Object<H> {
        if let Some(place) = self.secured() {
            place.assign(Class::of(&self), given);
        }
        self
    }

    /// `other` 的描述符也放在这个上：名字表里的那一个是照程序新建的那个另做的
    pub(crate) fn secure_like(&self, other: &Object<H>) {
        if let (Some(mine), Some(theirs)) = (self.secured(), other.secured()) {
            mine.set(theirs.get());
        }
    }

    /// 按名字打开的、名字已经有了又打开原来的：要的权限（换过了）给不给（SD/named_open_modify、named_create_again）
    pub(crate) fn open_with(&self, access: u32) -> Result<(), Status> {
        self.secured().map_or(Ok(()), |place| place.open(access))
    }

    /// 复制句柄时要 `wanted`，源句柄有 `has`，新句柄给哪些（[`Class::duplicated`]）
    pub fn duplicated_access(&self, has: u32, wanted: u32) -> Result<u32, Status> {
        // 登记项的 KEY_WOW64_32KEY、KEY_WOW64_64KEY 是说看哪一边的，不是权限
        let views = if matches!(self, Object::Key(_)) { crate::registry::KEY_WOW64_VIEWS } else { 0 };
        let got = Class::of(self).duplicated(self.secured(), has, wanted & !views)?;
        // 总有描述符的几种：看审计的那张表要特权（DB/process_01000001、thread_、token_、job_）
        let always = matches!(self, Object::Process(_) | Object::Thread(_) | Object::Token(_) | Object::Job(_));
        if always && got & !has & ACCESS_SYSTEM_SECURITY != 0 {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        Ok(got)
    }

    /// 交给别的进程时带着的描述符，没有是空的
    pub fn handed_security(&self) -> Vec<u8> {
        self.secured().map_or_else(Vec::new, Secured::handed)
    }

    /// 别的进程交过来的：带着描述符的照样放上
    pub fn with_handed_security(self, bytes: &[u8]) -> Result<Object<H>, Status> {
        let given = if bytes.is_empty() { None } else { Some(Given::read(&Handed(bytes), 0)?) };
        Ok(self.secure(given))
    }
}

/// 交过来的描述符也照程序内存里的那样读：地址就是第几个字节
struct Handed<'a>(&'a [u8]);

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
/// 进程、线程、令牌没人动过时照 [`Object::usual`]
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
        let bytes = match (object.secured().map(Secured::get), object.usual()) {
            (Some(Some(descriptor)), _) => descriptor.bytes(what),
            (_, Some(usual)) => usual.bytes(what),
            // 没有描述符：只有头，标志只有「挨着放的」（SD/query_event_none_7）
            (Some(None), None) => [1, 0, 0, 0x80].into_iter().chain([0; 16]).collect(),
            (None, None) => return Err(Status::NOT_IMPLEMENTED),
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
    opened: impl FnOnce() -> Result<(Object<H>, u32), Status>,
    what: u32,
    at: u64,
    integrity: u32,
) -> Status {
    let set = || {
        let given = Given::read(memory, at)?;
        let (object, access) = opened()?;
        let needs = if what & DACL != 0 { WRITE_DAC } else { 0 }
            | if what & (OWNER | GROUP | LABEL) != 0 { WRITE_OWNER } else { 0 }
            | if what & SACL != 0 { ACCESS_SYSTEM_SECURITY } else { 0 };
        if access & needs != needs {
            return Err(Status::ACCESS_DENIED);
        }
        given.label_fits(what, integrity)?;
        // 文件、登记项、别的进程的还没做
        let place = object.secured().ok_or(Status::NOT_IMPLEMENTED)?;
        place.change(Class::of(&object), what, given, object.usual())
    };
    set().err().unwrap_or(Status::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let empty = || given(acl(&[])).unwrap();
        assert_eq!(event(None).0.change(EVENT, DACL, empty(), None), Err(Status::NO_SECURITY_ON_OBJECT));
        let object = event(given(None));
        assert_eq!(object.duplicated_access(0, 2), Ok(2));
        assert_eq!(object.0.change(EVENT, OWNER, empty(), None), Ok(()));
        assert_eq!(object.duplicated_access(0, 2), Ok(2), "只改属主");
        assert_eq!(object.0.change(EVENT, DACL, empty(), None), Ok(()));
        assert_eq!(object.duplicated_access(0, 2), DENIED_);
        assert_eq!(object.duplicated_access(0x1F_0003, 2), Ok(2), "已经有的不变");
        assert_eq!(object.0.change(EVENT, DACL, given(Some(None)).unwrap(), None), Ok(()));
        assert_eq!(object.duplicated_access(0, 2), Ok(2));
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
        assert_eq!(place.change(class, LABEL, given, Some(usual())), Ok(()));
        let now = place.get().unwrap();
        assert_eq!(*now, Descriptor { label: Some(medium(3)), ..new() });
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
