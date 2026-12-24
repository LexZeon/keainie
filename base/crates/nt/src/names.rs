// SPDX-License-Identifier: LGPL-2.1-or-later
//! 有名字的对象（ADR 0147）：一棵目录树，在本进程里。两个 BaseNamedObjects 里的事件、互斥体、信号量几个进程共用（ADR 0288）：
//! 这个进程里没有时去宿主给的表（[`Shelf`]）里找、建，找到的也放进这棵树，这个进程的句柄都关了再从树上没掉。`NtOpenDirectoryObject`、`NtOpenSection`、
//! `NtOpenSymbolicLinkObject`、带名字的 `NtCreateSection`、`NtCreateEvent` 用它。走名字时碰到符号链接就跟过去（ADR 0185）。
//!
//! 依据：文档「OBJECT_ATTRIBUTES structure」「InitializeObjectAttributes macro」「Kernel object namespaces」「CreateFileMapping」，
//! 和 tools/nt-answers/q_names.h 的题（题目名写在规则旁边）。没问过的写着「没问过」，下一批题问（docs/research/nt-answers.md）。

use crate::handles::{Handle, HandleFlags, Handles, NameHold, Opened};
use crate::link::Link;
use crate::section::Section;
use crate::shared::{Record, SharedKind, Shelf};
use crate::space::Pages;
use crate::{Event, Host, Memory, Mutant, Object, Semaphore, Status};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

/// 名字不分大小写（文档「InitializeObjectAttributes macro」）
pub const OBJ_CASE_INSENSITIVE: u32 = 0x40;
/// 文档「OBJECT_ATTRIBUTES」：子进程能继承这个句柄（[`crate::handles::HandleFlags`]）
pub const OBJ_INHERIT: u32 = 2;
/// 建的时候这个名字已经有了，就打开原来的（同上）
pub const OBJ_OPENIF: u32 = 0x80;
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Directory,
    Section,
    Event,
    Semaphore,
    Mutant,
    Link,
    Timer,
    Job,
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
            Object::File(_)
            | Object::Process(_)
            | Object::Thread(_)
            | Object::Token(_)
            | Object::Key(_)
            | Object::User(_)
            | Object::Completion(_)
            | Object::Keyed(_) => Kind::Other,
        }
    }
}

/// 一个目录。里面的名字按大写排，原来的写法另外记着：分大小写地建，只差大小写的可以有好几个
/// （NtCreateSection/named_other_case_sensitive），分大小写地找时比写法。
pub struct Directory<H: Host> {
    entries: Mutex<BTreeMap<Vec<u16>, Vec<Entry<H>>>>,
    /// 程序能不能在这里建有名字的对象。`\KnownDlls` 不能：C0000022（NtCreateSection/named_in_known_dlls）；根目录没问过，也不能
    open_to_programs: bool,
    /// 几个进程共用的目录在表里的号（ADR 0288）：`\BaseNamedObjects` 是 1，会话的是 2；别的目录只在这个进程里
    shared: Option<u8>,
}

impl<H: Host> Directory<H> {
    fn new(open_to_programs: bool, shared: Option<u8>) -> Directory<H> {
        Directory { entries: Mutex::default(), open_to_programs, shared }
    }
    /// 是不是会话的 BaseNamedObjects（里面的对象没说 DACL 时用另一份，[`Object::secure_by_name`]）
    fn is_the_sessions(&self) -> bool {
        self.shared == Some(IN_SESSION)
    }
}

struct Entry<H: Host> {
    name: Vec<u16>,
    held: Held<H>,
}

/// 系统放的一直在，程序只能按 `allowed` 里的权限打开；程序建的记弱引用，最后一个句柄关了名字就没了（NtOpenSection/gone_after_last_close），
/// 视图还映射着也一样（/named_while_mapped，见 [`NameHold`]）。
enum Held<H: Host> {
    Kept { object: Object<H>, allowed: u32 },
    Temporary { object: Temporary<H>, hold: Weak<NameHold> },
}

