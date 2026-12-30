// SPDX-License-Identifier: LGPL-2.1-or-later
//! 没有窗口的控制台的服务线程。屏幕、标题、代码页、名单和有窗口的是同一份 [`Screen`]，只是不往外画。
//! conquiet.c 的 heir：开它的那个走了、被结束了，接着它的还看得见原来的字，所以那时分一个 Mac 进程出去接着管。
use super::*;
use base_nt::start::Startup;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, Mutex, PoisonError,
};

pub(in crate::conpty) fn new(pages: PathBuf, oem: u32, start: &Startup, above: Option<u32>) -> Screen {
    // 要 50×40 给的是 120×40（conquiet.c 的 sized），要 137×53 就是 137×53；看得见的那一块和屏幕一样宽、三十行（conscreen.c）
    let mut start = start.clone();
    start.numbers[4] = start.numbers[4].max(120);
    start.numbers[5] = start.numbers[5].max(30);
    let mut s = window::initial(&start);
    s.grid.win = [0, 0, s.grid.w - 1, 29];
    s.above = above;
    s.first_pages(pages, oem);
    s
}

/// 主人的进程要走了会在这一头说一声；另一样是 [`crate::conpty::quiet::Seed::abandon`]
type Owner = (UnixStream, Arc<dyn Fn() + Send + Sync>);

/// 收请求，直到每一个客户都断开。分出去的那份没有主人
pub(in crate::conpty) fn run(
    channel: UnixStream,
    mut leaving: Option<Owner>,
    shared: Arc<Mutex<Screen>>,
    handed: &AtomicU32,
) -> io::Result<()> {
    loop {
        let poll = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let mut wait = [poll(channel.as_raw_fd()), poll(leaving.as_ref().map_or(-1, |(owner, _)| owner.as_raw_fd()))];
        // 有人在等一行：隔一会儿看看他走了没有
        let screen = || shared.lock().unwrap_or_else(PoisonError::into_inner);
        let timeout = if screen().readers.is_empty() { -1 } else { 500 };
        // 安全：数组和长度相符，两个描述符整个调用都有主人
        if unsafe { libc::poll(wait.as_mut_ptr(), wait.len() as _, timeout) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        let mut screen = screen();
        if wait[0].revents != 0 {
            let Some((_, Some(fd))) = peer::receive(&channel)? else { return Ok(()) };
            let _ = screen.accept(fd.into());
        }
        if wait[1].revents != 0 {
            let Some((mut owner, abandon)) = leaving.take() else { continue };
            if owner.read(&mut [0])? == 0 {
                continue;
            }
            screen.listeners.retain(|(_, s)| connected(s));
            if !screen.listeners.is_empty() || screen.joined < handed.load(Ordering::Relaxed) {
                // 安全：子进程里只有这一条线程，只用留着的 fd 和自己那份内存，做完就 _exit
                if unsafe { libc::fork() } == 0 {
                    drop(owner);
                    settle(&channel, &screen);
                    abandon();
                    drop(screen);
                    let _ = run(channel, None, shared.clone(), handed);
                    // 安全：不再回来
                    unsafe { libc::_exit(0) }
                }
            }
            return owner.write_all(&[1]);
        }
        screen.deliver();
    }
}

/// 分出来的进程里：别的 fd 都关掉（管道、文件的另一头在等它们关），也不跟着终端的 Ctrl+C 走
fn settle(channel: &UnixStream, screen: &Screen) {
    let lines = screen.listeners.iter().map(|(_, s)| s).chain(screen.leases.iter().map(|(_, s)| s));
    let lines = lines.chain(screen.readers.iter().map(|r| &r.reply)).chain([channel]);
    let keep: std::collections::HashSet<_> = lines.map(AsRawFd::as_raw_fd).collect();
    // 安全：这个进程是刚分出来的，关掉的 fd 再没有别人用
    unsafe {
        libc::setsid();
        for fd in (0..libc::getdtablesize()).filter(|fd| !keep.contains(fd)) {
            libc::close(fd);
        }
    }
}
