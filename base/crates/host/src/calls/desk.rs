// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口站和桌面（规矩在 [`base_nt::winstation`]，ADR 0214「后来」）：建、开、换、关、列名字，进程和线程各在哪一个。
//!
//! 文档「Process Connection to a Window Station」「Thread Connection to a Desktop」：进程连着一个窗口站，线程各在一个桌面上，
//! 没换过的在进程开始时的那个；子进程照启动参数的 lpDesktop，没给的跟父进程（`child_plain`、`child_named`、`child_sandbox`）。
//! 窗口在建它的线程的桌面上，别的桌面上的找不到、列不出来（`find_from_there`、`windows_there`），也不上屏：只有 WinSta0 的
//! Default 能显示。真 Windows 的回答在 tools/nt-answers/firefox/xsta.c。

use base_nt::winstation::{Catalog, Kind, UserObject, INPUT_DESKTOP};
use std::collections::HashMap;
use std::sync::atomic::AtomicI64;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::*;

/// 文档「System Error Codes」
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_BAD_PATHNAME: u32 = 161;
const ERROR_BUSY: u32 = 170;
const ERROR_ALREADY_EXISTS: u32 = 183;
const BACKSLASH: u16 = b'\\' as u16;
/// USEROBJECTFLAGS 有多大
const FLAGS_SIZE: u64 = 12;

/// 连着的一个：对象，和给程序的句柄（没人问过的没有）
struct Joined {
    object: Arc<UserObject>,
    handle: Option<Handle>,
}

struct State {
    /// 进程的窗口站
    station: Joined,
    /// 进程开始时的桌面：没换过的线程都在这里
    home: Joined,
    /// 换过桌面的线程
    threads: HashMap<u64, (Arc<UserObject>, Handle)>,
}

/// 这个进程、它的线程在哪
pub(super) struct Place {
    pub(super) catalog: Catalog,
    state: Mutex<State>,
    /// 进程的窗口站、开始时的桌面的句柄（0 是没有）：关句柄时先看它，不用拿锁
    held: [AtomicI64; 2],
    moved: AtomicBool,
    /// 启动参数里说的桌面没有
    lost: AtomicBool,
    /// 替服务建的窗口站和桌面（[`Place::keeps_services`]），这个进程在就在。不是后台的进程没有这一格
    kept: std::sync::OnceLock<Mutex<Vec<Arc<UserObject>>>>,
}

impl Default for Place {
    fn default() -> Place {
        let catalog = Catalog::default();
        let joined = |object| Joined { object, handle: None };
        let state = State {
            station: joined(catalog.interactive()),
            home: joined(catalog.input()),
            threads: HashMap::default(),
        };
        let held = [AtomicI64::new(0), AtomicI64::new(0)];
        Place {
            catalog,
            state: Mutex::new(state),
            held,
            moved: false.into(),
            lost: false.into(),
            kept: Default::default(),
        }
    }
}

impl Place {
    // 拿着锁时只看、只改这几样，不调别的
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 子进程开始时：父进程说的 `窗口站\桌面`。没有这个的记下来，等它连上 user32 时再说（[`Calls::check_desktop`]）
    pub(super) fn start_on(&self, path: &str) {
        if path.is_empty() {
            return;
        }
        let units: Vec<u16> = path.encode_utf16().collect();
        match self.catalog.open_path(&[], &units) {
            Some([station, desktop]) => {
                let mut state = self.state();
                (state.station.object, state.home.object) = (station, desktop);
            }
            None => self.lost.store(true, Ordering::Relaxed),
        }
    }

    /// 这个进程是服务管理器：它开的服务，说的窗口站没有就替它建好。文档「Process Connection to a Window Station」：服务的登录不是
    /// 交互的，连的是那次登录自己的窗口站，没有的话系统建窗口站和一个叫 Default 的桌面。平常的进程开子进程说了没有的，照样开不起来
    /// （`run_missing_station`）
    pub(super) fn keeps_services(&self) {
        let _ = self.kept.set(Mutex::default());
    }

