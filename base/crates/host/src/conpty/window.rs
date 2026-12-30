// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「Creation of a Console」「FreeConsole」「AttachConsole」。连接活到 FreeConsole，
//! 进程只留弱引用。旧的输入、输出句柄不能延长窗口寿命，也不能跑到下一个控制台去。
use super::*;
use std::sync::{Mutex, Weak};

pub(crate) const VIEW: u32 = 2;
pub(crate) const JOIN: u32 = 3;

#[derive(Debug)]
pub(crate) struct Session {
    pub line: Arc<UnixStream>,
    events: OnceLock<UnixStream>,
    hwnd: OnceLock<u32>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(events) = self.events.get() {
            let _ = events.shutdown(std::net::Shutdown::Both);
        }
    }
}
static ACTIVE: OnceLock<Mutex<Weak<Session>>> = OnceLock::new();
static ARRIVING: Mutex<Option<Arc<Session>>> = Mutex::new(None);
static HANDLER: OnceLock<crate::run::Control> = OnceLock::new();

pub(super) fn current() -> Weak<Session> {
    ACTIVE.get().map(|slot| slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()).unwrap_or_default()
}
pub(crate) fn window_line() -> Option<Arc<UnixStream>> {
    current().upgrade().map(|s| s.line.clone())
}
pub(crate) fn is_window(line: &Arc<UnixStream>) -> bool {
    window_line().is_some_and(|s| Arc::ptr_eq(&s, line))
}

// conwin/windows-2025-more「首离开后问旧窗」：断开后问旧 HWND 仍答上次的身份。
// 先由调用方确认真窗口还在。消息分派仍找创建窗口的线程。
static LAST: Mutex<Option<(u32, u32, u32)>> = Mutex::new(None);
pub(crate) fn allocator(hwnd: u32) -> Option<(u32, u32)> {
    if let Some(s) = current().upgrade().filter(|s| s.hwnd.get() == Some(&hwnd)) {
        let mut reply = handoff(&s.line, &[3]).ok()?;
        reply.set_read_timeout(Some(std::time::Duration::from_secs(3))).ok()?;
        let mut pid = [0; 4];
        let mut tid = [0; 4];
        reply.read_exact(&mut pid).ok()?;
        reply.read_exact(&mut tid).ok()?;
        let owner = (hwnd, u32::from_le_bytes(pid), u32::from_le_bytes(tid));
        *LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(owner);
        return Some((owner.1, owner.2));
    }
    let (window, pid, tid) = (*LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner))?;
    (window == hwnd).then_some((pid, tid))
}

