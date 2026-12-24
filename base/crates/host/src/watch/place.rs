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
    id: (u64, u64),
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
    fn on(folder: &Path, moved: Work) -> Option<Arc<Anchor>> {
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
