// SPDX-License-Identifier: LGPL-2.1-or-later
//! 有名字的对象（ADR 0147）：一棵目录树，在本进程里。两个 BaseNamedObjects 里的事件、互斥体、信号量、section、
//! 程序建的目录和链接几个进程共用（ADR 0288）：
//! 这个进程里没有时去宿主给的表（[`Shelf`]）里找、建，找到的也放进这棵树，这个进程的句柄都关了再从树上没掉。`NtOpenDirectoryObject`、`NtOpenSection`、
//! `NtOpenSymbolicLinkObject`、带名字的 `NtCreateSection`、`NtCreateEvent`、`NtCreateDirectoryObject` 这些用它。走名字时碰到符号链接就跟过去（ADR 0185）。
//!
//! 依据：文档「OBJECT_ATTRIBUTES structure」「InitializeObjectAttributes macro」「Kernel object namespaces」「CreateFileMapping」，
//! 和 tools/nt-answers/q_names.h、q_link.h、q_dirs.h 的题（题目名写在规则旁边）。没问过的写着「没问过」，下一批题问（docs/research/nt-answers.md）。

use crate::completion::Port;
use crate::dxgk::Bundle;
use crate::handles::{Handle, HandleFlags, Handles, NameHold, Opened};
use crate::link::Link;
use crate::section::Section;
use crate::security::Secured;
use crate::shared::{Fresh, Record, SharedKind, Shelf};
use crate::space::Pages;
use crate::wait::WaitPacket;
use crate::{Event, Host, Memory, Mutant, Object, Semaphore, Status};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

/// 名字不分大小写（文档「InitializeObjectAttributes macro」）
pub const OBJ_CASE_INSENSITIVE: u32 = 0x40;
/// 文档「OBJECT_ATTRIBUTES」：子进程能继承这个句柄（[`crate::handles::HandleFlags`]）
pub const OBJ_INHERIT: u32 = 2;
/// 建的时候这个名字已经有了，就打开原来的（同上）
pub const OBJ_OPENIF: u32 = 0x80;
/// 句柄都关了名字也还在（同上）。要 SeCreatePermanentPrivilege，普通程序没有：C0000061（NtCreateDirectoryObject/permanent、/permanent_unnamed）
pub const OBJ_PERMANENT: u32 = 0x10;
/// 名字的路上不许有符号链接，有就答 C000050B（同上）
pub const OBJ_DONT_REPARSE: u32 = 0x1000;
/// 64 位程序里 OBJECT_ATTRIBUTES 有多大
const ATTRIBUTES_SIZE: u32 = 0x30;
const BACKSLASH: u16 = b'\\' as u16;

/// 程序在 OBJECT_ATTRIBUTES 里给的名字。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    /// 从这个目录找起；0 是从根找起
    pub root: Handle,
    /// 名字的指针是空的时是 None
    pub text: Option<Vec<u16>>,
    pub flags: u32,
}

impl Name {
    /// 从根写起的名字，比如 `\KnownDlls\ntdll.dll`。
    pub fn absolute(path: &str, flags: u32) -> Name {
        Name { root: 0, text: Some(path.encode_utf16().collect()), flags }
    }

    /// 打开、建一个 `kind` 时名字怎么比，整条路径都这么比。目录、链接不管给不给 OBJ_CASE_INSENSITIVE 都不分大小写
    /// （NtOpenDirectoryObject/other_case_sensitive、NtOpenSymbolicLinkObject/local_lowercase、NtCreateDirectoryObject/again_case、
    /// /walk_other_case、NtCreateSymbolicLinkObject/again_case）；别的给了才不分（NtOpenSection/named_other_case、
    /// /named_other_case_sensitive、NtCreateDirectoryObject/event_other_case_beside、/event_walk_other_case）
    fn ignore_case(&self, kind: Kind) -> bool {
        self.flags & OBJ_CASE_INSENSITIVE != 0 || matches!(kind, Kind::Directory | Kind::Link)
    }

    /// 从程序的内存里读 OBJECT_ATTRIBUTES：长度、根目录、名字（UNICODE_STRING 的指针）、标志，后面两个指针还没用到。
    pub fn read(memory: &impl Memory, at: u64) -> Result<Name, Status> {
        // 整个是空的、长度不对：C000000D（NtOpenDirectoryObject/null_attributes、/bad_length）
        if at == 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        // 读不了是 C0000005：没问过
        let mut fixed = [0u8; 0x20];
        if !memory.read(at, &mut fixed) {
            return Err(Status::ACCESS_VIOLATION);
        }
        let word = |i: usize| u64::from_le_bytes(fixed[i..i + 8].try_into().unwrap());
        let half = |i: usize| u32::from_le_bytes(fixed[i..i + 4].try_into().unwrap());
        if half(0) != ATTRIBUTES_SIZE {
            return Err(Status::INVALID_PARAMETER);
        }
        let text = match word(0x10) {
            0 => None,
            at => {
                let mut string = [0u8; 16];
                if !memory.read(at, &mut string) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                let length = u16::from_le_bytes([string[0], string[1]]);
                // 长度是单数：C0000033（NtOpenDirectoryObject/odd_length）
                if length % 2 != 0 {
                    return Err(Status::OBJECT_NAME_INVALID);
                }
                let mut bytes = vec![0u8; usize::from(length)];
                if !memory.read(u64::from_le_bytes(string[8..].try_into().unwrap()), &mut bytes) {
                    return Err(Status::ACCESS_VIOLATION);
                }
                Some(bytes.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect())
            }
        };
        Ok(Name { root: word(8) as Handle, text, flags: half(0x18) })
    }
}

/// 要打开的是哪种对象。类型不对是 C0000024（NtOpenDirectoryObject/not_a_directory、NtOpenSection/is_a_directory、/is_an_event）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Directory,
    Section,
    Event,
    Semaphore,
    Mutant,
    Link,
    Timer,
    Job,
    Completion,
    /// 共用的显卡资源、同步对象的 NT 句柄（[`crate::dxgk::Bundle`]）
    DxgkResource,
    DxgkSync,
    WaitPacket,
    Port,
    Other,
}

impl Kind {
    pub fn of<H: Host>(object: &Object<H>) -> Kind {
        match object {
            Object::Directory(_) => Kind::Directory,
            Object::Section(_) => Kind::Section,
            Object::Event(_) => Kind::Event,
            Object::Semaphore(_) => Kind::Semaphore,
            Object::Mutant(_) => Kind::Mutant,
            Object::Link(_) => Kind::Link,
            Object::Timer(_) => Kind::Timer,
            Object::Job(_) => Kind::Job,
            Object::WaitPacket(_) => Kind::WaitPacket,
            Object::Port(_) => Kind::Port,
            Object::Completion(_) => Kind::Completion,
            Object::Dxgk(bundle) if bundle.is_sync() => Kind::DxgkSync,
            Object::Dxgk(_) => Kind::DxgkResource,
            Object::File(_)
            | Object::InputSink(_)
            | Object::Process(_)
            | Object::Thread(_)
            | Object::Token(_)
            | Object::Key(_)
            | Object::User(_)
            | Object::Reserve(_)
            | Object::Debug(_)
            | Object::Keyed(_) => Kind::Other,
        }
    }
}

/// 一个目录。里面的名字按大写排，原来的写法另外记着：分大小写地建，只差大小写的可以有好几个
/// （NtCreateSection/named_other_case_sensitive），分大小写地找时比写法。
pub struct Directory<H: Host> {
    entries: Mutex<BTreeMap<Vec<u16>, Vec<Entry<H>>>>,
    /// 程序能不能在这里建有名字的对象。`\KnownDlls` 不能：C0000022（NtCreateSection/named_in_known_dlls）；根目录没问过，也不能；
    /// 程序自己建的都能
    open_to_programs: bool,
    /// 几个进程共用的目录在表里怎么记（ADR 0288）；没有的只在这个进程里
    shared: Option<Common>,
    /// 从根写起叫什么，放进树里时记下
    path: OnceLock<Vec<u16>>,
    pub security: Secured,
}