fn join(line: Arc<UnixStream>) -> Result<Arc<Session>, Status> {
    let session = Arc::new(Session { line, events: OnceLock::new(), hwnd: OnceLock::new() });
    {
        let mut active = ACTIVE.get_or_init(Mutex::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if active.strong_count() != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        *active = Arc::downgrade(&session);
    }
    if HANDLER.get().is_some() {
        watch(&session).map_err(|_| Status::PIPE_BROKEN)?;
    }
    Ok(session)
}

pub(super) fn arrive_window(line: UnixStream) -> io::Result<()> {
    let session = join(Arc::new(line)).map_err(|_| io::ErrorKind::InvalidData)?;
    *ARRIVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(session);
    Ok(())
}
/// 进程要结束了：先从控制台的名单上走掉，再交退出码。等到它结束的人马上问，名单上就没有它
/// （conwin/windows-2025-more「首进程退出后」）。只关往外写的那半：服务端看到断开，自己的事件线程不会当成窗口被关。
/// 收尾时别的线程可能停在锁里，拿不到就算了，进程一没连接照样断。
pub(crate) fn leave() {
    let Some(Ok(active)) = ACTIVE.get().map(Mutex::try_lock) else { return };
    if let Some(events) = active.upgrade().as_ref().and_then(|s| s.events.get()) {
        let _ = events.shutdown(std::net::Shutdown::Write);
    }
}
pub(super) fn owner() -> Option<Arc<Session>> {
    ARRIVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}

// Wine 的 alloc_console 相对 Reference 建连接，AttachConsole 先开空连接，再给进程号。
pub(crate) fn bind(how: file::Open, line: Option<Arc<UnixStream>>) -> Result<File<MacFile>, Status> {
    let bound = OnceLock::new();
    if let Some(line) = line {
        bound.set(join(line)?).map_err(|_| Status::INVALID_HANDLE)?;
    }
    device(how, Port::Binding(bound))
}
pub(super) fn attach(slot: &OnceLock<Arc<Session>>, input: &[u8]) -> Result<Vec<u8>, Status> {
    let id = u32::from_le_bytes(input.try_into().map_err(|_| Status::INVALID_PARAMETER)?);
    let line = peer::console_line(id).map_err(|_| Status::INVALID_HANDLE)?;
    slot.set(join(Arc::new(line))?).map_err(|_| Status::ACCESS_DENIED)?;
    Ok(Vec::new())
}

pub(crate) fn handler(notify: crate::run::Control) -> io::Result<()> {
    let _ = HANDLER.set(notify);
    if let Some(s) = current().upgrade() {
        watch(&s)
    } else if CLIENT.get().is_some() {
        listen(|code| {
            if let Some(f) = HANDLER.get() {
                f.notify(code, false)
            }
        })
    } else {
        Ok(())
    }
}
fn watch(session: &Arc<Session>) -> io::Result<()> {
    // 文档「GetConsoleProcessList」「HandlerRoutine」。先登记，再让程序拿到控制台。
    let tid = base_nt::thread::Thread::current().ok_or(io::ErrorKind::NotConnected)?.id() as u32;
    let identity = [base_nt::process::this_id(), tid].map(u32::to_le_bytes);
    let mut events = handoff(&session.line, identity.as_flattened())?;
    let mut hwnd = [0; 4];
    events.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
    events.read_exact(&mut hwnd)?;
    events.set_read_timeout(None)?;
    let _ = session.hwnd.set(u32::from_le_bytes(hwnd));
    session.events.set(events.try_clone()?).map_err(|_| io::ErrorKind::AlreadyExists)?;
    let weak = Arc::downgrade(session);
    ready().reset();
    std::thread::Builder::new().name("keainie-console-events".into()).spawn(move || loop {
        let mut byte = [0];
        let code = if events.read_exact(&mut byte).is_err() { 2 } else { byte[0] };
        if weak.strong_count() == 0 {
            break;
        }
        match code {
            3 => {
                ready().reset();
            }
            4 => {
                ready().set();
            }
            _ => {
                if let Some(f) = HANDLER.get() {
                    f.notify(code.into(), true)
                }
            }
        }
        if code == 2 {
            break;
        }
    })?;
    Ok(())
}

// 文档「GetStdHandle」「ReadFile」「WriteFile」。同一进程的 Win32 窗口只收可见的格子，
// 另一条管道交键、鼠标、大小和关闭。两个方向都只在自己这一端保留一个描述符。
pub(crate) fn view(
    channel: OwnedFd,
    ntdll: &std::path::Path,
    oem: u32,
    start: &base_nt::start::Startup,
) -> io::Result<[OwnedFd; 2]> {
    let (pictures, write) = io::pipe()?;
    let (read, events) = io::pipe()?;
    crate::cocoa::console::prepare(&events)?;
    let screen = service::window::new(ntdll, oem, start)?;
    std::thread::Builder::new().name("keainie-console-view".into()).spawn(move || {
        if let Err(error) = service::window::run(channel.into(), read, write, screen) {
            diagnostic!("底座：控制台窗口断开：{error}");
        }
    })?;
    Ok([pictures.into(), events.into()])
}

// 文档「SetConsoleCtrlHandler」：处理过的 Ctrl+C 交给控制处理函数。
pub(super) fn interrupt() {
    if let Some(handler) = HANDLER.get() {
        handler.notify(0, false)
    }
}
