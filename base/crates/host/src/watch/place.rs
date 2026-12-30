// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盯着的文件夹自己搬没搬家、还在不在。Windows 的句柄跟着文件夹走，改了名照样报（Window/watch_moved）；Mac 的 FSEvents 只认起的时候
//! 给的路径，所以另外看着：文件夹自己和它上面的每一层各开一个只听事件的 fd（`man 2 open` 的 O_EVTONLY），用 dispatch 的 vnode 源
//! （`dispatch/source.h`，公开接口）等它改名、被删。FSEvents 的 WatchRoot 标志也说得出，可是每条流、每一层各占一个 fd，盯上千个文件夹就开不下；
//! 这里同一个文件夹只开一次。

use std::collections::HashMap;
use std::ffi::{c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::streams::{apple, dispatch_release, dispatch_set_context, Work};

/// `dispatch/source.h` 的 DISPATCH_VNODE_DELETE、_RENAME、_REVOKE
const MOVED: usize = 0x1 | 0x20 | 0x40;
/// 同一头文件的 DISPATCH_VNODE_WRITE
const WRITE: usize = 0x2;

extern "C" {
    static _dispatch_source_type_vnode: c_void;
    fn dispatch_source_create(kind: *const c_void, handle: usize, mask: usize, queue: *mut c_void) -> *mut c_void;
    fn dispatch_source_set_event_handler_f(source: *mut c_void, work: Work);
    fn dispatch_source_set_cancel_handler_f(source: *mut c_void, work: Work);
    fn dispatch_source_cancel(source: *mut c_void);
    fn dispatch_resume(object: *mut c_void);
}

/// 看着的一层文件夹
pub struct Anchor {
    fd: c_int,
    /// 哪个盘上的几号
    pub(super) id: (u64, u64),
    source: usize,
}

type Anchors = Option<HashMap<(u64, u64), Weak<Anchor>>>;

/// 看着的，每个文件夹一份
static ANCHORS: Mutex<Anchors> = Mutex::new(None);

fn anchors() -> MutexGuard<'static, Anchors> {
    ANCHORS.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Anchor {
    /// `folder` 有动静时叫 `moved`，给它的是 [`Anchor::fd`]
    pub(super) fn on(folder: &Path, moved: Work) -> Option<Arc<Anchor>> {
        let id = |m: &std::fs::Metadata| (m.dev(), m.ino());
        let found = std::fs::symlink_metadata(folder).ok()?;
        let mut anchors = anchors();
        let all = anchors.get_or_insert_default();
        if let Some(there) = all.get(&id(&found)).and_then(Weak::upgrade) {
            return Some(there);
        }
        let apple = apple()?;
        let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
        // 安全：路径以 0 结尾；fd 是自己开的，源取消以后由 `close` 关一次
        let anchor = unsafe {
            let fd = libc::open(path.as_ptr(), libc::O_EVTONLY | libc::O_CLOEXEC);
            if fd < 0 {
                return None;
            }
            let mut stat: libc::stat = std::mem::zeroed();
            let source = if libc::fstat(fd, &mut stat) == 0 {
                dispatch_source_create(&raw const _dispatch_source_type_vnode, fd as usize, MOVED, apple.queue)
            } else {
                std::ptr::null_mut()
            };
            if source.is_null() {
                libc::close(fd);
                return None;
            }
            dispatch_set_context(source, fd as usize as *mut c_void);
            dispatch_source_set_event_handler_f(source, moved);
            dispatch_source_set_cancel_handler_f(source, close);
            dispatch_resume(source);
            Arc::new(Anchor { fd, id: (stat.st_dev as u64, stat.st_ino), source: source as usize })
        };
        all.retain(|_, one| one.strong_count() != 0);
        all.insert(anchor.id, Arc::downgrade(&anchor));
        Some(anchor)
    }

    /// 从 `folder` 自己起，一层层到最上面；开不了的跳过
    pub fn up_from(folder: &Path, moved: Work) -> Vec<Arc<Anchor>> {
        folder.ancestors().filter_map(|one| Anchor::on(one, moved)).collect()
    }

    pub fn fd(&self) -> c_int {
        self.fd
    }

    /// `folder` 是不是开着的这个
    fn is(&self, folder: &Path) -> bool {
        std::fs::symlink_metadata(folder).is_ok_and(|m| (m.dev(), m.ino()) == self.id)
    }

    /// 现在叫什么；已经没了的答 None。量过：删掉以后 F_GETPATH 照样答原来的名字，所以再按名字看一眼是不是它；
    /// 对不上也可能是问完名字刚好改了名，按号还查得到就重新问
    pub fn path(&self) -> Option<std::path::PathBuf> {
        for _ in 0..100 {
            let path = crate::files::fd_path(self.fd).ok()?;
            if self.is(&path) {
                return Some(path);
            }
            if crate::files::path_by_id(self.fd, self.id.1).is_err_and(|e| e.raw_os_error() == Some(libc::ENOENT)) {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        None
    }
}

impl Drop for Anchor {
    fn drop(&mut self) {
        // 安全：源是自己建的，取消、放各一次；fd 由取消以后叫的 `close` 关（`man dispatch_source_create`：取消完才能关）
        unsafe {
            dispatch_source_cancel(self.source as *mut c_void);
            dispatch_release(self.source as *mut c_void);
        }
    }
}

unsafe extern "C" fn close(fd: *mut c_void) {
    // 安全：是 [`Anchor::on`] 开的那个，只叫一次
    unsafe { libc::close(fd as usize as c_int) };
}

/// dispatch/source.h 的 DISPATCH_VNODE_WRITE。只给盯着的这一层加，不让上层目录的
/// 每次写入都叫醒程序。借原来的 fd，取消回调走完才放掉这份 Anchor。
pub(super) struct Changes(usize);

struct Listening {
    _own: Arc<Anchor>,
    shared: Weak<super::Shared>,
}

impl Changes {
    pub(super) fn start(shared: &Arc<super::Shared>) -> Option<Self> {
        let own = {
            let state = shared.lock();
            let own = state.place.first()?;
            if !state.watcher.can_check_names() || own.id != shared.id {
                return None;
            }
            own.clone()
        };
        let queue = apple()?.queue;
        // 安全：事件和取消都在同一条队列上，取消后才释放上下文，源自己只释放一次。
        unsafe {
            let source = dispatch_source_create(&raw const _dispatch_source_type_vnode, own.fd as usize, WRITE, queue);
            if source.is_null() {
                return None;
            }
            let listening = Box::new(Listening { _own: own, shared: Arc::downgrade(shared) });
            dispatch_set_context(source, Box::into_raw(listening).cast());
            dispatch_source_set_event_handler_f(source, changed);
            dispatch_source_set_cancel_handler_f(source, finished);
            dispatch_resume(source);
            super::CHECKING.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            Some(Self(source as usize))
        }
    }
}

unsafe extern "C" fn changed(context: *mut c_void) {
    // 安全：由 Changes::start 交给源，直到 finished 都有效。
    let listening = unsafe { &*context.cast::<Listening>() };
    if let Some(shared) = listening.shared.upgrade() {
        let mut state = shared.lock();
        if !state.closed && !state.gone && state.dirty.is_none() {
            state.dirty = Some(std::time::Instant::now());
            drop(state);
            super::streams::tidy_later();
        }
    }
}

unsafe extern "C" fn finished(context: *mut c_void) {
    // 安全：与 Changes::start 的 Box::into_raw 配对，取消后不再来事件。
    drop(unsafe { Box::from_raw(context.cast::<Listening>()) });
}

impl Drop for Changes {
    fn drop(&mut self) {
        super::CHECKING.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
        // 安全：源归这一份 Changes，取消和释放各一次。
        unsafe {
            dispatch_source_cancel(self.0 as *mut c_void);
            dispatch_release(self.0 as *mut c_void);
        }
    }
}

impl Anchor {
    /// openat(2)、fdopendir(3)、readdir_r(3)。从原目录另开游标，不沿被换掉的路径列别人家。
    /// 共享队列一次只查小目录，读到一半目录又变了、遇到中间名或读错，整份不用。
    pub(super) fn names(&self) -> Option<Vec<base_nt::notify::Listed>> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let stamp = || {
            // 安全：这里持有 Anchor，fd 还开着。只读 fstat 成功后填的字段。
            let mut s = unsafe { std::mem::zeroed::<libc::stat>() };
            (unsafe { libc::fstat(self.fd, &mut s) } == 0).then_some((
                s.st_mtime,
                s.st_mtime_nsec,
                s.st_ctime,
                s.st_ctime_nsec,
            ))
        };
        let before = stamp()?;
        // 安全：fdopendir 成功才接管新开的 fd，成功后不论列到哪一步都由 closedir 关。
        unsafe {
            let fd = libc::openat(self.fd, c".".as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC);
            if fd < 0 {
                return None;
            }
            let file = std::fs::File::from_raw_fd(fd);
            let dir = libc::fdopendir(file.as_raw_fd());
            if dir.is_null() {
                return None;
            }
            std::mem::forget(file);
            let names = read_names(dir);
            libc::closedir(dir);
            names.filter(|_| stamp() == Some(before))
        }
    }
}

/// 安全：dir 在列完以前保持打开，只有这里在读。
unsafe fn read_names(dir: *mut libc::DIR) -> Option<Vec<base_nt::notify::Listed>> {
    let mut names = Vec::new();
    loop {
        let mut entry: libc::dirent = unsafe { std::mem::zeroed() };
        let mut result = std::ptr::null_mut();
        if unsafe { libc::readdir_r(dir, &mut entry, &mut result) } != 0 {
            return None;
        }
        if result.is_null() {
            return Some(names);
        }
        // 安全：readdir_r 成功取到一项，d_name 以 0 结尾。
        let name = unsafe { std::ffi::CStr::from_ptr(entry.d_name.as_ptr()) }.to_str().ok()?;
        if matches!(name, "." | "..") {
            continue;
        }
        if names.len() >= base_nt::notify::MOST_RECHECKED
            || entry.d_type == libc::DT_UNKNOWN
            || name == super::streams::MARKS
            || crate::files::is_aside(name.as_ref())
        {
            return None;
        }
        names.push((crate::files::shown(name).encode_utf16().collect(), entry.d_ino, entry.d_type == libc::DT_DIR));
    }
}
