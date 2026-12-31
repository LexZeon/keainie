// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口站和桌面（ADR 0214「后来」）。
//!
//! 文档「Window Stations」「Desktops」：窗口站里有几个桌面，窗口在桌面上；交互的窗口站叫 WinSta0，程序默认在它的 Default 桌面上，
//! 只有它能显示、能收到输入。真 Windows 的回答在 `tools/nt-answers/firefox/xsta.c`（题目名写在规则旁边）。
//!
//! 名字几个进程看到的一样：建出来的放在共用的表里（[`crate::shared::Shelf`]），最后一个句柄关了就没了（`desktop_gone`、`station_gone`）。
//! 描述符跟着表里那一项（[`Secured`]），几个进程看的是同一份；放不放别的账号的钩子只记在这个进程里。
//! WinSta0 和它的两个桌面一直在，不进表，描述符也只在这个进程里。

use crate::names::key;
use crate::security::{Given, Secured};
use crate::shared::{Fresh, Record, SharedKind, Shelf};
use crate::Status;
use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

/// 文档「GetUserObjectInformationW」的 nIndex
pub const UOI_FLAGS: u32 = 1;
pub const UOI_NAME: u32 = 2;
pub const UOI_TYPE: u32 = 3;
pub const UOI_USER_SID: u32 = 4;
pub const UOI_HEAPSIZE: u32 = 5;
pub const UOI_IO: u32 = 6;

/// 文档「USEROBJECTFLAGS」：窗口站有能显示的东西；桌面让别的账号的进程装钩子（DF_ALLOWOTHERACCOUNTHOOK）
pub const WSF_VISIBLE: u32 = 1;
pub const DF_ALLOWOTHERACCOUNTHOOK: u32 = 1;

/// 文档「Window Station Security and Access Rights」：WINSTA_ALL_ACCESS（0x37F）加上标准权限
pub const WINSTA_ALL_ACCESS: u32 = 0xF_037F;
/// 文档「Desktop Security and Access Rights」：DESKTOP_READOBJECTS 到 DESKTOP_SWITCHDESKTOP（0x1FF）加上标准权限
pub const DESKTOP_ALL_ACCESS: u32 = 0xF_01FF;

/// 文档「System Error Codes」
const ERROR_INVALID_FUNCTION: u32 = 1;
const ERROR_INVALID_PARAMETER: u32 = 87;

/// 桌面的窗口能用多少内存（千字节）：能显示的窗口站里的、别的窗口站里的（`desktop_new_about`、`desktop_in_fresh_about` 的第 5 类）
const HEAP: [u32; 2] = [20480, 768];

/// 共用的表里，窗口站的名字、桌面的名字（`窗口站\桌面`）各放在哪个目录（[`Shelf::find`] 的目录号，1、2 是两个 BaseNamedObjects）
const STATIONS: u8 = 3;
const DESKTOPS: u8 = 4;

const STATION: &str = "WinSta0";
/// 真 Windows 一开始有的两个，照列出来的次序（`desktops`）
const DEFAULT: &str = "Default";
const WINLOGON: &str = "Winlogon";
const BACKSLASH: u16 = b'\\' as u16;

/// Default 桌面的号（[`UserObject::id`]）
pub const INPUT_DESKTOP: u64 = 0;
const WINLOGON_ID: u64 = u64::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    WindowStation,
    Desktop,
}

/// 一个窗口站或者桌面
pub struct UserObject {
    kind: Kind,
    name: Vec<u16>,
    /// 桌面在哪个窗口站里；窗口站自己的是空的
    station: Vec<u16>,
    /// 几个进程里都一样、不会重：窗口在哪个桌面上照它比。Default 和 WinSta0 是 0
    id: u64,
    hooks: AtomicBool,
    pub(crate) security: Secured,
    /// 共用的表里那一项：拿着它，名字就还在
    _shared: Option<[Arc<dyn Any + Send + Sync>; 2]>,
}

impl std::fmt::Debug for UserObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} {} {}", self.kind, String::from_utf16_lossy(&self.path()), self.id)
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn same(a: &[u16], b: &str) -> bool {
    key(a) == key(&units(b))
}