/// 几个进程共用的目录：里头的名字在表里是哪个目录号、前面加什么。
///
/// `\BaseNamedObjects` 是 1 号，会话的是 2 号，名字照原样。程序在它们里头建的目录也占表里一项（[`SharedKind::Directory`]），
/// 目录号跟上一级一样，里头的名字前面加「\<这一项的号>\」：一段名字里不会有反斜杠，不会和上一级的名字撞；号不重复，
/// 目录都关了再建一个同名的，里头是空的（NtCreateDirectoryObject/anew_is_empty）
#[derive(Debug, Clone, Copy)]
struct Common {
    number: u8,
    within: Option<u64>,
}

impl Common {
    fn name(&self, last: &[u16]) -> Vec<u16> {
        let before = self.within.map_or_else(String::new, |serial| format!("\\{serial:x}\\"));
        before.encode_utf16().chain(last.iter().copied()).collect()
    }
}

impl<H: Host> Directory<H> {
    fn new(open_to_programs: bool, shared: Option<Common>) -> Directory<H> {
        Directory {
            entries: Mutex::default(),
            open_to_programs,
            shared,
            path: OnceLock::new(),
            security: Secured::default(),
        }
    }
    /// 程序建的（`NtCreateDirectoryObject`）：里头什么都没有，能在里头建
    pub fn made() -> Directory<H> {
        Directory::new(true, None)
    }
    /// 从根写起叫什么（`\KnownDlls`；根是 `\`）。没放进树里的是空的
    pub(crate) fn path(&self) -> &[u16] {
        self.path.get().map_or(&[], Vec::as_slice)
    }
    /// 里头叫 `last` 的，从根写起叫什么
    fn path_of(&self, last: &[u16]) -> Vec<u16> {
        join(self.path(), last)
    }
    /// 是不是会话的 BaseNamedObjects 本身（往里头的对象传另一份 DACL，[`Object::secure_by_name`]）
    fn is_the_sessions(&self) -> bool {
        self.shared.is_some_and(|common| common.number == IN_SESSION && common.within.is_none())
    }
}

/// 目录的整条名字接上里头的一段
fn join(directory: &[u16], last: &[u16]) -> Vec<u16> {
    let between: &[u16] = if directory.last() == Some(&BACKSLASH) { &[] } else { &[BACKSLASH] };
    [directory, between, last].concat()
}

/// 几个进程共用的一项（[`Record::serial`]），从根写起叫什么。程序建的目录里的，表里记的是「\<目录那一项的号>\名字」
/// （[`Common`]），一层层往上找
pub(crate) fn shared_path(shelf: &dyn Shelf, serial: u64) -> Option<Vec<u16>> {
    let (mut serial, mut parts) = (serial, Vec::new());
    for _ in 0..MOST_HOPS {
        let (number, name) = shelf.spelled(serial)?;
        let Some((&BACKSLASH, within)) = name.split_first() else {
            let top = match number {
                1 => "\\BaseNamedObjects".to_string(),
                IN_SESSION => format!("\\Sessions\\{SESSION}\\BaseNamedObjects"),
                _ => return None,
            };
            parts.push(name);
            let top: Vec<u16> = top.encode_utf16().collect();
            return Some(parts.iter().rev().fold(top, |path, part| join(&path, part)));
        };
        let end = within.iter().position(|&unit| unit == BACKSLASH)?;
        serial = u64::from_str_radix(&String::from_utf16_lossy(&within[..end]), 16).ok()?;
        parts.push(within[end + 1..].to_vec());
    }
    None
}

struct Entry<H: Host> {
    name: Vec<u16>,
    held: Held<H>,
}

/// 系统放的一直在，程序只能按 `allowed` 里的权限打开；程序建的记弱引用，最后一个句柄关了名字就没了（NtOpenSection/gone_after_last_close），
/// 视图还映射着也一样（/named_while_mapped，见 [`NameHold`]）。
enum Held<H: Host> {
    Kept { object: Object<H>, allowed: u32, hold: Arc<NameHold> },
    Temporary { object: Temporary<H>, hold: Weak<NameHold> },
}

enum Temporary<H: Host> {
    Event(Weak<Event>),
    Semaphore(Weak<Semaphore>),
    Mutant(Weak<Mutant>),
    Timer(Weak<crate::timer::Timer>),
    Job(Weak<crate::job::Held<H::Process>>),
    Section(Weak<Section<<H::Pages as Pages>::Source>>),
    Directory(Weak<Directory<H>>),
    Link(Weak<Link>),
    Completion(Weak<Port>),
    Dxgk(Weak<Bundle>),
    WaitPacket(Weak<WaitPacket>),
    Port(Weak<crate::alpc::Port<crate::handles::Lent<Object<H>>>>),
}

/// 找到的对象，和打开它的新句柄该带上的东西。
struct Found<H: Host> {
    object: Object<H>,
    /// 系统放的：程序能要的权限
    allowed: u32,
    hold: Option<Arc<NameHold>>,
}

impl<H: Host> Held<H> {
    /// 程序建的对象怎么记。还不能有名字的类型返回 None
    fn temporary(object: &Object<H>, hold: &Arc<NameHold>) -> Option<Held<H>> {
        let object = match object {
            Object::Event(event) => Temporary::Event(Arc::downgrade(event)),
            Object::Semaphore(semaphore) => Temporary::Semaphore(Arc::downgrade(semaphore)),
            Object::Mutant(mutant) => Temporary::Mutant(Arc::downgrade(mutant)),
            Object::Timer(timer) => Temporary::Timer(Arc::downgrade(timer)),
            Object::Job(job) => Temporary::Job(Arc::downgrade(job)),
            Object::Section(section) => Temporary::Section(Arc::downgrade(section)),
            Object::Directory(directory) => Temporary::Directory(Arc::downgrade(directory)),
            Object::Link(link) => Temporary::Link(Arc::downgrade(link)),
            Object::Completion(port) => Temporary::Completion(Arc::downgrade(port)),
            Object::Dxgk(bundle) => Temporary::Dxgk(Arc::downgrade(bundle)),
            Object::WaitPacket(packet) => Temporary::WaitPacket(Arc::downgrade(packet)),
            Object::Port(port) => Temporary::Port(Arc::downgrade(port)),
            _ => return None,
        };
        Some(Held::Temporary { object, hold: Arc::downgrade(hold) })
    }
    fn found(&self) -> Option<Found<H>> {
        match self {
            Held::Kept { object, allowed, hold } => {
                Some(Found { object: object.clone(), allowed: *allowed, hold: Some(hold.clone()) })
            }
            Held::Temporary { object, hold } => {
                let hold = hold.upgrade()?;
                let object = match object {
                    Temporary::Event(event) => Object::Event(event.upgrade()?),
                    Temporary::Semaphore(semaphore) => Object::Semaphore(semaphore.upgrade()?),
                    Temporary::Mutant(mutant) => Object::Mutant(mutant.upgrade()?),
                    Temporary::Timer(timer) => Object::Timer(timer.upgrade()?),
                    Temporary::Job(job) => Object::Job(job.upgrade()?),
                    Temporary::Section(section) => Object::Section(section.upgrade()?),
                    Temporary::Directory(directory) => Object::Directory(directory.upgrade()?),
                    Temporary::Link(link) => Object::Link(link.upgrade()?),
                    Temporary::Completion(port) => Object::Completion(port.upgrade()?),
                    Temporary::Dxgk(bundle) => Object::Dxgk(bundle.upgrade()?),
                    Temporary::WaitPacket(packet) => Object::WaitPacket(packet.upgrade()?),
                    Temporary::Port(port) => Object::Port(port.upgrade()?),
                };
                Some(Found { object, allowed: u32::MAX, hold: Some(hold) })
            }
        }
    }
    fn alive(&self) -> bool {
        match self {
            Held::Kept { .. } => true,
            Held::Temporary { hold, .. } => hold.strong_count() > 0,
        }
    }
}