    /// 后台的进程要开子进程，在 `path`（`窗口站\桌面`）上：没有的先建好
    fn make_for_service(&self, path: &[u16]) {
        let Some(kept) = self.kept.get() else { return };
        if self.catalog.open_path(&[], path).is_some() {
            return;
        }
        let Some(at) = path.iter().position(|&unit| unit == BACKSLASH) else { return };
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        for (kind, station, name) in
            [(Kind::WindowStation, &[][..], &path[..at]), (Kind::Desktop, &path[..at], &path[at + 1..])]
        {
            // 建不了（表满了）：子进程那边会说没有
            kept.extend(self.catalog.create(kind, station, name, None).ok().map(|(object, _)| object));
        }
    }

    /// 进程的窗口站用户看得见吗：服务的看不见
    pub(super) fn is_visible(&self) -> bool {
        self.state().station.object.is_visible()
    }

    /// 线程 `thread` 在哪个桌面上
    fn of(&self, thread: u64) -> Arc<UserObject> {
        let state = self.state();
        state.threads.get(&thread).map_or_else(|| state.home.object.clone(), |(desktop, _)| desktop.clone())
    }

    /// 线程没了
    pub(super) fn forget(&self, thread: u64) {
        if self.moved.load(Ordering::Relaxed) {
            self.state().threads.remove(&thread);
        }
    }

    /// 进程、线程正连着的句柄关不掉（`close_own`、`close_own_station`、`close_in_use`、`close_handle_station`）
    pub(super) fn holds(&self, handle: Handle) -> bool {
        handle != 0
            && (self.held.iter().any(|held| held.load(Ordering::Relaxed) == handle)
                || self.moved.load(Ordering::Relaxed)
                    && self.state().threads.values().any(|&(_, of_thread)| of_thread == handle))
    }