impl UserObject {
    /// `shared` 是共用的表里那一项，描述符也在那里；不在表里的，描述符是 `given`，没给的照默认的（`sd_station`、`sd_desktop`）
    fn new(
        kind: Kind,
        station: Vec<u16>,
        name: Vec<u16>,
        id: u64,
        shared: Option<&Record>,
        given: Option<Given>,
    ) -> Arc<UserObject> {
        let security = shared.map_or_else(|| Secured::of_user(kind, given), Secured::shared);
        let shared = shared.map(|record| [record.user.clone(), record.holder.clone()]);
        Arc::new(UserObject { kind, name, station, id, hooks: AtomicBool::new(false), security, _shared: shared })
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn name(&self) -> &[u16] {
        &self.name
    }
    /// 桌面的全名 `窗口站\桌面`（文档「STARTUPINFOW」的 lpDesktop），窗口站的就是名字
    pub fn path(&self) -> Vec<u16> {
        match self.kind {
            Kind::WindowStation => self.name.clone(),
            Kind::Desktop => [&self.station[..], &[BACKSLASH], &self.name[..]].concat(),
        }
    }
    /// 对象的名字：窗口站从根写起，桌面只有自己那一段（tools/nt-answers/twenty/objnames.c）
    pub fn path_from_root(&self) -> Vec<u16> {
        let above = match self.kind {
            Kind::WindowStation => format!("\\Sessions\\{}\\Windows\\WindowStations\\", crate::names::SESSION),
            Kind::Desktop => "\\".to_string(),
        };
        above.encode_utf16().chain(self.name.iter().copied()).collect()
    }
    /// 是不是能显示的窗口站、在不在能显示的窗口站里
    pub fn is_visible(&self) -> bool {
        let station = if self.kind == Kind::WindowStation { &self.name } else { &self.station };
        same(station, STATION)
    }

    /// `GetUserObjectInformationW` 要的那一类放进去的字节，不行的答错误码（`station_about`、`desktop_about`、`fresh_about`、
    /// `desktop_new_about`、`desktop_in_fresh_about`）。
    /// - UOI_NAME、UOI_TYPE：UTF-16 连末尾的 0，字节数连 0 一起算；
    /// - UOI_FLAGS：USEROBJECTFLAGS（fInherit、fReserved、dwFlags 各 4 个字节）。`inherit` 是这个句柄能不能继承；
    /// - UOI_USER_SID：这次登录的 SID，没有用户用着的窗口站是 0 个字节；
    /// - UOI_HEAPSIZE、UOI_IO：窗口站没有这两样（错误码 1），桌面答千字节数、是不是正收着输入
    pub fn information(&self, index: u32, inherit: bool) -> Result<Vec<u8>, u32> {
        let text = |text: &[u16]| text.iter().copied().chain([0]).flat_map(u16::to_le_bytes).collect();
        let desktop = self.kind == Kind::Desktop;
        match index {
            UOI_NAME => Ok(text(&self.name)),
            UOI_TYPE => Ok(text(&units(if desktop { "Desktop" } else { "WindowStation" }))),
            UOI_FLAGS => {
                let flags = match self.kind {
                    Kind::WindowStation if self.is_visible() => WSF_VISIBLE,
                    Kind::Desktop if self.hooks.load(Ordering::Relaxed) => DF_ALLOWOTHERACCOUNTHOOK,
                    _ => 0,
                };
                Ok([u32::from(inherit), 0, flags].iter().flat_map(|v| v.to_le_bytes()).collect())
            }
            UOI_USER_SID if self.is_visible() => Ok(crate::token::identity().logon.bytes()),
            UOI_USER_SID => Ok(Vec::new()),
            UOI_HEAPSIZE if desktop => Ok(HEAP[usize::from(!self.is_visible())].to_le_bytes().to_vec()),
            UOI_IO if desktop => Ok(u32::from(self.id == INPUT_DESKTOP).to_le_bytes().to_vec()),
            UOI_HEAPSIZE | UOI_IO => Err(ERROR_INVALID_FUNCTION),
            _ => Err(ERROR_INVALID_PARAMETER),
        }
    }

    /// 文档「SetUserObjectInformationW」的 UOI_FLAGS：放不放别的账号的钩子（只有桌面有；`set_flags_hook`）。别的类 87（`set_name`）
    pub fn set_flags(&self, index: u32, flags: u32) -> Result<(), u32> {
        if index != UOI_FLAGS {
            return Err(ERROR_INVALID_PARAMETER);
        }
        self.hooks.store(flags & DF_ALLOWOTHERACCOUNTHOOK != 0, Ordering::Relaxed);
        Ok(())
    }
}

/// 这个进程里开着的：哪一种、名字（[`key`]）→ 对象
type Open = HashMap<(Kind, Vec<u16>), Weak<UserObject>>;

/// 这个进程看到的窗口站和桌面。
#[derive(Default)]
pub struct Catalog {
    shelf: OnceLock<&'static dyn Shelf>,
    /// 这个进程里还拿着的：再打开同一个时给同一个对象，描述符才是一份
    open: Mutex<Open>,
    /// 表里放不下时自己编的号
    spare: AtomicU64,
}

impl Catalog {
    /// 几个进程共用的表，宿主启动时给
    pub fn share_with(&self, shelf: &'static dyn Shelf) {
        let _ = self.shelf.set(shelf);
    }