// 持锁时只查表、改表，不调用对象的代码（对象丢掉也在放开锁以后），所以上一个持锁的线程崩了，表也是完整的
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 不分大小写时比的样子：每个字换成大写。换出来不止一个字、或者超出两个字节的不换：非 ASCII 的没问过
pub fn key(part: &[u16]) -> Vec<u16> {
    part.iter().copied().map(key_unit).collect()
}

/// 和 [`key`] 一样。注册表比两个名字时只换不一样的单元，不用为每个单元建一个数组。
pub fn key_unit(unit: u16) -> u16 {
    let Some(c) = char::from_u32(u32::from(unit)) else { return unit };
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(one), None) => u16::try_from(u32::from(one)).unwrap_or(unit),
        _ => unit,
    }
}

impl Kind {
    /// `NtQueryDirectoryObject` 说的种类名字（文档「Object Directories」「NtQueryDirectoryObject」；题 Window/drives_list_* 打的是
    /// `SymbolicLink`、`Directory`，别的几种照 NtQueryObject 答的类型名，见 [`crate::object`]）
    fn type_name(self) -> &'static str {
        match self {
            Kind::Directory => "Directory",
            Kind::Section => "Section",
            Kind::Event => "Event",
            Kind::Semaphore => "Semaphore",
            Kind::Mutant => "Mutant",
            Kind::Link => "SymbolicLink",
            Kind::Timer => "Timer",
            Kind::Job => "Job",
            Kind::Completion => "IoCompletion",
            Kind::DxgkResource => "DxgkSharedResource",
            Kind::DxgkSync => "DxgkSharedSyncObject",
            Kind::WaitPacket => "WaitCompletionPacket",
            Kind::Port => "ALPC Port",
            Kind::Other => "",
        }
    }
}

impl From<SharedKind> for Kind {
    fn from(kind: SharedKind) -> Kind {
        match kind {
            SharedKind::Event | SharedKind::AutoEvent => Kind::Event,
            SharedKind::Semaphore => Kind::Semaphore,
            SharedKind::Mutant => Kind::Mutant,
            SharedKind::Section => Kind::Section,
            SharedKind::Directory => Kind::Directory,
            SharedKind::Link => Kind::Link,
            SharedKind::DxgkResource => Kind::DxgkResource,
            SharedKind::DxgkSync => Kind::DxgkSync,
            // 在自己的目录里（[`crate::winstation`]），后三种没有名字
            SharedKind::WindowStation
            | SharedKind::Desktop
            | SharedKind::KmtResource
            | SharedKind::KmtMutex
            | SharedKind::KmtSync => Kind::Other,
        }
    }
}

impl<H: Host> Directory<H> {
    /// 只在这个进程里记着的：系统放的、程序建的里头不能共用的几种、表里放不下的
    fn list_own(&self) -> Vec<(Kind, Vec<u16>)> {
        // 找出来的对象拿着，放开锁以后才丢（见 [`lock`]）
        let alive: Vec<_> = lock(&self.entries)
            .values()
            .flatten()
            .filter_map(|entry| Some((entry.name.clone(), entry.held.found()?)))
            .collect();
        let own = |(_, found): &(_, Found<H>)| !found.hold.as_ref().is_some_and(|hold| hold.is_shared());
        alive.into_iter().filter(own).map(|(name, found)| (Kind::of(&found.object), name)).collect()
    }

    /// 不分大小写时取第一个还在的；分大小写时写法要一样（NtOpenSection/named_other_case_sensitive）
    fn find(&self, part: &[u16], ignore_case: bool) -> Option<Found<H>> {
        let entries = lock(&self.entries);
        let same = entries.get(&key(part))?;
        same.iter().filter(|entry| ignore_case || entry.name == part).find_map(|entry| entry.held.found())
    }

    /// 放进去。按同样的规则已经找得到还在的对象，就不放，给出原来的
    fn put(&self, part: &[u16], held: Held<H>, ignore_case: bool) -> Result<(), Found<H>> {
        let mut entries = lock(&self.entries);
        let key = key(part);
        if let Some(same) = entries.get(&key) {
            let existing =
                same.iter().filter(|entry| ignore_case || entry.name == part).find_map(|entry| entry.held.found());
            if let Some(existing) = existing {
                return Err(existing);
            }
        }
        // 顺手清掉已经没人用的名字
        entries.retain(|_, same| {
            same.retain(|entry| entry.held.alive());
            !same.is_empty()
        });
        entries.entry(key).or_default().push(Entry { name: part.to_vec(), held });
        Ok(())
    }
}

/// 程序在哪个会话里跑：1。文档「Kernel object namespaces」：会话 0 只给服务用，第一个登录的用户是会话 1；
/// 真 Windows 上程序也不在会话 0（NtOpenSymbolicLinkObject/local 指的不是 `\BaseNamedObjects`）。PEB 里写的也是它。
pub const SESSION: u32 = 1;

/// 会话的 BaseNamedObjects 在共用的表里的号（[`Common`]）
const IN_SESSION: u8 = 2;

/// 盘的设备叫 `\Device\HarddiskVolume<几号>`（题 Window/drives_dos_c；号每台机器不一样）：A: 是 1 号，往后一个盘符加一
pub const DEVICE_NUMBER_OF_A: u32 = 1;

/// `\Device` 里的设备，真 Windows 上一直在的：当链接、目录、事件、section 打开都是 C0000024，后面还写着什么也一样
/// （tools/nt-answers/devtype.c）。打开设备本身归文件那边（[`crate::dos`]），名字树里没有它们，列 `\Device` 列不出来。
/// 盘的设备（HarddiskVolume 几）没在这里，答的是没有这个名字
const DEVICES: [&str; 9] = ["Afd", "CNG", "ConDrv", "KsecDD", "Mailslot", "Mup", "NamedPipe", "Nsi", "Null"];

/// 设备都在 `\Device` 里：底座的名字树没有它们，只有指着它们的链接
const DEVICE: [u16; 7] = [b'D' as u16, b'E' as u16, b'V' as u16, b'I' as u16, b'C' as u16, b'E' as u16, BACKSLASH];

/// 链接一个指一个，最多跟这么多次，再多就答 C0000034（一圈圈指回来的，NtCreateSymbolicLinkObject/loop、/loop_walk、/loop_create）
const MOST_HOPS: u32 = 32;

/// 整棵树。开始时有 `\`、`\BaseNamedObjects`、`\KnownDlls`、`\Sessions`，和会话 [`SESSION`] 的 `BaseNamedObjects`。
///
/// 程序的「Local\」名字放在会话的目录里（文档「Kernel object namespaces」）：kernelbase 照 PEB 的会话号找
/// `\Sessions\<会话号>\BaseNamedObjects`（tools/nt-answers/probe.c 的 named_objects 也这么找）。
/// 两个 BaseNamedObjects 里各有三个链接：`Local` 指自己，`Global` 指 `\BaseNamedObjects`，`Session` 指 `\Sessions\BNOLINKS`
/// （NtOpenSymbolicLinkObject/local、/global、/session、/global_directory_local、/global_directory_global、/global_directory_session）；
/// `\Sessions\BNOLINKS` 里按会话号起名的链接指会话的 BaseNamedObjects（/own_session_in_bnolinks）。
/// 会话 0 的目录有，里面没有 BaseNamedObjects：找 `\Sessions\0\BaseNamedObjects` 是 C0000034，不是上一级找不到的 C000003A
/// （/sessions_0_bno、NtOpenDirectoryObject/sessions_0_bno）。
pub struct Names<H: Host> {
    root: Arc<Directory<H>>,
    /// 几个进程共用的表，宿主启动时给（[`Names::share_with`]）；没给的只在这个进程里
    shelf: OnceLock<&'static dyn Shelf>,
    /// 几个进程共用的目录，这个进程里还有人拿着的，按表里的号（[`Record::serial`]，不会重）：同一个目录在这个进程里只有一份。
    /// 只在这个进程里的名字（计时器、作业、完成端口、有文件的 section）记在那一份里，每走到一次就做一份新的，下回就找不到了
    /// （tools/nt-answers/names.c 的 `path_*`）
    known: Mutex<HashMap<u64, Weak<Directory<H>>>>,
    /// `\Device`（[`DEVICES`]）
    devices: Arc<Directory<H>>,
}

