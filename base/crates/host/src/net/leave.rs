// SPDX-License-Identifier: LGPL-2.1-or-later
//! 关了、进程结束了，还没送完的接着送。
//!
//! 文档「closesocket function」：没要 SO_LINGER 的马上返回，没送完的在后台送完（graceful shutdown）；「send function」：
//! 答了发成，只说系统收下了。Windows 收下的归系统送，进程没了也送完（Net/close_sending_*、exit_sending_*）；Mac 的发送
//! 缓冲放不下的在我们自己手里（[`super::Writing::keep`]），所以关了以后另拿一个 fd 送完才真关，进程结束时尽量塞给 Mac，
//! 塞不下的分一个 Mac 进程出去送。

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::TryLockError;

/// Net/exit_sending_*：已经关了或说过不再发、还有数据没交给 Mac 的流。停环境只问有无，
/// 不用逐个拿套接字的锁。一个流一份，关句柄时跟着队列移交，送完、撤完或断开就放掉。
static DRAINING: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug)]
pub(super) struct Tail(());

impl Tail {
    pub(super) fn new() -> Self {
        DRAINING.fetch_add(1, Ordering::Relaxed);
        Self(())
    }
}

impl Drop for Tail {
    fn drop(&mut self) {
        DRAINING.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(crate) fn draining() -> bool {
    DRAINING.load(Ordering::Relaxed) != 0
}

/// 关了还在送的：只有这里拿着
static LEAVING: Mutex<Vec<Arc<Socket>>> = Mutex::new(Vec::new());

fn leaving() -> MutexGuard<'static, Vec<Arc<Socket>>> {
    LEAVING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `fd` 的套接字关了：`writes` 换一个 fd 接着送，送完再关。`shut` 是程序说过不发了；没说过的不替它说：连接可能还交给了
/// 别的进程。fd 用完了的答 false
pub(super) fn leave(fd: RawFd, create: Create, writes: VecDeque<Writing>, shut: bool, tail: Tail) -> bool {
    let Some(fd) = mac::duplicate(fd) else { return false };
    let socket = Socket::with(fd.as_raw_fd(), Some(create), Phase::Connected);
    {
        let mut state = socket.state();
        state.writes = writes;
        state.tail = Some(tail);
        state.write_shut = shut;
        state.leaving = Some(fd);
    }
    leaving().push(socket.clone());
    socket.changed(1);
    true
}

/// 送完了，或者断了：关掉
pub(super) fn left(socket: &Arc<Socket>) {
    engine::forget(socket.id);
    leaving().retain(|one| !Arc::ptr_eq(one, socket));
}

/// 进程马上要结束：没送完的接着送完（Net/exit_sending_*）。没关、也没说过不发了的，真 Windows 硬断
/// （Net/exit_sending_big），我们照样送完，缘由和关的时候一样（[`Socket::close_writes`]）。可能在信号处理里（程序要求马上
/// 结束），拿不到的锁不一直等
pub fn finish() {
    let sockets = engine::watched::<Socket>();
    let mut rest = Vec::new();
    for socket in &sockets {
        let Some(mut state) = lock_soon(socket) else { continue };
        let stream = state.create.is_some_and(|create| create.kind == SOCK_STREAM);
        if !stream || state.writes.is_empty() || state.resets() {
            continue;
        }
        mac::reset_when_closed(socket.fd, false);
        mac::largest_buffer(socket.fd);
        if !pump(socket, &mut state) {
            rest.push((socket, state));
        }
    }
    if rest.is_empty() {
        return;
    }
    // 安全：子进程里只有这一条线程，下面只用留着的 fd 和自己那份内存，不碰别的锁，做完就 _exit
    if unsafe { libc::fork() } == 0 {
        send_rest(rest);
        // 安全：不再回来
        unsafe { libc::_exit(0) }
    }
    // 锁拿着不放：别的线程不再送，不然两边各送一份
    std::mem::forget(rest);
}

/// 一百毫秒里拿得到的锁
fn lock_soon(socket: &Socket) -> Option<MutexGuard<'_, State>> {
    for _ in 0..100 {
        match socket.state.try_lock() {
            Ok(state) => return Some(state),
            Err(TryLockError::Poisoned(state)) => return Some(state.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    None
}

/// 能送多少送多少，送完了（断了也算）答 true
fn pump(socket: &Socket, state: &mut State) -> bool {
    while let Some(mut writing) = state.writes.pop_front() {
        if socket.send_now(state, true, &mut writing).is_none() {
            state.writes.push_front(writing);
            return false;
        }
    }
    if state.write_shut {
        mac::shutdown(socket.fd, libc::SHUT_WR);
    }
    state.check_tail();
    true
}

/// 对面这么久一个字节也不收就不送了：不让一个看不见的进程一直留着
const PATIENCE: i32 = 120_000;

/// 分出来的进程里：别的 fd 都关掉（管道、终端的另一头在等它们关），把剩下的送完
fn send_rest(mut rest: Vec<(&Arc<Socket>, MutexGuard<'_, State>)>) {
    let mut keep = Vec::new();
    for (socket, state) in &rest {
        keep.push(socket.fd);
        keep.extend(state.writes.iter().flat_map(|w| &w.segments).filter_map(|s| match s {
            Segment::File { fd, .. } => Some(fd.as_raw_fd()),
            _ => None,
        }));
    }
    // 安全：这个进程是刚分出来的，关掉的 fd 再没有别人用
    unsafe {
        for fd in (0..libc::getdtablesize()).filter(|fd| !keep.contains(fd)) {
            libc::close(fd);
        }
    }
    while !rest.is_empty() {
        let mut waiting: Vec<_> =
            rest.iter().map(|(s, _)| libc::pollfd { fd: s.fd, events: libc::POLLOUT, revents: 0 }).collect();
        // 安全：waiting 是自己的，长度对
        if unsafe { libc::poll(waiting.as_mut_ptr(), waiting.len() as libc::nfds_t, PATIENCE) } == 0 {
            rest.iter().for_each(|(socket, _)| mac::reset_when_closed(socket.fd, true));
            return;
        }
        // 送完一个关一个
        rest.retain_mut(|(socket, state)| {
            let done = pump(socket, state);
            if done {
                // 安全：这个进程里只有这里用它，关了就不再碰
                unsafe { libc::close(socket.fd) };
            }
            !done
        });
    }
}