    /// 交互的窗口站
    pub fn interactive(&self) -> Arc<UserObject> {
        self.built_in(Kind::WindowStation, &[], STATION, 0)
    }
    /// 正收着输入的桌面（文档「OpenInputDesktop」，`desktop_input`）
    pub fn input(&self) -> Arc<UserObject> {
        self.built_in(Kind::Desktop, &units(STATION), DEFAULT, INPUT_DESKTOP)
    }

    fn built_in(&self, kind: Kind, station: &[u16], name: &str, id: u64) -> Arc<UserObject> {
        self.once(kind, station, &units(name), || {
            Some(UserObject::new(kind, station.to_vec(), units(name), id, None, None))
        })
        .expect("一直在的那几个")
    }

    /// 这个进程里还拿着的那一个；没有就用 `make` 做的
    fn once(
        &self,
        kind: Kind,
        station: &[u16],
        name: &[u16],
        make: impl FnOnce() -> Option<Arc<UserObject>>,
    ) -> Option<Arc<UserObject>> {
        let slot = (kind, key(&full(kind, station, name)));
        let find = |open: &Open| open.get(&slot).and_then(Weak::upgrade);
        let lock = || self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(object) = find(&lock()) {
            return Some(object);
        }
        // 去共用的表里找、建要锁文件：不拿着这把锁做
        let made = make()?;
        let mut open = lock();
        // 两条线程一起开的：先放进去的算
        if let Some(object) = find(&open) {
            return Some(object);
        }
        open.retain(|_, object| object.strong_count() > 0);
        open.insert(slot, Arc::downgrade(&made));
        Some(made)
    }

    fn always(&self, kind: Kind, station: &[u16], name: &[u16]) -> Option<Arc<UserObject>> {
        match kind {
            Kind::WindowStation if same(name, STATION) => Some(self.interactive()),
            Kind::Desktop if !same(station, STATION) => None,
            Kind::Desktop if same(name, DEFAULT) => Some(self.input()),
            Kind::Desktop if same(name, WINLOGON) => Some(self.built_in(kind, station, WINLOGON, WINLOGON_ID)),
            _ => None,
        }
    }

    /// 按名字找，不分大小写（`open_named`、`desktop_open`）。桌面在 `station` 这个窗口站里找（`desktop_not_here`）
    pub fn find(&self, kind: Kind, station: &[u16], name: &[u16]) -> Option<Arc<UserObject>> {
        self.always(kind, station, name).or_else(|| {
            self.once(kind, station, name, || {
                let record = self.shelf.get()?.find(directory(kind), &full(kind, station, name), true)?;
                self.taken(kind, station, name, &record)
            })
        })
    }

    /// 建，名字已经有了就是原来的那一个；答是不是已经有了（`create_again`、`desktop_again`）。`given` 是新建的用的描述符，没给的照默认的
    pub fn create(
        &self,
        kind: Kind,
        station: &[u16],
        name: &[u16],
        given: Option<Given>,
    ) -> Result<(Arc<UserObject>, bool), Status> {
        if name.is_empty() {
            return Err(Status::OBJECT_NAME_INVALID);
        }
        if let Some(object) = self.find(kind, station, name) {
            return Ok((object, true));
        }
        let wanted = shared_kind(kind);
        let mut existed = false;
        let object = self.once(kind, station, name, || {
            let security = Secured::of_user(kind, given.clone()).handed();
            let fresh = Fresh { kind: wanted, state: 0, extra: 0, security };
            let shared = self
                .shelf
                .get()
                .and_then(|shelf| shelf.create(directory(kind), &full(kind, station, name), true, fresh, &|_| true));
            match shared {
                Some((record, there)) => {
                    existed = there;
                    self.taken(kind, station, name, &record)
                }
                // 表里放不下：只在这个进程里。号从高处编，和表里的不重
                None => {
                    let id = 1 << 63 | self.spare.fetch_add(1, Ordering::Relaxed);
                    Some(UserObject::new(kind, station.to_vec(), name.to_vec(), id, None, given))
                }
            }
        });
        object.map(|object| (object, existed)).ok_or(Status::OBJECT_TYPE_MISMATCH)
    }