impl<H: Host> Default for Names<H> {
    fn default() -> Self {
        let root = Arc::new(Directory::new(false, None));
        let _ = root.path.set(vec![BACKSLASH]);
        let devices = Arc::new(Directory::new(false, None));
        let names = Names { root, shelf: OnceLock::new(), known: Mutex::default(), devices };
        names.keep("\\Device", Object::Directory(Arc::clone(&names.devices)), u32::MAX).expect("一开始的目录");
        let session = format!("\\Sessions\\{SESSION}\\BaseNamedObjects");
        // 程序能在两个 BaseNamedObjects 里建对象（NtCreateEvent/through_local、/through_global），\KnownDlls 不能；
        // \Sessions 那几个没问过，不让建
        let directories = [
            ("\\BaseNamedObjects".to_string(), true, Some(Common { number: 1, within: None })),
            ("\\KnownDlls".to_string(), false, None),
            ("\\Sessions".to_string(), false, None),
            ("\\Sessions\\BNOLINKS".to_string(), false, None),
            ("\\Sessions\\0".to_string(), false, None),
            (format!("\\Sessions\\{SESSION}"), false, None),
            (session.clone(), true, Some(Common { number: IN_SESSION, within: None })),
            // 借来的 user32 建窗口站、桌面时先打开它当根目录；里面的东西另外记（[`crate::winstation`]）
            (format!("\\Sessions\\{SESSION}\\Windows"), false, None),
            (format!("\\Sessions\\{SESSION}\\Windows\\WindowStations"), false, None),
            ("\\GLOBAL??".to_string(), false, None),
        ];
        for (path, open_to_programs, shared) in directories {
            let directory = Object::Directory(Arc::new(Directory::new(open_to_programs, shared)));
            // chromium/secdirs.c 的 knowndlls maximum：只能查、走过和读权限。别的目录沿用原来的范围。
            let allowed = if path == r"\KnownDlls" { 0x2_0003 } else { u32::MAX };
            names.keep(&path, directory, allowed).expect("一开始的目录");
        }
        // 盘符这些 MS-DOS 设备名（文档「Naming Files, Paths, and Namespaces」的 NT Namespaces）：`\??` 是目录，不是链接
        // （Window/drives_link_question）。真 Windows 上它是这次登录自己的，里面找不到的到 `\GLOBAL??` 里找，列出来也没有 C:
        // （Window/drives_list_question）；底座只有一次登录，两个名字是同一个目录。借来的 kernelbase 列 `\DosDevices\` 找盘符，
        // 所以 `\??` 里要看得见 C:，GetLogicalDrives 才和真 Windows 一样（Window/drives_mask）
        let global = names.locate(&Handles::default(), &Name::absolute("\\GLOBAL??\\NUL", 0), Goal::KEEP);
        let global = global.map(|place| place.directory).expect("刚放的目录");
        names.keep("\\??", Object::Directory(global), u32::MAX).expect("一开始的目录");
        let mut links = vec![(format!("\\Sessions\\BNOLINKS\\{SESSION}"), session.clone())];
        // Window/drives_link_*：真 Windows 上指着谁
        for (name, target) in [
            ("\\DosDevices", "\\??"),
            ("\\SystemRoot", "\\Device\\BootDevice\\Windows"),
            ("\\GLOBAL??\\Global", "\\GLOBAL??"),
            ("\\GLOBAL??\\GLOBALROOT", ""),
            ("\\GLOBAL??\\NUL", "\\Device\\Null"),
            ("\\GLOBAL??\\CON", "\\Device\\ConDrv\\Console"),
            ("\\GLOBAL??\\PIPE", "\\Device\\NamedPipe"),
            ("\\GLOBAL??\\UNC", "\\Device\\Mup"),
            // twenty/drives.c 的 links
            ("\\GLOBAL??\\AUX", "\\DosDevices\\COM1"),
            ("\\GLOBAL??\\PRN", "\\DosDevices\\LPT1"),
            ("\\GLOBAL??\\MAILSLOT", "\\Device\\MailSlot"),
            ("\\GLOBAL??\\CONIN$", "\\Device\\ConDrv\\CurrentIn"),
            ("\\GLOBAL??\\CONOUT$", "\\Device\\ConDrv\\CurrentOut"),
            ("\\GLOBAL??\\MountPointManager", "\\Device\\MountPointManager"),
            ("\\GLOBAL??\\PhysicalDrive0", "\\Device\\Harddisk0\\DR0"),
        ] {
            links.push((name.to_string(), target.to_string()));
        }
        for directory in ["\\BaseNamedObjects", &session] {
            for (name, target) in
                [("Local", directory), ("Global", "\\BaseNamedObjects"), ("Session", "\\Sessions\\BNOLINKS")]
            {
                links.push((format!("{directory}\\{name}"), target.to_string()));
            }
        }
        for (path, target) in links {
            // 链接要什么权限都给：没问过
            names.keep(&path, Object::Link(Arc::new(Link::new(&target))), u32::MAX).expect("一开始的链接");
        }
        // 那些 dll 在哪个文件夹。真 Windows 上程序打得开、只读（objnames.c 的 `a link`）
        let system = Object::Link(Arc::new(Link::new(r"C:\Windows\System32")));
        names.keep(r"\KnownDlls\KnownDllPath", system, 0x2_0001).expect("系统文件夹的链接");
        names
    }
}

/// 名字指到哪里：在哪个目录里、叫什么、现在有没有。没有最后一段的，指的就是那个目录本身。
struct Place<H: Host> {
    directory: Arc<Directory<H>>,
    last: Option<Vec<u16>>,
    found: Option<Found<H>>,
}

/// 走一个名字为的是什么（[`Names::locate`]）
#[derive(Clone, Copy)]
struct Goal {
    ignore_case: bool,
    /// 最后一段是链接时停在它上面，不跟过去
    link_itself: bool,
    /// 要在那里建
    creating: bool,
}

impl Goal {
    /// 系统自己放的（[`Names::keep`]）
    const KEEP: Goal = Goal { ignore_case: true, link_itself: true, creating: true };
    const FIND: Goal = Goal { ignore_case: true, link_itself: false, creating: false };
}

/// 从一个目录往下走到了哪里
enum Walked<H: Host> {
    There(Place<H>),
    /// 碰到链接了，和它后面还剩的（不是空的话以 \ 开头）
    Link(Arc<Link>, Vec<u16>),
}

/// section 的内存、文件
type Source<H> = <<H as Host>::Pages as crate::space::Pages>::Source;
/// 在共用的表里建：新的那个，或者 Err(名字已经有了的那个)
type Made<H> = Result<Found<H>, Found<H>>;

