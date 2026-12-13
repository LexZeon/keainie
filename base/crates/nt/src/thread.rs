// SPDX-License-Identifier: LGPL-2.1-or-later
//! 线程：句柄指着的线程，和查它（`NtQueryInformationThread`，ADR 0150）。

use std::cell::RefCell;
use std::marker::PhantomData;
use std::sync::Arc;

use crate::handles::{Handle, Handles, Opened, CURRENT_PROCESS, CURRENT_THREAD};
use crate::info::Answer;
use crate::{Host, Object, Status};

thread_local!(static CURRENT: RefCell<Option<Arc<Thread>>> = const { RefCell::new(None) });

/// 文档「Thread Security and Access Rights」。
pub const THREAD_TERMINATE: u32 = 0x1;
pub const THREAD_QUERY_INFORMATION: u32 = 0x40;
pub const THREAD_QUERY_LIMITED_INFORMATION: u32 = 0x800;
pub const THREAD_ALL_ACCESS: u32 = 0x1f_ffff;

/// 查什么。编号见 mingw-w64 的 winternl.h：9 是起始地址（一个指针），16 是有没有没做完的读写（4 个字节）。
pub const THREAD_START_ADDRESS: u32 = 9;
pub const THREAD_IS_IO_PENDING: u32 = 16;

/// 一条线程。
#[derive(Debug)]
pub struct Thread {
    /// 程序开它时给的起始地址（文档「CreateThread」的 lpStartAddress）
    start: u64,
}

impl Thread {
    pub fn new(start: u64) -> Thread {
        Thread { start }
    }
    pub fn start(&self) -> u64 {
        self.start
    }
    /// 让调用它的这条 Mac 线程当这个 Windows 线程（主线程、底座开的线程）：伪句柄 -2 指的就是它。
    /// 返回的东西丢了就换回原来的。
    pub fn enter(self: &Arc<Self>) -> Entered {
        Entered(CURRENT.replace(Some(self.clone())), PhantomData)
    }
    /// 这条 Mac 线程正在当的 Windows 线程；不是底座开的（比如测试自己的线程）时没有。
    pub fn current() -> Option<Arc<Thread>> {
        CURRENT.with_borrow(Option::clone)
    }
}

/// [`Thread::enter`] 给的：丢了就换回原来的。只能在同一条 Mac 线程上丢，所以不能送到别的线程。
#[must_use = "丢了就不再当这个线程了"]
pub struct Entered(Option<Arc<Thread>>, PhantomData<*const ()>);

impl Drop for Entered {
    fn drop(&mut self) {
        CURRENT.set(self.0.take());
    }
}

/// `NtQueryInformationThread` 查到的（tools/nt-answers/q_thread.h）。先看查什么，再看长度，最后看句柄：
/// 句柄关了、类别又不认识是 C0000003（/closed_bad_class），句柄关了、长度又不对是 C0000004（/closed_short）。
/// 长度不对不写实际要多大（/start_address_short_need）。
pub fn query<H: Host>(handles: &Handles<Object<H>>, thread: Handle, class: u32, length: u64) -> Result<Answer, Status> {
    let size = match class {
        THREAD_START_ADDRESS => 8,
        THREAD_IS_IO_PENDING => 4,
        _ => return Err(Status::INVALID_INFO_CLASS),
    };
    if length != size as u64 {
        return Err(Status::INFO_LENGTH_MISMATCH);
    }
    let thread = match thread {
        // 拿进程的伪句柄当线程：C0000024（/current_process）
        CURRENT_PROCESS => return Err(Status::OBJECT_TYPE_MISMATCH),
        CURRENT_THREAD if class == THREAD_IS_IO_PENDING => None,
        // 这条 Mac 线程正在当的 Windows 线程：主线程从 exe 的入口开始跑（/start_address_current）。
        // 不是底座开的线程（测试自己的）不知道
        CURRENT_THREAD => Some(Thread::current().ok_or(Status::NOT_IMPLEMENTED)?),
        handle => match handles.get(handle)? {
            // 两种都要 THREAD_QUERY_INFORMATION，有限地查不够（/limited_access、/io_pending_limited_access）
            Opened { object: Object::Thread(_), access } if access & THREAD_QUERY_INFORMATION == 0 => {
                return Err(Status::ACCESS_DENIED)
            }
            Opened { object: Object::Thread(thread), .. } => Some(thread),
            _ => return Err(Status::OBJECT_TYPE_MISMATCH),
        },
    };
    let value = match (class, thread) {
        (THREAD_START_ADDRESS, Some(thread)) => thread.start(),
        // 底座的读写都是做完才返回的，没有没做完的
        _ => 0,
    };
    Ok(Answer { size, fields: vec![(0, value, size)], need_when_wrong: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entered_thread_is_current_until_dropped() {
        assert!(Thread::current().is_none());
        let main = Arc::new(Thread::new(0x1000));
        let outer = main.enter();
        assert_eq!(Thread::current().map(|t| t.start()), Some(0x1000));
        {
            let other = Arc::new(Thread::new(0x2000));
            let _inner = other.enter();
            assert_eq!(Thread::current().map(|t| t.start()), Some(0x2000));
            // 别的 Mac 线程不受影响
            std::thread::spawn(|| assert!(Thread::current().is_none())).join().unwrap();
        }
        assert_eq!(Thread::current().map(|t| t.start()), Some(0x1000), "里面那个丢了，换回外面的");
        drop(outer);
        assert!(Thread::current().is_none());
    }
}