    /// 表里找到的那一项做成对象。名字照建的时候的写法（`desktop_open`）
    fn taken(&self, kind: Kind, station: &[u16], name: &[u16], record: &Record) -> Option<Arc<UserObject>> {
        if record.kind != shared_kind(kind) {
            return None;
        }
        let mine = full(kind, station, name);
        let spelled = record.shelf.names(directory(kind)).into_iter().find(|there| key(there) == key(&mine));
        let spelled = spelled.unwrap_or(mine);
        let name = &spelled[spelled.len() - name.len()..];
        Some(UserObject::new(kind, station.to_vec(), name.to_vec(), record.serial + 1, Some(record), None))
    }

    /// 别的进程交过来的、`path` 说的（`窗口站\桌面`）那个桌面和它的窗口站。只有桌面名字的在 `station` 里找（`child_named`、`child_full`）
    pub fn open_path(&self, station: &[u16], path: &[u16]) -> Option<[Arc<UserObject>; 2]> {
        let (station, name) = match path.iter().position(|&unit| unit == BACKSLASH) {
            Some(at) => (&path[..at], &path[at + 1..]),
            None => (station, path),
        };
        let station = self.find(Kind::WindowStation, &[], station)?;
        let desktop = self.find(Kind::Desktop, station.name(), name)?;
        Some([station, desktop])
    }