impl<H: Host> Names<H> {
    /// 名字指到哪里。碰到符号链接就把走过的那一段换成链接里写的，从根再走一遍（NtCreateEvent/through_local、/through_local_twice、
    /// NtOpenSymbolicLinkObject/global_through_local），大小写一直照程序这次给的比（NtCreateSymbolicLinkObject/target_other_case）。
    /// 最后一段是链接也跟，建的时候也是：指着的名字还没有，就建在那一头（/dangling_create、/dangling_created_there）；
    /// 只有建、打开链接本身的（`goal.link_itself`）停在它上面。
    fn locate(&self, handles: &Handles<Object<H>>, name: &Name, goal: Goal) -> Result<Place<H>, Status> {
        let text = name.text.as_deref().unwrap_or_default();
        let (mut directory, rest) = if name.root == 0 {
            // 没给目录，名字要从根写起：空的、不以 \ 开头的都是 C000003B（NtOpenDirectoryObject/empty_name、/relative_without_root）
            match text.split_first() {
                Some((&BACKSLASH, rest)) => (Arc::clone(&self.root), rest),
                _ => return Err(Status::OBJECT_PATH_SYNTAX_BAD),
            }
        } else {
            // 给了目录：句柄关了是 C0000008（/closed_root）；不是目录是 C0000024（/root_is_a_section）。
            // 句柄有哪几种权限不看（NtCreateDirectoryObject/handle_with_only_*）
            let Opened { object, .. } = handles.get(name.root)?;
            let Object::Directory(directory) = object else { return Err(Status::OBJECT_TYPE_MISMATCH) };
            // 名字的指针是空的：C0000033（/null_name_with_root）；没给目录时和空名字一样，C000003B（/null_name）
            if name.text.is_none() {
                return Err(Status::OBJECT_NAME_INVALID);
            }
            // 名字不能再从根写起（/leading_slash_with_root）
            if text.first() == Some(&BACKSLASH) {
                return Err(Status::OBJECT_PATH_SYNTAX_BAD);
            }
            (directory, text)
        };
        let mut rest = rest.to_vec();
        for _ in 0..=MOST_HOPS {
            // 根本身（/root），给的目录本身（/empty_name_with_root）
            if rest.is_empty() {
                return Ok(Place { directory, last: None, found: None });
            }
            let (link, after) = match self.walk(directory, &rest, goal)? {
                Walked::There(place) => return Ok(place),
                Walked::Link(link, after) => (link, after),
            };
            // 换好以后不从根写起的、空的：C0000033（NtCreateSymbolicLinkObject/relative_target、/relative_walk、/empty_open_directory）；
            // 指着空的，后面还有 \ 开头的一段就行（/empty_walk，`\GLOBAL??\GLOBALROOT` 是这么用的）
            let whole = [link.target(), &after].concat();
            let Some((&BACKSLASH, from_root)) = whole.split_first() else { return Err(Status::OBJECT_NAME_INVALID) };
            // 跟到设备上去了：那边的名字归文件系统，找到的不是名字树里的东西（Window/drives_link_c_slash）
            if key(from_root).starts_with(&DEVICE) {
                return Err(Status::OBJECT_TYPE_MISMATCH);
            }
            rest = from_root.to_vec();
            directory = Arc::clone(&self.root);
        }
        Err(Status::OBJECT_NAME_NOT_FOUND)
    }

    /// 从 `directory` 往下走 `rest`（不以 \ 开头，不是空的），走到最后一段，或者碰到链接。中间的每一段都要是目录；
    /// 大小写照程序给的比（/through_local_lowercase 找不到 Local，/through_local_lowercase_insensitive 找得到）。
    fn walk(&self, mut directory: Arc<Directory<H>>, mut rest: &[u16], goal: Goal) -> Result<Walked<H>, Status> {
        loop {
            let end = rest.iter().position(|&unit| unit == BACKSLASH).unwrap_or(rest.len());
            let (part, after) = rest.split_at(end);
            // 两个 \ 连着、中间空了一段，结尾多一个 \：C0000033（/double_slash、/trailing_slash）
            if part.is_empty() {
                return Err(Status::OBJECT_NAME_INVALID);
            }
            // 建的时候最后一段先只看这个进程里的：几个进程共用的表，占一项时本来就要找一遍（[`Names::create_shared`]）
            let found = if goal.creating && after.is_empty() {
                directory.find(part, goal.ignore_case)
            } else {
                self.find(&directory, part, goal.ignore_case)?
            };
            directory = match found {
                None if self.is_a_device(&directory, part, goal.ignore_case) => {
                    return Err(Status::OBJECT_TYPE_MISMATCH)
                }
                Some(Found { object: Object::Link(link), .. }) if !(goal.link_itself && after.is_empty()) => {
                    return Ok(Walked::Link(link, after.to_vec()));
                }
                found if after.is_empty() => {
                    return Ok(Walked::There(Place { directory, last: Some(part.to_vec()), found }));
                }
                Some(Found { object: Object::Directory(next), .. }) => next,
                // 前面的某一段找不到：C000003A（/missing_parent，/missing_then_empty：后面再有空段也是它）
                None => return Err(Status::OBJECT_PATH_NOT_FOUND),
                // 是别的对象：C0000024（NtOpenSection/through_a_section）
                Some(_) => return Err(Status::OBJECT_TYPE_MISMATCH),
            };
            rest = &after[1..];
        }
    }

    /// `directory` 里叫 `part` 的。这个进程里没有的，再去几个进程共用的表里找（ADR 0288，Named/xp_set_event）
    fn find(&self, directory: &Arc<Directory<H>>, part: &[u16], ignore_case: bool) -> Result<Option<Found<H>>, Status> {
        match directory.find(part, ignore_case) {
            Some(found) => Ok(Some(found)),
            None => self.find_shared(directory, part, ignore_case),
        }
    }

    /// `directory` 是 `\Device`，`part` 是里面的设备
    fn is_a_device(&self, directory: &Arc<Directory<H>>, part: &[u16], ignore_case: bool) -> bool {
        Arc::ptr_eq(directory, &self.devices)
            && DEVICES.iter().any(|device| Self::device_name(part, device, ignore_case))
    }

    fn device_name(part: &[u16], device: &str, ignore_case: bool) -> bool {
        if ignore_case {
            key(part) == key(&device.encode_utf16().collect::<Vec<_>>())
        } else {
            part.iter().copied().eq(device.encode_utf16())
        }
    }

    /// `directory` 是不是放着盘符的那个（`\??`、`\GLOBAL??`）
    pub fn is_dos_devices(&self, directory: &Arc<Directory<H>>) -> bool {
        let there = self.locate(&Handles::default(), &Name::absolute(r"\??", 0), Goal::FIND);
        there.is_ok_and(|place| match place.found {
            Some(Found { object: Object::Directory(dos), .. }) => Arc::ptr_eq(&dos, directory),
            _ => false,
        })
    }

    /// `directory` 里面有什么（`NtQueryDirectoryObject`），照名字的大写排（真 Windows 的次序是散列出来的，文档没有说次序）。
    /// 几个进程共用的目录只有一份，谁建的都列（tools/nt-answers/names.c 的 `list_*`）：表里的，加上只在这个进程里的。
    /// 别的进程的计时器、作业、完成端口、有文件的 section 不在表里，还列不到
    pub fn list(&self, directory: &Directory<H>) -> Vec<crate::directory::Listed> {
        let shared = self.shelf.get().zip(directory.shared);
        let shared = shared.map(|(shelf, common)| shelf.listed(common.number, &common.name(&[]))).unwrap_or_default();
        let shared = shared.into_iter().map(|(kind, name)| (Kind::from(kind), name));
        let mut all: Vec<_> = shared.chain(directory.list_own()).map(|(kind, name)| (key(&name), name, kind)).collect();
        all.sort();
        all.into_iter().map(|(_, name, kind)| crate::directory::Listed { name, kind: kind.type_name() }).collect()
    }

    /// `NtOpenDirectoryObject`、`NtOpenSection`、`NtOpenSymbolicLinkObject` 这一类：按名字找，类型要对，找到了放进句柄表。
    /// `access` 照程序给的，通用权限、MAXIMUM_ALLOWED 在这里换（[`Object::open_with`]）。
    pub fn open(&self, handles: &Handles<Object<H>>, name: &Name, kind: Kind, access: u32) -> Result<Handle, Status> {
        let ignore_case = name.ignore_case(kind);
        // 最后一段是链接：打开链接本身时不跟（/global_through_local），打开别的就跟过去（NtOpenDirectoryObject/through_global）
        let place =
            self.locate(handles, name, Goal { ignore_case, link_itself: kind == Kind::Link, creating: false })?;
        let found = match place.last {
            // 给的目录本身、根目录本身。根目录是系统放的，权限照目录的给：没问过
            None => Found { object: Object::Directory(place.directory), allowed: u32::MAX, hold: None },
            // devtype.c：\Device\PhysicalMemory 是受保护的区段。只答拒绝或类型不对，
            // 不建区段，也不接触主机内存。按找到的父目录判断，别处同名的照常打开。
            Some(ref part)
                if Arc::ptr_eq(&place.directory, &self.devices)
                    && Self::device_name(part, "PhysicalMemory", ignore_case) =>
            {
                return Err(if kind == Kind::Section { Status::ACCESS_DENIED } else { Status::OBJECT_TYPE_MISMATCH });
            }
            // 最后一段找不到：C0000034（NtOpenDirectoryObject/missing、NtOpenSection/known_dll_missing、Named/open_missing）
            Some(_) => place.found.ok_or(Status::OBJECT_NAME_NOT_FOUND)?,
        };
        // 会话目录本身不是链接（NtOpenSymbolicLinkObject/session_directory_itself）
        if Kind::of(&found.object) != kind {
            return Err(Status::OBJECT_TYPE_MISMATCH);
        }
        // 一点权限都不要：C0000022（NtOpenSymbolicLinkObject/zero_access；打开文件也是，NtOpenFile/no_access）。目录、section 没问过
        if access == 0 {
            return Err(Status::ACCESS_DENIED);
        }
        // 系统放的只给允许的权限：C0000022（NtOpenSection/known_dll_all）
        let given = found.object.open_with(access, found.allowed)?;
        Ok(handles.insert_with(found.object, given, HandleFlags::from_attributes(name.flags), found.hold))
    }