enum Temporary<H: Host> {
    Event(Weak<Event>),
    Semaphore(Weak<Semaphore>),
    Mutant(Weak<Mutant>),
    Timer(Weak<crate::timer::Timer>),
    Job(Weak<crate::job::Held<H::Process>>),
    Section(Weak<Section<<H::Pages as Pages>::Source>>),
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
            _ => return None,
        };
        Some(Held::Temporary { object, hold: Arc::downgrade(hold) })
    }
    fn found(&self) -> Option<Found<H>> {
        match self {
            Held::Kept { object, allowed } => Some(Found { object: object.clone(), allowed: *allowed, hold: None }),
            Held::Temporary { object, hold } => {
                let hold = hold.upgrade()?;
                let object = match object {
                    Temporary::Event(event) => Object::Event(event.upgrade()?),
                    Temporary::Semaphore(semaphore) => Object::Semaphore(semaphore.upgrade()?),
                    Temporary::Mutant(mutant) => Object::Mutant(mutant.upgrade()?),
                    Temporary::Timer(timer) => Object::Timer(timer.upgrade()?),
                    Temporary::Job(job) => Object::Job(job.upgrade()?),
                    Temporary::Section(section) => Object::Section(section.upgrade()?),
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
    let upper = |unit: u16| {
        let mut upper = char::from_u32(u32::from(unit))?.to_uppercase();
        match (upper.next(), upper.next()) {
            (Some(one), None) => u16::try_from(u32::from(one)).ok(),
            _ => None,
        }
    };
    part.iter().map(|&unit| upper(unit).unwrap_or(unit)).collect()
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
            Kind::Other => "",
        }
    }
}

impl<H: Host> Directory<H> {
    /// 里面有什么，照名字的大写排（真 Windows 的次序是散列出来的，文档没有说次序）。
    /// 几个进程共用的目录只列这个进程里已经有的
    pub fn list(&self) -> Vec<crate::directory::Listed> {
        // 找出来的对象拿着，放开锁以后才丢（见 [`lock`]）
        let alive: Vec<_> = lock(&self.entries)
            .values()
            .flatten()
            .filter_map(|entry| Some((entry.name.clone(), entry.held.found()?)))
            .collect();
        let kind = |found: &Found<H>| Kind::of(&found.object).type_name();
        alive.into_iter().map(|(name, found)| crate::directory::Listed { name, kind: kind(&found) }).collect()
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

/// 会话的 BaseNamedObjects 在共用的表里的号（[`Directory`] 的 `shared`）
const IN_SESSION: u8 = 2;

/// 盘的设备叫 `\Device\HarddiskVolume<几号>`（题 Window/drives_dos_c；号每台机器不一样）：A: 是 1 号，往后一个盘符加一
pub const DEVICE_NUMBER_OF_A: u32 = 1;

/// 设备都在 `\Device` 里：底座的名字树没有它们，只有指着它们的链接
const DEVICE: [u16; 7] = [b'D' as u16, b'E' as u16, b'V' as u16, b'I' as u16, b'C' as u16, b'E' as u16, BACKSLASH];

/// 链接一个指一个，最多跟这么多次。一圈圈指回来的：没问过，跟够了答 C000003A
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
}

impl<H: Host> Default for Names<H> {
    fn default() -> Self {
        let names = Names { root: Arc::new(Directory::new(false, None)), shelf: OnceLock::new() };
        let session = format!("\\Sessions\\{SESSION}\\BaseNamedObjects");
        // 程序能在两个 BaseNamedObjects 里建对象（NtCreateEvent/through_local、/through_global），\KnownDlls 不能；
        // \Sessions 那几个没问过，不让建
        let directories = [
            ("\\BaseNamedObjects".to_string(), true, Some(1)),
            ("\\KnownDlls".to_string(), false, None),
            ("\\Sessions".to_string(), false, None),
            ("\\Sessions\\BNOLINKS".to_string(), false, None),
            ("\\Sessions\\0".to_string(), false, None),
            (format!("\\Sessions\\{SESSION}"), false, None),
            (session.clone(), true, Some(IN_SESSION)),
            // 借来的 user32 建窗口站、桌面时先打开它当根目录；里面的东西另外记（[`crate::winstation`]）
            (format!("\\Sessions\\{SESSION}\\Windows"), false, None),
            (format!("\\Sessions\\{SESSION}\\Windows\\WindowStations"), false, None),
            ("\\GLOBAL??".to_string(), false, None),
        ];
        for (path, open_to_programs, shared) in directories {
            let directory = Object::Directory(Arc::new(Directory::new(open_to_programs, shared)));
            // 目录要什么权限都给：没问过
            names.keep(&path, directory, u32::MAX).expect("一开始的目录");
        }
        // 盘符这些 MS-DOS 设备名（文档「Naming Files, Paths, and Namespaces」的 NT Namespaces）：`\??` 是目录，不是链接
        // （Window/drives_link_question）。真 Windows 上它是这次登录自己的，里面找不到的到 `\GLOBAL??` 里找，列出来也没有 C:
        // （Window/drives_list_question）；底座只有一次登录，两个名字是同一个目录。借来的 kernelbase 列 `\DosDevices\` 找盘符，
        // 所以 `\??` 里要看得见 C:，GetLogicalDrives 才和真 Windows 一样（Window/drives_mask）
        let global = names.locate(&Handles::default(), &Name::absolute("\\GLOBAL??\\NUL", 0), true);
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
        names
    }
}

/// 名字指到哪里：在哪个目录里、叫什么。没有最后一段的，指的就是那个目录本身。
struct Place<H: Host> {
    directory: Arc<Directory<H>>,
    last: Option<Vec<u16>>,
}

impl<H: Host> Names<H> {
    fn locate(&self, handles: &Handles<Object<H>>, name: &Name, ignore_case: bool) -> Result<Place<H>, Status> {
        let text = name.text.as_deref().unwrap_or_default();
        let (start, rest) = if name.root == 0 {
            // 没给目录，名字要从根写起：空的、不以 \ 开头的都是 C000003B（NtOpenDirectoryObject/empty_name、/relative_without_root）
            match text.split_first() {
                Some((&BACKSLASH, rest)) => (Arc::clone(&self.root), rest),
                _ => return Err(Status::OBJECT_PATH_SYNTAX_BAD),
            }
        } else {
            // 给了目录：句柄关了是 C0000008（/closed_root）；不是目录是 C0000024（/root_is_a_section）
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
        // 根本身（/root），给的目录本身（/empty_name_with_root）
        if rest.is_empty() {
            return Ok(Place { directory: start, last: None });
        }
        self.walk(start, rest, ignore_case, &mut 0)
    }

    /// 从 `start` 往下走 `rest`（不以 \ 开头，不是空的），走到最后一段的上一级。中间的每一段都要是目录，
    /// 是符号链接就跟过去（NtCreateEvent/through_local、/through_local_twice、NtOpenSymbolicLinkObject/global_through_local）；
    /// 大小写照程序给的比（/through_local_lowercase 找不到 Local，/through_local_lowercase_insensitive 找得到）。
    fn walk(
        &self,
        start: Arc<Directory<H>>,
        rest: &[u16],
        ignore_case: bool,
        hops: &mut u32,
    ) -> Result<Place<H>, Status> {
        let parts: Vec<&[u16]> = rest.split(|&unit| unit == BACKSLASH).collect();
        let (last, between) = parts.split_last().expect("split 至少给一段");
        let mut directory = start;
        for part in between {
            // 两个 \ 连着，中间空了一段：C0000033（/double_slash）
            if part.is_empty() {
                return Err(Status::OBJECT_NAME_INVALID);
            }
            let found = match directory.find(part, ignore_case) {
                Some(found) => Some(self.follow(found, hops)?.object),
                None => None,
            };
            directory = match found {
                Some(Object::Directory(next)) => next,
                // 前面的某一段找不到：C000003A（/missing_parent，/missing_then_empty：后面再有空段也是它）
                None => return Err(Status::OBJECT_PATH_NOT_FOUND),
                // 是别的对象：C0000024（NtOpenSection/through_a_section）
                Some(_) => return Err(Status::OBJECT_TYPE_MISMATCH),
            };
        }
        // 结尾多一个 \，最后一段是空的：C0000033（/trailing_slash）
        if last.is_empty() {
            return Err(Status::OBJECT_NAME_INVALID);
        }
        Ok(Place { directory, last: Some(last.to_vec()) })
    }

    /// 找到的是符号链接就跟到它指的地方，一直跟到不是链接的（NtOpenDirectoryObject/through_local、NtCreateEvent/through_global）。
    /// 链接里写的名字从根写起；系统放的链接写法都和目录名一样，按不分大小写找。
    fn follow(&self, mut found: Found<H>, hops: &mut u32) -> Result<Found<H>, Status> {
        loop {
            let Object::Link(link) = &found.object else { return Ok(found) };
            let link = Arc::clone(link);
            *hops += 1;
            if *hops > MOST_HOPS {
                return Err(Status::OBJECT_PATH_NOT_FOUND);
            }
            let rest = match link.target().split_first() {
                Some((&BACKSLASH, rest)) => rest,
                // 指着空的就是根（Window/drives_link_globalroot）
                None => &[],
                Some(_) => return Err(Status::OBJECT_PATH_SYNTAX_BAD),
            };
            // 跟到设备上去了：那边的名字归文件系统，找到的不是名字树里的东西（Window/drives_link_c_slash）
            if key(rest).starts_with(&DEVICE) {
                return Err(Status::OBJECT_TYPE_MISMATCH);
            }
            found = if rest.is_empty() {
                Found { object: Object::Directory(Arc::clone(&self.root)), allowed: u32::MAX, hold: None }
            } else {
                let place = self.walk(Arc::clone(&self.root), rest, true, hops)?;
                let last = place.last.expect("walk 总给最后一段");
                place.directory.find(&last, true).ok_or(Status::OBJECT_NAME_NOT_FOUND)?
            };
        }
    }

    /// `NtOpenDirectoryObject`、`NtOpenSection`、`NtOpenSymbolicLinkObject` 这一类：按名字找，类型要对，找到了放进句柄表。
    /// `access` 照程序给的：事件这几种带描述符的，通用权限、MAXIMUM_ALLOWED 在这里换（[`Object::open_with`]）；目录、链接是换算好的。
    pub fn open(&self, handles: &Handles<Object<H>>, name: &Name, kind: Kind, access: u32) -> Result<Handle, Status> {
        // 目录、链接不管给不给 OBJ_CASE_INSENSITIVE 都不分大小写（NtOpenDirectoryObject/other_case_sensitive、
        // NtOpenSymbolicLinkObject/local_lowercase）；section 给了才不分（NtOpenSection/named_other_case、/named_other_case_sensitive）
        let ignore_case = name.flags & OBJ_CASE_INSENSITIVE != 0 || matches!(kind, Kind::Directory | Kind::Link);
        let place = self.locate(handles, name, ignore_case)?;
        let found = match place.last {
            // 给的目录本身、根目录本身。根目录是系统放的，权限照目录的给：没问过
            None => Found { object: Object::Directory(place.directory), allowed: u32::MAX, hold: None },
            // 最后一段找不到：C0000034（NtOpenDirectoryObject/missing、NtOpenSection/known_dll_missing、Named/open_missing）。
            // 这个进程里没有的，再去几个进程共用的表里找（ADR 0288，Named/xp_set_event）
            Some(last) => match place.directory.find(&last, ignore_case) {
                Some(found) => found,
                None => self.find_shared(&place.directory, &last, ignore_case).ok_or(Status::OBJECT_NAME_NOT_FOUND)?,
            },
        };
        // 最后一段是链接：打开链接本身时不跟（/global_through_local），打开别的就跟过去（NtOpenDirectoryObject/through_global）
        let found = if kind == Kind::Link { found } else { self.follow(found, &mut 0)? };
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
    /// 程序不能建名字的目录（`\KnownDlls`）：C0000022（/named_in_known_dlls）。
    pub fn insert(
        &self,
        handles: &Handles<Object<H>>,
        name: &Name,
        object: Object<H>,
        access: u32,
    ) -> Result<(Handle, Status), Status> {
        let ignore_case = name.flags & OBJ_CASE_INSENSITIVE != 0;
        let place = self.locate(handles, name, ignore_case)?;
        // 名字指的是一个目录本身：没问过
        let Some(last) = place.last else { return Err(Status::OBJECT_NAME_COLLISION) };
        if !place.directory.open_to_programs {
            return Err(Status::ACCESS_DENIED);
        }
        let flags = HandleFlags::from_attributes(name.flags);
        object.secure_by_name(place.directory.is_the_sessions());
        if let Some(done) = self.insert_shared(handles, &place.directory, &last, name.flags, &object, access) {
            return done;
        }
        let hold = Arc::new(NameHold::default());
        let held = Held::temporary(&object, &hold).ok_or(Status::NOT_IMPLEMENTED)?;
        match place.directory.put(&last, held, ignore_case) {
            Ok(()) => {
                let given = object.new_with(access)?;
                Ok((handles.insert_with(object, given, flags, Some(hold)), Status::SUCCESS))
            }
            Err(existing) if Kind::of(&existing.object) != Kind::of(&object) => Err(Status::OBJECT_TYPE_MISMATCH),
            Err(_) if name.flags & OBJ_OPENIF == 0 => Err(Status::OBJECT_NAME_COLLISION),
            Err(existing) => {
                let given = existing.object.open_with(access, existing.allowed)?;
                Ok((handles.insert_with(existing.object, given, flags, existing.hold), Status::OBJECT_NAME_EXISTS))
            }
        }
    }

    /// 几个进程共用的表（ADR 0288）。只认第一次给的
    pub fn share_with(&self, shelf: &'static dyn Shelf) {
        let _ = self.shelf.set(shelf);
    }

    /// 共用的目录里这个进程没有的名字，去表里找；找到了照它做一个对象，也放进这个进程的树里（同一个进程以后直接找到）
    fn find_shared(&self, directory: &Directory<H>, last: &[u16], ignore_case: bool) -> Option<Found<H>> {
        let (shelf, number) = (self.shelf.get()?, directory.shared?);
        let record = shelf.find(number, last, ignore_case)?;
        Self::adopt(directory, last, ignore_case, &record, false)
    }

    /// 表里的一项做成这个进程的对象，放进 `directory`。同一个进程里两条线程同时放的，用先放进去的那个。
    /// section 的内存找不到（`create` 是这个进程刚建的这一项，要新建一块）答 None
    fn adopt(
        directory: &Directory<H>,
        last: &[u16],
        ignore_case: bool,
        record: &Record,
        create: bool,
    ) -> Option<Found<H>> {
        let object = match record.kind {
            SharedKind::Event | SharedKind::AutoEvent => Object::Event(Arc::new(Event::shared(record))),
            SharedKind::Semaphore => Object::Semaphore(Arc::new(Semaphore::shared(record))),
            SharedKind::Mutant => Object::Mutant(Mutant::shared(record)),
            SharedKind::Section => Object::Section(Arc::new(Section::shared(record, create)?)),
            // 在自己的目录里，不会在这里找到（[`crate::winstation`]）
            SharedKind::WindowStation | SharedKind::Desktop => return None,
        };
        let hold = Arc::new(NameHold::shared(record.holder.clone()));
        let held = Held::temporary(&object, &hold).expect("共用的几种都能有名字");
        Some(match directory.put(last, held, ignore_case) {
            Ok(()) => Found { object, allowed: u32::MAX, hold: Some(hold) },
            Err(existing) => existing,
        })
    }

    /// 在共用的目录里建事件、信号量、互斥体（ADR 0288）。不是共用的目录、别的种类、没有表、表里放不下的答 None，照只在这个进程里建。
    /// 规矩和 [`Names::insert`] 一样：这个进程里、表里已经有了，种类不一样 C0000024，没给 OBJ_OPENIF 是 C0000035，给了就打开原来的
    /// （Named/event_twice、/mutex_twice、/semaphore_twice、/xp_create_exists、/xp_single_instance）。
    /// 新建的互斥体程序要一开始就拥有，建好了再拿；原来就有的这一条不管（文档「CreateMutexW」的 bInitialOwner）
    fn insert_shared(
        &self,
        handles: &Handles<Object<H>>,
        directory: &Directory<H>,
        last: &[u16],
        flags: u32,
        object: &Object<H>,
        access: u32,
    ) -> Option<Result<(Handle, Status), Status>> {
        let (shelf, number) = (self.shelf.get()?, directory.shared?);
        let fresh = match object {
            Object::Event(event) => event.fresh(),
            Object::Semaphore(semaphore) => semaphore.fresh(),
            Object::Mutant(_) => Mutant::fresh(),
            Object::Section(section) => section.fresh()?,
            _ => return None,
        };
        let fresh = crate::shared::Fresh { security: object.handed_security(), ..fresh };
        let ignore_case = flags & OBJ_CASE_INSENSITIVE != 0;
        let handle_flags = HandleFlags::from_attributes(flags);
        let existing = match directory.find(last, ignore_case) {
            Some(found) => found,
            None => {
                let (record, existed) = shelf.create(number, last, ignore_case, fresh)?;
                // section 的内存做不出来：这一项丢掉（没人拿着就空出来），只在这个进程里建
                let found = Self::adopt(directory, last, ignore_case, &record, !existed)?;
                if existed {
                    found
                } else {
                    if let (Object::Mutant(mine), Object::Mutant(new)) = (object, &found.object) {
                        if mine.owned_by_me() {
                            let _ = new.take();
                        }
                    }
                    return Some(found.object.new_with(access).map(|given| {
                        (handles.insert_with(found.object, given, handle_flags, found.hold), Status::SUCCESS)
                    }));
                }
            }
        };
        Some(if Kind::of(&existing.object) != Kind::of(object) {
            Err(Status::OBJECT_TYPE_MISMATCH)
        } else if flags & OBJ_OPENIF == 0 {
            Err(Status::OBJECT_NAME_COLLISION)
        } else {
            let opened = existing.object.open_with(access, existing.allowed);
            opened.map(|given| {
                let handle = handles.insert_with(existing.object, given, handle_flags, existing.hold);
                (handle, Status::OBJECT_NAME_EXISTS)
            })
        })
    }

    /// 有了一个盘（[`DEVICE_NUMBER_OF_A`]）：`\GLOBAL??` 里放上它的盘符，指着设备的名字
    pub fn add_drive(&self, letter: u8) {
        let letter = letter.to_ascii_uppercase();
        let device = format!("\\Device\\HarddiskVolume{}", u32::from(letter - b'A') + DEVICE_NUMBER_OF_A);
        let path = format!("\\GLOBAL??\\{}:", char::from(letter));
        // 已经有的照旧
        let _ = self.keep(&path, Object::Link(Arc::new(Link::new(&device))), u32::MAX);
    }

    /// 系统自己放、一直在的对象，比如 `\KnownDlls\ntdll.dll`、会话目录里的链接。`path` 从根写起，上一级要已经有了。程序打开它只能要 `allowed` 里的权限。
    pub fn keep(&self, path: &str, object: Object<H>, allowed: u32) -> Result<(), Status> {
        let place = self.locate(&Handles::default(), &Name::absolute(path, OBJ_CASE_INSENSITIVE), true)?;
        let last = place.last.ok_or(Status::OBJECT_NAME_COLLISION)?;
        place.directory.put(&last, Held::Kept { object, allowed }, true).map_err(|_| Status::OBJECT_NAME_COLLISION)
    }
}