    /// 列名字（文档「EnumWindowStationsW」「EnumDesktopsW」）：有哪些窗口站，或者 `station` 里有哪些桌面（`stations_now`、
    /// `desktops_now`、`desktops_fresh_now`）
    pub fn names(&self, station: Option<&UserObject>) -> Vec<Vec<u16>> {
        let kind = if station.is_some() { Kind::Desktop } else { Kind::WindowStation };
        let mut names = match station {
            None => vec![units(STATION)],
            Some(station) if station.is_visible() => vec![units(DEFAULT), units(WINLOGON)],
            Some(_) => Vec::new(),
        };
        let stored = self.shelf.get().map(|shelf| shelf.names(directory(kind))).unwrap_or_default();
        names.extend(stored.into_iter().filter_map(|name| match station {
            None => Some(name),
            Some(station) => {
                let at = name.iter().position(|&unit| unit == BACKSLASH)?;
                (key(&name[..at]) == key(station.name())).then(|| name[at + 1..].to_vec())
            }
        }));
        names
    }
}

/// 没给名字的窗口站叫什么：照登录号（文档「CreateWindowStationW」：the system forms a window station name using the logon session
/// identifier；`create` 的样子是 `Service-0x<高>-<低>$`）。登录号在这次登录的 SID 里（文档「Well-known SIDs」的 S-1-5-5-X-Y）
pub fn unnamed() -> Vec<u16> {
    let logon = &crate::token::identity().logon.parts;
    let part = |i: usize| logon.get(i).copied().unwrap_or(0);
    units(&format!("Service-0x{:x}-{:x}$", part(1), part(2)))
}

fn directory(kind: Kind) -> u8 {
    match kind {
        Kind::WindowStation => STATIONS,
        Kind::Desktop => DESKTOPS,
    }
}

fn shared_kind(kind: Kind) -> SharedKind {
    match kind {
        Kind::WindowStation => SharedKind::WindowStation,
        Kind::Desktop => SharedKind::Desktop,
    }
}

/// 表里的名字，写法照建的时候给的
fn full(kind: Kind, station: &[u16], name: &[u16]) -> Vec<u16> {
    match kind {
        Kind::WindowStation => name.to_vec(),
        Kind::Desktop => [station, &[BACKSLASH], name].concat(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::{FakeShelf, Store};

    fn w(text: &str) -> Vec<u16> {
        units(text)
    }
    fn catalog(slot: u32, store: &'static Store) -> Catalog {
        let catalog = Catalog::default();
        catalog.share_with(FakeShelf::leak(slot, store));
        catalog
    }
    fn two() -> (Catalog, Catalog) {
        let store: &'static Store = Box::leak(Box::default());
        (catalog(1, store), catalog(2, store))
    }
    fn names(catalog: &Catalog, station: Option<&UserObject>) -> Vec<String> {
        catalog.names(station).iter().map(|name| String::from_utf16_lossy(name)).collect()
    }

    /// xsta.c 的 `station_about`、`desktop_about`：哪一类答什么、几个字节
    #[test]
    fn the_ones_that_are_always_there_answer_like_windows() {
        let catalog = Catalog::default();
        let (station, desktop) = (catalog.interactive(), catalog.input());
        let sizes = |object: &UserObject| {
            (0..=8).map(|index| object.information(index, false).map(|bytes| bytes.len())).collect::<Vec<_>>()
        };
        let sid = crate::token::identity().logon.bytes().len();
        assert_eq!(
            sizes(&station),
            [Err(87), Ok(12), Ok(16), Ok(28), Ok(sid), Err(1), Err(1), Err(87), Err(87)],
            "窗口站没有堆、输入这两类"
        );
        assert_eq!(sizes(&desktop), [Err(87), Ok(12), Ok(16), Ok(16), Ok(sid), Ok(4), Ok(4), Err(87), Err(87)]);
        assert_eq!(station.information(UOI_FLAGS, true).unwrap(), [1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(desktop.information(UOI_IO, false).unwrap(), [1, 0, 0, 0]);
        assert_eq!(desktop.information(UOI_HEAPSIZE, false).unwrap(), 20480u32.to_le_bytes());
    }

    /// `create`、`create_again`、`open_named`、`fresh_about`、`desktops_fresh`
    #[test]
    fn a_new_station_is_empty_and_never_visible() {
        let (one, _) = two();
        let (station, existed) = one.create(Kind::WindowStation, &[], &w("KeainieSta"), None).unwrap();
        assert!(!existed);
        assert_eq!(station.information(UOI_FLAGS, false).unwrap(), [0; 12]);
        assert_eq!(station.information(UOI_USER_SID, false), Ok(Vec::new()));
        assert!(names(&one, Some(&station)).is_empty());
        let (again, existed) = one.create(Kind::WindowStation, &[], &w("keainieSTA"), None).unwrap();
        assert!(existed && Arc::ptr_eq(&again, &station), "同一个对象，描述符才是一份");
        assert_eq!(names(&one, None), ["WinSta0", "KeainieSta"]);
        assert_eq!(one.create(Kind::Desktop, station.name(), &[], None).unwrap_err(), Status::OBJECT_NAME_INVALID);
    }

    /// `desktop_not_here`、`desktops_now`、`desktop_in_fresh_about`：桌面在哪个窗口站里算哪个的
    #[test]
    fn a_desktop_lives_in_its_station() {
        let (one, _) = two();
        let (station, _) = one.create(Kind::WindowStation, &[], &w("Sta"), None).unwrap();
        let (inside, _) = one.create(Kind::Desktop, station.name(), &w("Desk"), None).unwrap();
        assert!(one.find(Kind::Desktop, &w("WinSta0"), &w("Desk")).is_none());
        assert_eq!(names(&one, Some(&station)), ["Desk"]);
        assert_eq!(names(&one, Some(&one.interactive())), ["Default", "Winlogon"]);
        assert_eq!(inside.information(UOI_HEAPSIZE, false).unwrap(), 768u32.to_le_bytes());
        assert_eq!(inside.information(UOI_IO, false).unwrap(), [0; 4]);
        let (outside, _) = one.create(Kind::Desktop, &w("WinSta0"), &w("Desk"), None).unwrap();
        let ids = [inside.id(), outside.id(), one.input().id()];
        assert!(ids[0] != ids[1] && ids[0] != ids[2] && ids[1] != ids[2], "{ids:?}");
    }

    /// `child_named`、`child_full`、`child_sandbox`、`run_missing`：别的进程照 `窗口站\桌面` 找到同一个，号也一样
    #[test]
    fn another_process_finds_the_same_desktop_by_path() {
        let (one, other) = two();
        let (station, _) = one.create(Kind::WindowStation, &[], &w("Sta"), None).unwrap();
        let (desktop, _) = one.create(Kind::Desktop, station.name(), &w("Desk"), None).unwrap();
        let [there, seen] = other.open_path(&[], &desktop.path()).expect("那边找得到");
        assert_eq!((there.id(), seen.id()), (station.id(), desktop.id()));
        assert_eq!(String::from_utf16_lossy(&seen.path()), r"Sta\Desk");
        assert_eq!(other.open_path(&w("Sta"), &w("desk")).unwrap()[1].id(), desktop.id(), "只有名字的在给的窗口站里");
        assert_eq!(other.open_path(&[], &w(r"WinSta0\Default")).unwrap()[1].id(), INPUT_DESKTOP);
        assert!(other.open_path(&[], &w(r"Sta\Nope")).is_none());
        assert!(other.open_path(&[], &w(r"Nope\Default")).is_none());
        // 最后一个拿着的没了，名字就没了（`desktop_gone`、`station_gone`）
        drop((seen, desktop));
        assert!(other.find(Kind::Desktop, &w("Sta"), &w("Desk")).is_none());
        assert_eq!(names(&other, None), ["WinSta0", "Sta"]);
        drop((there, station));
        assert_eq!(names(&other, None), ["WinSta0"]);
    }

    /// 描述符跟着共用的表里那一项：建的时候给的、没给照默认的，别的进程看到的都是同一份（firefox/desksd.c
    /// 的 `share_desktop_there`、`share_desktop_after`）；一个进程关了又开，还是它
    #[test]
    fn another_process_sees_the_descriptor_of_a_desktop() {
        let (one, other) = two();
        let nobody = Secured::of_user(Kind::Desktop, Some(Given::nobody()));
        let usual = Secured::of_user(Kind::Desktop, None);
        for (name, given, wanted) in [("Closed", Some(Given::nobody()), nobody), ("Plain", None, usual)] {
            let (desktop, _) = one.create(Kind::Desktop, &w("WinSta0"), &w(name), given).unwrap();
            let there = other.find(Kind::Desktop, &w("WinSta0"), &w(name)).unwrap();
            for object in [&desktop, &there] {
                assert_eq!(object.security.read(), wanted.read(), "{name}");
            }
            // 已经有了的，再建时给的不看
            let (again, existed) = other.create(Kind::Desktop, &w("WinSta0"), &w(name), Some(Given::nobody())).unwrap();
            assert!(existed && again.security.read() == wanted.read());
            drop((again, there));
            let there = other.find(Kind::Desktop, &w("WinSta0"), &w(name)).unwrap();
            assert_eq!(there.security.read(), wanted.read(), "{name}");
        }
    }

    /// firefox/desksd.c 的 `share_station_there`、`share_desktop_there`：窗口站没有的位（80）不留在描述符里
    #[test]
    fn a_station_keeps_only_the_rights_it_has() {
        for (kind, kept) in [(Kind::WindowStation, 0x2_0001), (Kind::Desktop, 0x2_0081)] {
            let place = |mask| Secured::of_user(kind, Some(Given::everyone(mask)));
            assert_eq!(place(0x2_0081).read(), place(kept).read(), "{kind:?}");
            assert_ne!(place(0x2_0081).read(), place(0x2_0000).read(), "{kind:?}");
        }
    }

    /// `set_flags_hook`、`set_name`；没有共用的表（测试、单个进程）时也建得了、号不重
    #[test]
    fn flags_and_ids_without_a_shared_table() {
        let catalog = Catalog::default();
        let (one, _) = catalog.create(Kind::Desktop, &w("WinSta0"), &w("One"), None).unwrap();
        let (two, _) = catalog.create(Kind::Desktop, &w("WinSta0"), &w("Two"), None).unwrap();
        assert!(one.id() != two.id() && one.id() != INPUT_DESKTOP && one.id() != WINLOGON_ID);
        assert_eq!(one.set_flags(UOI_NAME, 1), Err(87));
        assert_eq!(one.set_flags(UOI_FLAGS, 1), Ok(()));
        assert_eq!(one.information(UOI_FLAGS, false).unwrap()[8], 1);
        assert_eq!(two.information(UOI_FLAGS, false).unwrap()[8], 0);
    }
}