    /// 带名字建的对象放进去，再放进句柄表。返回句柄，和成功时的状态码。
    ///
    /// 名字已经有了：类型不对是 C0000024，给不给 OBJ_OPENIF 都是（NtCreateSection/named_like_event、/named_like_event_openif；
    /// 和链接同名也是，NtCreateEvent/named_like_link、/named_like_link_openif）；
    /// 类型对，给了 OBJ_OPENIF 就打开原来的，状态码是 OBJECT_NAME_EXISTS（/named_again_openif），没给是 C0000035（/named_again）。
    /// 原来的对象打开时，新建的这个直接丢掉，大小也照原来的（/named_again_openif_size）。
    /// 程序不能建名字的目录（`\KnownDlls`）：C0000022（/named_in_known_dlls）；名字已经在那儿的照上面的
    /// （/named_like_link：`Local` 指着的会话目录在 `\Sessions\1` 里）。
    pub fn insert(
        &self,
        handles: &Handles<Object<H>>,
        name: &Name,
        object: Object<H>,
        access: u32,
    ) -> Result<(Handle, Status), Status> {
        if name.flags & OBJ_PERMANENT != 0 {
            return Err(Status::PRIVILEGE_NOT_HELD);
        }
        let kind = Kind::of(&object);
        let (ignore_case, is_link) = (name.ignore_case(kind), kind == Kind::Link);
        let goal = Goal { ignore_case, link_itself: is_link, creating: true };
        // 别的进程建的链接，占的时候才知道有它：这时已经放进这棵树了，拿着它再走一遍，就跟过去
        let mut links = Vec::new();
        let made = loop {
            let Place { directory, last, found } = self.locate(handles, name, goal)?;
            // 名字指的是一个目录本身：没问过
            let Some(last) = last else { return Err(Status::OBJECT_NAME_COLLISION) };
            if let Some(found) = found {
                break Err(found);
            }
            if !directory.open_to_programs {
                return Err(Status::ACCESS_DENIED);
            }
            let theirs = || self.find_shared(&directory, &last, ignore_case);
            let shared = match object.secure_by_name(&directory.security, directory.is_the_sessions()) {
                // 只在这个进程里的几种，也不能和别的进程建的重名
                Ok(()) => match self.create_shared(&directory, &last, ignore_case, &object)? {
                    None => theirs()?.map(Err),
                    made => made,
                },
                // 目录不准在里头建：名字已经有了的先算有了（chromium/secdirs.c 的 `later`），别的进程建的也是
                Err(status) => Some(Err(theirs()?.ok_or(status)?)),
            };
            match shared {
                Some(Err(link)) if !is_link && matches!(link.object, Object::Link(_)) => links.push(link),
                Some(made) => break made,
                None => {
                    let path = directory.path_of(&last);
                    if let Object::Directory(new) = &object {
                        let _ = new.path.set(path.clone());
                    }
                    let hold = Arc::new(NameHold::default().inside(directory.clone()).called(path));
                    let held = Held::temporary(&object, &hold).ok_or(Status::NOT_IMPLEMENTED)?;
                    let made = directory.put(&last, held, ignore_case);
                    break made.map(|()| Found { object, allowed: u32::MAX, hold: Some(hold) });
                }
            }
            if links.len() > MOST_HOPS as usize {
                return Err(Status::OBJECT_NAME_NOT_FOUND);
            }
        };
        let flags = HandleFlags::from_attributes(name.flags);
        match made {
            Ok(new) => {
                let given = new.object.new_with(access)?;
                Ok((handles.insert_with(new.object, given, flags, new.hold), Status::SUCCESS))
            }
            Err(existing) if Kind::of(&existing.object) != kind => Err(Status::OBJECT_TYPE_MISMATCH),
            Err(_) if name.flags & OBJ_OPENIF == 0 => Err(Status::OBJECT_NAME_COLLISION),
            Err(existing) => {
                let given = existing.object.open_with(access, existing.allowed)?;
                let handle = handles.insert_with(existing.object, given, flags, existing.hold);
                // 链接答的是 0，不是 OBJECT_NAME_EXISTS，拿到的一样是原来那个（NtCreateSymbolicLinkObject/open_if）
                Ok((handle, if is_link { Status::SUCCESS } else { Status::OBJECT_NAME_EXISTS }))
            }
        }
    }

    /// 几个进程共用的表（ADR 0288）。只认第一次给的
    pub fn share_with(&self, shelf: &'static dyn Shelf) {
        let _ = self.shelf.set(shelf);
    }

    /// 共用的目录里这个进程没有的名字，去表里找；找到了照它做一个对象，也放进这个进程的树里（同一个进程以后直接找到）
    fn find_shared(
        &self,
        directory: &Arc<Directory<H>>,
        last: &[u16],
        ignore_case: bool,
    ) -> Result<Option<Found<H>>, Status> {
        let Some((shelf, common)) = self.shelf.get().zip(directory.shared) else { return Ok(None) };
        let record = shelf.find(common.number, &common.name(last), ignore_case);
        record.map(|record| self.adopt(directory, common, last, ignore_case, &record, None)).transpose()
    }

    /// 表里的一项是目录：这个进程里还有人拿着它的就是那一份（[`Names::known`]）
    fn shared_directory(&self, common: Common, record: &Record) -> Arc<Directory<H>> {
        let mut known = lock(&self.known);
        if let Some(there) = known.get(&record.serial).and_then(Weak::upgrade) {
            return there;
        }
        known.retain(|_, directory| directory.strong_count() > 0);
        let directory = Directory::new(true, Some(Common { within: Some(record.serial), ..common }));
        let directory = Arc::new(Directory { security: Secured::shared(record), ..directory });
        if let Some(path) = shared_path(record.shelf, record.serial) {
            let _ = directory.path.set(path);
        }
        known.insert(record.serial, Arc::downgrade(&directory));
        directory
    }

    /// 表里的一项做成这个进程的对象，放进 `directory`。同一个进程里两条线程同时放的，用先放进去的那个。
    /// `made` 是这个进程刚给它建好的内存。
    ///
    /// section 的内存、链接的目标找不到（文件给人删了、打开的文件太多）：C000009A。不能当没有这个名字，
    /// 不然程序跟着再建一个，两个进程以为用着同一个，其实各用各的
    fn adopt(
        &self,
        directory: &Arc<Directory<H>>,
        common: Common,
        last: &[u16],
        ignore_case: bool,
        record: &Record,
        made: Option<Source<H>>,
    ) -> Result<Found<H>, Status> {
        let lost = || {
            if crate::telling() {
                use std::io::Write as _;
                let _ = writeln!(
                    std::io::stderr(),
                    "底座：几个进程共用的 {} 有名字，里头的东西读不到",
                    Kind::from(record.kind).type_name()
                );
            }
            Status::INSUFFICIENT_RESOURCES
        };
        let object = match record.kind {
            SharedKind::Event | SharedKind::AutoEvent => Object::Event(Arc::new(Event::shared(record))),
            SharedKind::Semaphore => Object::Semaphore(Arc::new(Semaphore::shared(record))),
            SharedKind::Mutant => Object::Mutant(Mutant::shared(record)),
            SharedKind::Section => Object::Section(Arc::new(Section::shared(record, made).ok_or_else(lost)?)),
            SharedKind::Directory => Object::Directory(self.shared_directory(common, record)),
            SharedKind::Link => Object::Link(Arc::new(Link::shared(record).ok_or_else(lost)?)),
            SharedKind::DxgkResource | SharedKind::DxgkSync => {
                Object::Dxgk(Arc::new(Bundle::shared(record).ok_or_else(lost)?))
            }
            // 在自己的目录里，不会在这里找到（[`crate::winstation`]），后三种没有名字
            SharedKind::WindowStation
            | SharedKind::Desktop
            | SharedKind::KmtResource
            | SharedKind::KmtMutex
            | SharedKind::KmtSync => return Err(lost()),
        };
        let hold = Arc::new(NameHold::shared(record).inside(directory.clone()));
        let held = Held::temporary(&object, &hold).expect("共用的几种都能有名字");
        Ok(match directory.put(last, held, ignore_case) {
            Ok(()) => Found { object, allowed: u32::MAX, hold: Some(hold) },
            Err(existing) => existing,
        })
    }