    /// 子进程没给 lpDesktop 时在哪：这个进程的窗口站、线程 `thread` 的桌面。给了的照给的，只有桌面名字的在这个进程的窗口站里
    pub(super) fn for_child(&self, thread: u64, asked: &str) -> String {
        if asked.contains('\\') {
            self.make_for_service(&asked.encode_utf16().collect::<Vec<_>>());
            return asked.to_string();
        }
        let station = self.state().station.object.clone();
        let path = if asked.is_empty() {
            self.of(thread).path()
        } else {
            [station.name(), &[BACKSLASH], &asked.encode_utf16().collect::<Vec<_>>()].concat()
        };
        String::from_utf16_lossy(&path)
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 句柄指着的窗口站或者桌面，种类要对
    fn user_object(&self, handle: Handle, kind: Kind) -> Option<Arc<UserObject>> {
        match self.handles.get(handle) {
            Ok(Opened { object: Object::User(object), .. }) if object.kind() == kind => Some(object),
            _ => None,
        }
    }

    /// 做成句柄：通用的权限换成具体的，标志照 OBJECT_ATTRIBUTES（`desktop_open`、`desktop_inherit` 的能继承）
    fn user_handle(&self, object: Arc<UserObject>, access: u32, attributes: u32) -> Handle {
        let object = Object::User(object);
        let access = base_nt::security::Class::of(&object).specific(access);
        self.handles.insert_with(object, access, HandleFlags::from_attributes(attributes), None)
    }

    /// 这条线程在哪个桌面上（[`UserObject::id`]）
    pub(super) fn desktop_id(&self) -> u64 {
        self.place.of(Self::thread_id()).id()
    }

    /// 在能显示的桌面上，还是在别的上（不上屏、不会是前台）
    pub(super) fn on_screen(&self, hwnd: u64) -> bool {
        self.windows.see(hwnd, |w| w.desktop) == Some(INPUT_DESKTOP)
    }

    /// 桌面句柄说的是哪个桌面；0 是这条线程自己的（`windows_null`）
    pub(super) fn desktop_of(&self, handle: Handle) -> Option<u64> {
        match handle {
            0 => Some(self.desktop_id()),
            handle => self.user_object(handle, Kind::Desktop).map(|desktop| desktop.id()),
        }
    }

    /// 启动参数里说的桌面没有：真 Windows 的 user32 连不上，进程以 C0000142 结束（`run_missing`、`run_missing_station`）。答还能不能接着跑
    pub(super) fn check_desktop(&self) -> bool {
        const DLL_INIT_FAILED: u32 = 0xC000_0142;
        if !self.place.lost.load(Ordering::Relaxed) {
            return true;
        }
        let _ = process::terminate(&self.handles, &self.ending, &self.this, -1, DLL_INIT_FAILED);
        false
    }

    /// 进程的窗口站，答的是句柄本身（没有参数；文档「GetProcessWindowStation」：不要关它）。第一次问时放进句柄表，之后一直是这个（`own`）
    pub(super) fn process_window_station(&self, _: &Arguments) -> Status {
        let mut state = self.place.state();
        let joined = &mut state.station;
        let handle = *joined.handle.get_or_insert_with(|| {
            let handle = self.handles.insert(Object::User(joined.object.clone()), winstation::WINSTA_ALL_ACCESS);
            self.place.held[0].store(handle, Ordering::Relaxed);
            handle
        });
        Status(handle as u32)
    }

    /// 线程的桌面，答的是句柄本身；参数是线程号（文档「GetThreadDesktop」），这个进程里别的线程的也行（`desktop_of_thread`）。
    /// 别的进程的线程答空，以后做
    pub(super) fn thread_desktop(&self, a: &Arguments) -> Status {
        let id = u64::from(a.get(0) as u32);
        if id != Self::thread_id() && base_nt::thread::Thread::by_id(id).is_none() {
            return Status(0);
        }
        let mut state = self.place.state();
        if let Some((_, handle)) = state.threads.get(&id) {
            return Status(*handle as u32);
        }
        let joined = &mut state.home;
        let handle = *joined.handle.get_or_insert_with(|| {
            let handle = self.handles.insert(Object::User(joined.object.clone()), winstation::DESKTOP_ALL_ACCESS);
            self.place.held[1].store(handle, Ordering::Relaxed);
            handle
        });
        Status(handle as u32)
    }

    /// 程序给的名字：OBJECT_ATTRIBUTES 里的（根目录是 `\Sessions\1\Windows\WindowStations`，借来的 user32 自己给的，不看）
    fn user_name(&self, at: u64) -> Result<Name, u32> {
        Name::read(&self.memory, at).map_err(|_| 87)
    }

    /// `NtUserCreateWindowStation(OBJECT_ATTRIBUTES, 权限, …)`（文档「CreateWindowStationW」）：没给名字的照登录号起一个（`create`）；
    /// 已经有了就打开（`create_again`），给了 CWF_CREATE_ONLY 的（没有 OBJ_OPENIF）183；名字里有 \ 是 3（`create_slash`）
    pub(super) fn create_window_station(&self, a: &Arguments) -> Status {
        let create = || {
            let name = self.user_name(a.get(0))?;
            let text = name.text.clone().filter(|text| !text.is_empty()).unwrap_or_else(winstation::unnamed);
            if text.contains(&BACKSLASH) {
                return Err(ERROR_PATH_NOT_FOUND);
            }
            let given = self.given_security(a.get(0));
            let made = self.place.catalog.create(Kind::WindowStation, &[], &text, given.clone().unwrap_or_default());
            let (station, existed) = made.map_err(|_| ERROR_INVALID_HANDLE)?;
            if existed && name.flags & base_nt::names::OBJ_OPENIF == 0 {
                return Err(ERROR_ALREADY_EXISTS);
            }
            // 已经有了的不看给的描述符；坏的，刚建的这个马上放掉，名字也没了
            if !existed {
                given?;
            }
            // 成了也把错误码清成 0（`create_again`、`create_named`）
            self.set_last_error(0);
            Ok(self.user_handle(station, a.get(1) as u32, name.flags))
        };
        self.handle_or_error(create())
    }

    /// 程序给新建的那个的描述符，没给是 `None`。借来的 user32 建窗口站时，交过来的描述符指针指着的是 SECURITY_ATTRIBUTES 本身（文档那个结构：
    /// 头 4 个字节是大小 24，描述符的指针在 8）；描述符的头一个字节是版本 1，两种分得开
    fn given_security(&self, attributes: u64) -> Result<Option<base_nt::security::Given>, u32> {
        use base_nt::security::Given;
        const SECURITY_ATTRIBUTES_SIZE: u32 = 24;
        if attributes == 0 {
            return Ok(None);
        }
        let long = |at: u64| self.memory.read_i64(at).map(|value| value as u64);
        let given = match long(attributes.wrapping_add(0x20)).ok_or(998u32)? {
            0 => 0,
            at => match long(at).ok_or(998u32)? {
                head if head as u32 == SECURITY_ATTRIBUTES_SIZE => long(at + 8).ok_or(998u32)?,
                _ => at,
            },
        };
        if given == 0 {
            return Ok(None);
        }
        Given::read(&self.memory, given).map(Some).map_err(|_| 87)
    }

    fn handle_or_error(&self, made: Result<Handle, u32>) -> Status {
        made.map_or_else(
            |error| {
                self.set_last_error(error);
                Status(0)
            },
            |handle| Status(handle as u32),
        )
    }

    /// `NtUserOpenWindowStation(OBJECT_ATTRIBUTES, 权限)`：没有的 2（`open_missing`）
    pub(super) fn open_window_station(&self, a: &Arguments) -> Status {
        let open = || {
            let name = self.user_name(a.get(0))?;
            let found = self.place.catalog.find(Kind::WindowStation, &[], name.text.as_deref().unwrap_or_default());
            Ok(self.user_handle(found.ok_or(ERROR_FILE_NOT_FOUND)?, a.get(1) as u32, name.flags))
        };
        self.handle_or_error(open())
    }

    /// `NtUserCreateDesktopEx(OBJECT_ATTRIBUTES, 设备, DEVMODE, 标志, 权限, 堆多大)`（文档「CreateDesktopW」）：建在进程的窗口站里
    /// （`desktop_in_fresh`）；已经有了就打开（`desktop_again`）；没给名字 6（`desktop_null`、`desktop_empty`），名字里有 \ 161（`desktop_slash`）
    pub(super) fn create_desktop(&self, a: &Arguments) -> Status {
        let create = || {
            let name = self.user_name(a.get(0))?;
            let text = name.text.as_deref().filter(|text| !text.is_empty()).ok_or(ERROR_INVALID_HANDLE)?;
            if text.contains(&BACKSLASH) {
                return Err(ERROR_BAD_PATHNAME);
            }
            let station = self.place.state().station.object.clone();
            let given = self.given_security(a.get(0));
            let made =
                self.place.catalog.create(Kind::Desktop, station.name(), text, given.clone().unwrap_or_default());
            let (desktop, existed) = made.map_err(|_| ERROR_INVALID_HANDLE)?;
            if !existed {
                given?;
            }
            Ok(self.user_handle(desktop, a.get(4) as u32, name.flags))
        };
        self.handle_or_error(create())
    }

    /// `NtUserOpenDesktop(OBJECT_ATTRIBUTES, 标志, 权限)`：在进程的窗口站里找（`desktop_not_here`），没有的 2（`desktop_missing`）
    pub(super) fn open_desktop(&self, a: &Arguments) -> Status {
        let open = || {
            let name = self.user_name(a.get(0))?;
            let station = self.place.state().station.object.clone();
            let text = name.text.as_deref().unwrap_or_default();
            let found = self.place.catalog.find(Kind::Desktop, station.name(), text);
            Ok(self.user_handle(found.ok_or(ERROR_FILE_NOT_FOUND)?, a.get(2) as u32, name.flags))
        };
        self.handle_or_error(open())
    }

    /// `NtUserOpenInputDesktop(标志, 能不能继承, 权限)`：收着输入的桌面一直是 Default（`desktop_input`）
    pub(super) fn open_input_desktop(&self, a: &Arguments) -> Status {
        let attributes = if a.get(1) as u32 != 0 { base_nt::names::OBJ_INHERIT } else { 0 };
        Status(self.user_handle(self.place.catalog.input(), a.get(2) as u32, attributes) as u32)
    }

    /// `NtUserCloseWindowStation(句柄)`、`NtUserCloseDesktop(句柄)`：正连着的 170（`close_own`、`close_in_use`、`close_current_station`），
    /// 关过的、种类不对的 6
    pub(super) fn close_window_station(&self, a: &Arguments) -> Status {
        self.close_user(a.handle(0), Kind::WindowStation)
    }
    pub(super) fn close_desktop(&self, a: &Arguments) -> Status {
        self.close_user(a.handle(0), Kind::Desktop)
    }
    fn close_user(&self, handle: Handle, kind: Kind) -> Status {
        let error = match self.user_object(handle, kind) {
            None => ERROR_INVALID_HANDLE,
            Some(_) if self.place.holds(handle) => ERROR_BUSY,
            Some(_) => match self.handles.close(handle) {
                Status::SUCCESS => return Status(1),
                _ => ERROR_INVALID_HANDLE,
            },
        };
        self.set_last_error(error);
        Status(0)
    }

    /// `NtUserSetProcessWindowStation(句柄)`：线程的桌面不跟着变（`set_station` 的 desk）；不是窗口站的 6（`set_bad`、`set_desktop`）
    pub(super) fn set_process_window_station(&self, a: &Arguments) -> Status {
        let handle = a.handle(0);
        let Some(station) = self.user_object(handle, Kind::WindowStation) else {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(0);
        };
        self.place.held[0].store(handle, Ordering::Relaxed);
        self.place.state().station = Joined { object: station, handle: Some(handle) };
        Status(1)
    }

    /// `NtUserSetThreadDesktop(句柄)`：这条线程已经有窗口的 170（`set_main`、`set_thread_with_window`），不是桌面的 6。
    /// 文档还说装了钩子的也不行，没问过，不看
    pub(super) fn set_thread_desktop(&self, a: &Arguments) -> Status {
        let (handle, me) = (a.handle(0), Self::thread_id());
        let Some(desktop) = self.user_object(handle, Kind::Desktop) else {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(0);
        };
        if self.windows.any_of(me) {
            self.set_last_error(ERROR_BUSY);
            return Status(0);
        }
        self.place.state().threads.insert(me, (desktop, handle));
        self.place.moved.store(true, Ordering::Relaxed);
        Status(1)
    }

    /// 文档「SwitchDesktop」：显示哪个桌面。只有 Default 能显示，换到另外建的还没做
    pub(super) fn switch_desktop(&self, a: &Arguments) -> Status {
        let Some(desktop) = self.user_object(a.handle(0), Kind::Desktop) else {
            self.set_last_error(ERROR_INVALID_HANDLE);
            return Status(0);
        };
        if desktop.id() == INPUT_DESKTOP {
            return Status(1);
        }
        self.not_done("NtUserSwitchDesktop", 0, Some("换到另外建的桌面"));
        Status(0)
    }

    /// `NtUserBuildNameList(窗口站, 多大, 放在哪, 实际多大)`：窗口站是 0 时列窗口站（`stations`、`desktops_null`），不是 0 列它里面的
    /// 桌面。放的是（接口照借来的 user32）：一共几个字节、几个名字、名字一个接一个各带末尾的 0。一个都没有时
    /// EnumDesktops 答 FALSE（`desktops_fresh`）
    pub(super) fn build_name_list(&self, a: &Arguments) -> Status {
        let station = match a.handle(0) {
            0 => None,
            handle => match self.user_object(handle, Kind::WindowStation) {
                Some(station) => Some(station),
                None => return Status::INVALID_HANDLE,
            },
        };
        let names = self.place.catalog.names(station.as_deref());
        if names.is_empty() {
            return Status::NO_MORE_ENTRIES;
        }
        let text = names.iter().flat_map(|name| name.iter().copied().chain([0])).flat_map(u16::to_le_bytes);
        let mut bytes = vec![0u8; 8];
        bytes.extend(text);
        let size = bytes.len() as u32;
        bytes[..4].copy_from_slice(&size.to_le_bytes());
        bytes[4..8].copy_from_slice(&(names.len() as u32).to_le_bytes());
        if a.get(3) != 0 && !self.memory.write(a.get(3), &size.to_le_bytes()) {
            return Status::ACCESS_VIOLATION;
        }
        if u64::from(size) > a.get(1) & 0xffff_ffff {
            return Status::BUFFER_TOO_SMALL;
        }
        if self.memory.write(a.get(2), &bytes) {
            Status::SUCCESS
        } else {
            Status::ACCESS_VIOLATION
        }
    }

    /// 文档「GetUserObjectInformationW」的 5 个参数：句柄、哪一类、放在哪、多大（字节）、要几个字节放在哪（可以不给）。
    /// 答 BOOL。放不下 122、说要几个字节（`name_short`）；不认识的类也说要 0 个（`station_about` 的 0、7）。
    /// 别的种类的句柄错误码 1（`name_event`），不是句柄的不动错误码（`name_bad`）
    pub(super) fn object_information(&self, a: &Arguments) -> Status {
        let (handle, at, length, needed_at) = (a.handle(0), a.get(2), a.get(3) as u32 as usize, a.get(4));
        let fail = |error: u32| {
            self.set_last_error(error);
            Status(0)
        };
        let (object, flags) = match self.handles.describe(handle, |_, _| false) {
            Ok(described) => match described.opened.object {
                Object::User(object) => (object, described.flags),
                _ => return fail(1),
            },
            Err(_) => return Status(0),
        };
        let answer = object.information(a.get(1) as u32, flags.inherit);
        let need = answer.as_ref().map_or(0, Vec::len) as u32;
        if needed_at != 0 && !self.memory.write(needed_at, &need.to_le_bytes()) {
            return fail(998);
        }
        match answer {
            Err(error) => fail(error),
            Ok(bytes) if bytes.len() > length => fail(ERROR_INSUFFICIENT_BUFFER),
            Ok(bytes) if !self.memory.write(at, &bytes) => fail(998),
            Ok(_) => Status(1),
        }
    }

    /// 文档「SetUserObjectInformationW」的 4 个参数：句柄、哪一类、USEROBJECTFLAGS、多大。只有 UOI_FLAGS：句柄能不能继承、
    /// 桌面放不放别的账号的钩子（`set_flags`、`set_flags_hook`），别的 87（`set_name`）
    pub(super) fn set_object_information(&self, a: &Arguments) -> Status {
        let fail = |error: u32| {
            self.set_last_error(error);
            Status(0)
        };
        let (handle, index) = (a.handle(0), a.get(1) as u32);
        let Ok(Opened { object: Object::User(object), .. }) = self.handles.get(handle) else {
            // 文档的 UOI_TIMERPROC_EXCEPTION_SUPPRESSION 给的是进程的句柄：底座从来不吞计时器过程里的异常，记不记都一样
            const UOI_TIMERPROC_EXCEPTION_SUPPRESSION: u32 = 7;
            return if index == UOI_TIMERPROC_EXCEPTION_SUPPRESSION { Status(1) } else { fail(ERROR_INVALID_HANDLE) };
        };
        let mut bytes = [0u8; FLAGS_SIZE as usize];
        if index == winstation::UOI_FLAGS {
            if (a.get(3) & 0xffff_ffff) < FLAGS_SIZE {
                return fail(ERROR_INSUFFICIENT_BUFFER);
            }
            if !self.memory.read(a.get(2), &mut bytes) {
                return fail(998);
            }
        }
        let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap_or_default());
        if let Err(error) = object.set_flags(index, word(8)) {
            return fail(error);
        }
        let flags = self.handles.describe(handle, |_, _| false).map(|described| described.flags).unwrap_or_default();
        let _ = self.handles.set_flags(handle, HandleFlags { inherit: word(0) != 0, ..flags });
        Status(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 服务管理器开的服务说的窗口站没有，替它建好、一直留着；平常的进程不建（`run_missing_station`）
    #[test]
    fn a_service_station_is_made_only_by_the_manager() {
        let place = Place::default();
        let asked = r"Service-0x0-3e7$\Default";
        let units: Vec<u16> = asked.encode_utf16().collect();
        assert_eq!(place.for_child(1, asked), asked);
        assert!(place.catalog.open_path(&[], &units).is_none());
        place.keeps_services();
        for _ in 0..2 {
            assert_eq!(place.for_child(1, asked), asked);
            let [_, desktop] = place.catalog.open_path(&[], &units).expect("建好了");
            assert_eq!(desktop.path(), units);
        }
        assert_eq!(place.kept.get().map(|kept| kept.lock().unwrap().len()), Some(2));
        // 已经有的、只有桌面名字的不建
        place.for_child(1, r"WinSta0\Default");
        place.for_child(1, "Other");
        assert_eq!(place.kept.get().map(|kept| kept.lock().unwrap().len()), Some(2));
    }
}
