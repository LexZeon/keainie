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
    allocator: Option<u32>,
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

// conwin/windows-2025 的「归属」：新建控制台的客户问到自己分配时的线程。
// 只给公开查询用，窗口表、消息路由和窗口过程仍归画窗口的线程。继承和再接待 --owner。
pub(crate) fn allocator(hwnd: u32) -> Option<(u32, u32)> {
    current().upgrade()?.allocator(hwnd)
}

impl Session {
    fn allocator(&self, hwnd: u32) -> Option<(u32, u32)> {
        if self.hwnd.get() != Some(&hwnd) {
            return None;
        }
        Some((base_nt::process::this_id(), self.allocator?))
    }
    pub(super) fn remember(&self, line: &Arc<UnixStream>, bytes: &[u8]) {
        if Arc::ptr_eq(&self.line, line) {
            if let Some(&word) = bytes.first_chunk() {
                let _ = self.hwnd.set(u32::from_le_bytes(word));
            }
        }
    }
}

fn join(line: Arc<UnixStream>, allocator: Option<u32>) -> Result<Arc<Session>, Status> {
    let session = Arc::new(Session { line, events: OnceLock::new(), allocator, hwnd: OnceLock::new() });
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
    let session = join(Arc::new(line), None).map_err(|_| io::ErrorKind::InvalidData)?;
    *ARRIVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(session);
    Ok(())
}
pub(super) fn owner() -> Option<Arc<Session>> {
    ARRIVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}

// Wine 的 alloc_console 相对 Reference 建连接，AttachConsole 先开空连接，再给进程号。
pub(crate) fn bind(how: file::Open, line: Option<Arc<UnixStream>>) -> Result<File<MacFile>, Status> {
    let bound = OnceLock::new();
    if let Some(line) = line {
        let thread = base_nt::thread::Thread::current().map(|t| t.id() as u32);
        bound.set(join(line, thread)?).map_err(|_| Status::INVALID_HANDLE)?;
    }
    device(how, Port::Binding(bound))
}
pub(super) fn attach(slot: &OnceLock<Arc<Session>>, input: &[u8]) -> Result<Vec<u8>, Status> {
    let id = u32::from_le_bytes(input.try_into().map_err(|_| Status::INVALID_PARAMETER)?);
    let line = peer::console_line(id).map_err(|_| Status::INVALID_HANDLE)?;
    slot.set(join(Arc::new(line), None)?).map_err(|_| Status::ACCESS_DENIED)?;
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
    let mut events = handoff(&session.line, &base_nt::process::this_id().to_le_bytes())?;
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
            eprintln!("底座：控制台窗口断开：{error}");
        }
    })?;
    Ok([pictures.into(), events.into()])
}

// conwin 的「归属」「最后离开」。只有当前连接答过的 HWND 能用客户身份。
#[test]
fn client_identity_is_scoped_to_the_connection() -> io::Result<()> {
    let (line, other) = UnixStream::pair()?;
    let line = Arc::new(line);
    let session = Session { line: line.clone(), events: OnceLock::new(), allocator: Some(123), hwnd: OnceLock::new() };
    session.remember(&Arc::new(other), &47u32.to_le_bytes());
    assert_eq!(session.allocator(47), None);
    session.remember(&line, &47u32.to_le_bytes());
    assert_eq!(session.allocator(47), Some((base_nt::process::this_id(), 123)));
    assert_eq!(session.allocator(48), None);
    Ok(())
}