    /// 在共用的目录里建事件、信号量、互斥体、section、目录、链接（ADR 0288）。不是共用的目录、别的种类、没有表、表里放不下的答 None，
    /// 照只在这个进程里建。表里已经有了的答 Err(那一个)，规矩和只在这个进程里的一样
    /// （Named/event_twice、/mutex_twice、/semaphore_twice、/xp_create_exists、/xp_single_instance、NtCreateDirectoryObject/xp_child_sees）。
    /// 新建的互斥体程序要一开始就拥有，建好了再拿；原来就有的这一条不管（文档「CreateMutexW」的 bInitialOwner）
    fn create_shared(
        &self,
        directory: &Arc<Directory<H>>,
        last: &[u16],
        ignore_case: bool,
        object: &Object<H>,
    ) -> Result<Option<Made<H>>, Status> {
        let Some((shelf, common)) = self.shelf.get().zip(directory.shared) else { return Ok(None) };
        let fresh = match object {
            Object::Event(event) => event.fresh(),
            Object::Semaphore(semaphore) => semaphore.fresh(),
            Object::Mutant(_) => Mutant::fresh(),
            Object::Section(section) => match section.fresh() {
                Some(fresh) => fresh,
                None => return Ok(None),
            },
            Object::Directory(_) => Fresh { kind: SharedKind::Directory, state: 0, extra: 0, security: Vec::new() },
            Object::Link(_) => Fresh { kind: SharedKind::Link, state: 0, extra: 0, security: Vec::new() },
            Object::Dxgk(bundle) => bundle.fresh(),
            _ => return Ok(None),
        };
        let fresh = Fresh { security: object.handed_security(), ..fresh };
        // section 的内存、链接的目标先备好，别的进程才找得到这一项；备不出来的只在这个进程里建
        let (memory, size) = (Cell::new(None), fresh.extra);
        let ready = |serial| match object {
            Object::Section(_) => {
                let source = <Source<H> as crate::section::Source>::shared(serial, size, true);
                let made = source.is_some();
                memory.set(source);
                made
            }
            Object::Link(link) => link.write_to(*shelf, serial),
            _ => true,
        };
        let Some((record, existed)) = shelf.create(common.number, &common.name(last), ignore_case, fresh, &ready)
        else {
            return Ok(None);
        };
        let found = self.adopt(directory, common, last, ignore_case, &record, memory.take())?;
        if existed {
            return Ok(Some(Err(found)));
        }
        if let (Object::Mutant(mine), Object::Mutant(new)) = (object, &found.object) {
            if mine.owned_by_me() {
                let _ = new.take();
            }
        }
        Ok(Some(Ok(found)))
    }

    /// 现在有的盘就是 `letters`（大写）这些：新的放上，不在里面的撤掉
    pub fn set_drives(&self, letters: &[u8]) {
        let place = self.locate(&Handles::default(), &Name::absolute("\\GLOBAL??\\NUL", 0), Goal::KEEP);
        let Ok(Place { directory, .. }) = place else { return };
        let gone = |name: &[u16]| match name {
            [letter, colon] if *colon == u16::from(b':') => u8::try_from(*letter).is_ok_and(|l| !letters.contains(&l)),
            _ => crate::control::whole::volume_named(name).is_some_and(|l| !letters.contains(&l)),
        };
        // 撤掉的放开锁以后才丢（见 [`lock`]）
        let removed: Vec<_> = {
            let mut entries = lock(&directory.entries);
            let names: Vec<_> = entries.keys().filter(|name| gone(name)).cloned().collect();
            names.iter().filter_map(|name| entries.remove(name)).collect()
        };
        drop(removed);
        letters.iter().for_each(|&letter| self.add_drive(letter));
    }

    /// 有了一个盘（[`DEVICE_NUMBER_OF_A`]）：`\GLOBAL??` 里放上它的盘符，指着设备的名字
    pub fn add_drive(&self, letter: u8) {
        let letter = letter.to_ascii_uppercase();
        let device = format!("\\Device\\HarddiskVolume{}", u32::from(letter - b'A') + DEVICE_NUMBER_OF_A);
        // 卷自己的名字也指着它（volumes.c 的 paths）
        for name in [format!("{}:", char::from(letter)), crate::control::whole::volume_name(letter)] {
            // 已经有的照旧
            let link = Object::Link(Arc::new(Link::new(&device)));
            let _ = self.keep(&format!("\\GLOBAL??\\{name}"), link, u32::MAX);
        }
    }

    /// 系统自己放、一直在的对象，比如 `\KnownDlls\ntdll.dll`、会话目录里的链接。`path` 从根写起，上一级要已经有了。程序打开它只能要 `allowed` 里的权限。
    pub fn keep(&self, path: &str, object: Object<H>, allowed: u32) -> Result<(), Status> {
        let place = self.locate(&Handles::default(), &Name::absolute(path, OBJ_CASE_INSENSITIVE), Goal::KEEP)?;
        let last = place.last.ok_or(Status::OBJECT_NAME_COLLISION)?;
        let path = place.directory.path_of(&last);
        if let Object::Directory(new) = &object {
            let _ = new.path.set(path.clone());
        }
        let held = Held::Kept { object, allowed, hold: Arc::new(NameHold::default().called(path)) };
        place.directory.put(&last, held, true).map_err(|_| Status::OBJECT_NAME_COLLISION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bare::{Bare, NoProcess};
    use crate::shared::tests::{FakeShelf, Store};

    type Os = Bare<NoProcess>;
    type Tree = (Names<Os>, Handles<Object<Os>>);

    /// devtype.c：同一名字，用区段、目录、事件和符号链接四种方式打开。
    #[test]
    fn protected_section_cannot_be_opened() -> Result<(), Status> {
        let (tree, handles) = Tree::default();
        let path = Name::absolute(r"\Device\PhysicalMemory", OBJ_CASE_INSENSITIVE);
        assert_eq!(tree.open(&handles, &path, Kind::Section, 1), Err(Status::ACCESS_DENIED));
        for kind in [Kind::Directory, Kind::Event, Kind::Link] {
            assert_eq!(tree.open(&handles, &path, kind, 1), Err(Status::OBJECT_TYPE_MISMATCH));
        }
        let path = named("PhysicalMemory", OBJ_CASE_INSENSITIVE);
        tree.insert(&handles, &path, event(), 1)?;
        tree.open(&handles, &path, Kind::Event, 1)?;
        Ok(())
    }

    /// 几个「进程」，各有各的名字树和句柄表，共用一张表
    fn processes<const N: usize>() -> [Tree; N] {
        let store: &'static Store = Box::leak(Box::default());
        std::array::from_fn(|slot| {
            let tree = Tree::default();
            tree.0.share_with(FakeShelf::leak(slot as u32, store));
            tree
        })
    }
    fn named(last: &str, flags: u32) -> Name {
        Name::absolute(&format!("\\BaseNamedObjects\\{last}"), flags)
    }
    fn make(tree: &Tree, last: &str, object: Object<Os>) -> Result<Handle, Status> {
        tree.0.insert(&tree.1, &named(last, OBJ_CASE_INSENSITIVE), object, 0x2000000).map(|(handle, _)| handle)
    }
    fn open(tree: &Tree, last: &str, kind: Kind) -> Result<Handle, Status> {
        tree.0.open(&tree.1, &named(last, OBJ_CASE_INSENSITIVE), kind, 0x2000000)
    }
    fn object(tree: &Tree, handle: Handle) -> Object<Os> {
        tree.1.get(handle).unwrap().object
    }
    fn directory() -> Object<Os> {
        Object::Directory(Arc::new(Directory::made()))
    }
    fn event() -> Object<Os> {
        Object::Event(Arc::new(Event::new(false, false)))
    }
    fn port() -> Object<Os> {
        Object::Completion(Arc::default())
    }

    /// 目录是别的进程开着的，这个进程没有它的句柄，按整条路径在里头建只在这个进程里的（tools/nt-answers/names.c 的 `path_port`、
    /// `path_closed`、`path_maker_closed`、`path_deep`）：名字跟着这样东西的句柄走，不跟着目录的句柄；目录都关了就找不到了，
    /// 再建的同名目录里是空的
    #[test]
    fn a_name_made_by_path_lives_as_long_as_its_handle() {
        let [a, b] = &processes();
        let (missing, no_path) = (Status::OBJECT_NAME_NOT_FOUND, Status::OBJECT_PATH_NOT_FOUND);
        let room = make(a, "room", directory()).unwrap();
        let made = make(b, "room\\port", port()).unwrap();
        let again = open(b, "ROOM\\port", Kind::Completion).unwrap();
        assert!(object(b, made).same(&object(b, again)));
        assert_eq!(make(b, "room\\port", port()).err(), Some(Status::OBJECT_NAME_COLLISION));
        assert_eq!(make(b, "room\\port", event()).err(), Some(Status::OBJECT_TYPE_MISMATCH));
        b.1.close(made);
        assert_eq!(make(b, "room\\port", port()).err(), Some(Status::OBJECT_NAME_COLLISION));
        // 自己开过目录又关了，也一样
        let mine = open(b, "room", Kind::Directory).unwrap();
        b.1.close(mine);
        assert!(open(b, "room\\port", Kind::Completion).map(|handle| b.1.close(handle)).is_ok());
        b.1.close(again);
        assert_eq!(open(b, "room\\port", Kind::Completion).err(), Some(missing));
        let made = make(b, "room\\port", port()).unwrap();
        a.1.close(room);
        assert_eq!(open(b, "room\\port", Kind::Completion).err(), Some(no_path));
        let room = make(a, "room", directory()).unwrap();
        assert_eq!(open(b, "room\\port", Kind::Completion).err(), Some(missing));
        make(b, "room\\port", port()).unwrap();
        // 目录里的目录
        make(a, "room\\sub", directory()).unwrap();
        make(b, "room\\sub\\deep", port()).unwrap();
        open(b, "room\\sub\\deep", Kind::Completion).unwrap();
        // 建目录的那个先关，别的进程还开着：它建的还在
        make(a, "room\\its", port()).unwrap();
        open(b, "room", Kind::Directory).unwrap();
        a.1.close(room);
        open(a, "room\\its", Kind::Completion).unwrap();
        assert!(b.1.get(made).is_ok());
    }

    /// 表里的（事件这些）按整条路径开两次是同一个对象，不是两份（`twice_event`、`path_event_04`）
    #[test]
    fn opening_twice_by_path_gives_one_object() {
        let [a, b] = &processes();
        make(a, "room", directory()).unwrap();
        make(a, "room\\event", event()).unwrap();
        let [first, second] = [(); 2].map(|()| open(b, "room\\event", Kind::Event).unwrap());
        let (Object::Event(first), Object::Event(second)) = (object(b, first), object(b, second)) else { panic!() };
        assert!(Arc::ptr_eq(&first, &second));
    }

    /// 目录只有一份：谁建的都列得到，按建的人写的样子，各列一回；只在这个进程里的、系统放的也列；关了的不列；
    /// 目录里头的、同名的别的目录里的不混进来（tools/nt-answers/names.c 的 `list_*`）
    #[test]
    fn a_directory_lists_what_every_process_made() {
        let [a, b] = &processes();
        let list = |tree: &Tree, handle| {
            let Object::Directory(directory) = object(tree, handle) else { panic!() };
            let listed = tree.0.list(&directory).into_iter();
            listed.map(|one| format!("{}:{}", String::from_utf16_lossy(&one.name), one.kind)).collect::<Vec<_>>()
        };
        let link = || Object::Link(Arc::new(Link::new("\\BaseNamedObjects")));
        let (room, there) = (make(a, "room", directory()).unwrap(), open(b, "ROOM", Kind::Directory).unwrap());
        assert!(list(a, room).is_empty() && list(b, there).is_empty());
        make(a, "room\\Event", event()).unwrap();
        make(a, "room\\mutant", Object::Mutant(Mutant::new(false))).unwrap();
        make(a, "room\\semaphore", Object::Semaphore(Arc::new(Semaphore::new(0, 1).unwrap()))).unwrap();
        let sub = make(a, "room\\sub", directory()).unwrap();
        make(b, "room\\sub\\deep", event()).unwrap();
        let door = make(b, "room\\door", link()).unwrap();
        make(b, "beside", event()).unwrap();
        make(b, "room\\port", port()).unwrap();
        // b 用别的大小写打开过，还是列建的人写的那个，只一回
        open(b, "room\\EVENT", Kind::Event).unwrap();
        let shared = ["door:SymbolicLink", "Event:Event", "mutant:Mutant", "semaphore:Semaphore", "sub:Directory"];
        assert_eq!(list(a, room), shared);
        assert_eq!(list(b, there), [&shared[..3], &["port:IoCompletion"], &shared[3..]].concat());
        assert_eq!(list(a, sub), ["deep:Event"]);
        b.1.close(door);
        assert_eq!(list(a, room), shared[1..]);
        // 会话的 BaseNamedObjects：系统放的三个链接，和共用的
        let top = a.0.open(&a.1, &Name::absolute("\\BaseNamedObjects", 0), Kind::Directory, 1).unwrap();
        let links = ["Global:SymbolicLink", "Local:SymbolicLink"];
        assert_eq!(list(a, top), [&["beside:Event"], &links[..], &["room:Directory", "Session:SymbolicLink"]].concat());
    }

    /// 表里有这个名字，做不成这个进程的对象（目标读不到）：打开、再建都答不成，
    /// 不当没有，更不建出第二个同名的
    #[test]
    fn a_name_that_cannot_be_read_is_not_made_twice() {
        let [a, _b] = &processes();
        let shelf = a.0.shelf.get().unwrap();
        let fresh = Fresh { kind: SharedKind::Link, state: 0, extra: 0, security: Vec::new() };
        let name: Vec<u16> = "half".encode_utf16().collect();
        let _half = shelf.create(1, &name, false, fresh, &|_| true).unwrap();
        let link = || Object::Link(Arc::new(Link::new("\\BaseNamedObjects")));
        let nothing = Status::INSUFFICIENT_RESOURCES;
        assert_eq!(make(a, "half", link()).err(), Some(nothing));
        assert_eq!(make(a, "half", event()).err(), Some(nothing));
        assert_eq!(make(a, "half", port()).err(), Some(nothing));
        assert_eq!(open(a, "half", Kind::Link).err(), Some(nothing));
        assert_eq!(open(a, "half\\x", Kind::Event).err(), Some(nothing));
        assert_eq!(open(a, "other", Kind::Link).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    }

    /// 记着的目录不越攒越多
    #[test]
    fn known_directories_are_forgotten() {
        let [a] = &processes();
        for n in 0..50 {
            let made = make(a, &format!("room{n}"), directory()).unwrap();
            a.1.close(made);
        }
        assert!(lock(&a.0.known).len() <= 1);
    }
}
