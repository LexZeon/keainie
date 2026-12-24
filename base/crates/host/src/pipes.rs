// SPDX-License-Identifier: LGPL-2.1-or-later
//! 命名管道在 Mac 上怎么连（ADR 0173）：一个实例是一对连着的套接字（[`pair`]）。
//! 建实例的拿一头；另一头在实例里等着，第一个打开另一端的拿走。规矩（行不行、答什么）在 `base_nt::pipe`，
//! 每一端怎么读写、一条条的消息怎么分在 [`End`]。答什么照真 Windows（`tools/nt-answers/q_pipe.h`、`q_listen.h`、
//! `pipes.c`，后一个的题写成 Pipes/题）。
//!
//! 实例跟着建它的那一端走：那一端的句柄都关了，等着的另一头也跟着关，名字也没了（Pipes/open_after_server）。
//!
//! 断开再连（DisconnectNamedPipe、ConnectNamedPipe）：断开时新建一对套接字，用 `dup2` 把建实例那一端的 fd 原地换成新的一头
//! （句柄、MacFile 都不用变），老的客户端那头的对面就关了；在这个进程里的客户端还会知道自己是被断开的（C00000B0，233），
//! 不是对面关了（C000014B，109）——别的进程里的分不出来，答 109。新的另一头留着，但要等建实例的那一端再等连接才让人连。
//!
//! 别的进程按名字连过来：哪个进程有哪个名字记在共用的表里（[`names`]），连、问样子、等空位都去问那个进程（[`crate::peer`]），
//! 连上了它把等着的那一头的 fd 交过来（SCM_RIGHTS），以后读写不再经过它。

mod end;
mod names;

pub use end::{cancel_synchronous, End, Handed};

use crate::files::{self, MacFile};
use crate::request::Request;
use base_nt::file::{File, Open};
use base_nt::pipe::{self, Mode, Shape};
use base_nt::Status;
use end::{Blocked, Wake};
use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// 一个实例
#[derive(Debug)]
pub struct Instance {
    state: Mutex<State>,
    /// [`State::phase`] 的样子，读写时不用锁就看得到
    phase: AtomicU32,
    /// 有人连上了、断开了：同步等连接的醒过来看
    changed: Condvar,
    shape: Shape,
    group: Arc<Group>,
    board: Weak<Board>,
}

#[derive(Debug)]
struct State {
    phase: Phase,
    /// 连着的那一端，在这个进程里的话
    client: Weak<End>,
    /// 连着的是哪个进程（Windows 的进程号）
    client_id: u32,
    /// 断开过几次：同步等连接的醒过来，号变了就是中间被断开过
    turn: u64,
    /// 异步等连接的
    waiting: Vec<Request>,
}

#[derive(Debug)]
enum Phase {
    /// 等人来连，另一头在这里
    Listening(OwnedFd),
    Connected,
    /// 断开了，还没再等：不让人连（PipeListen/async_already）
    Disconnected(OwnedFd),
    /// 建它的那一端关了
    Retired,
}

impl Phase {
    fn number(&self) -> u32 {
        match self {
            Phase::Connected => 0,
            Phase::Listening(_) => 1,
            Phase::Disconnected(_) => 2,
            Phase::Retired => 3,
        }
    }
}

/// 同名的几个实例共有的
#[derive(Debug)]
struct Group {
    /// 头一个实例建的时候写的样子（后来的实例、来连的换大小写写也还是它，Pipe/name_second_instance、name_client）
    name: Arc<[u16]>,
    /// 不分大小写找用的
    key: Vec<u16>,
    shape: Shape,
    /// WaitNamedPipe 说用默认的时候等多久（建管道时给的，Pipes/wait_default）
    timeout: Duration,
    count: AtomicU32,
    /// 让别的进程看得见
    _claim: Option<names::Claim>,
}

#[derive(Debug)]
struct Entry {
    group: Arc<Group>,
    instances: Vec<Weak<Instance>>,
}

/// 这个进程的管道，按名字（不分大小写）找。
///
/// 拿着这把锁时不能放掉最后一个 `Arc<Instance>`：它收尾要拿这把锁。
#[derive(Debug, Default)]
struct Board {
    entries: Mutex<HashMap<Vec<u16>, Entry>>,
}

/// 有实例能连了、没了：等空位的（WaitNamedPipe）醒过来看
static FREED: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

fn freed() {
    *lock(&FREED.0) += 1;
    FREED.1.notify_all();
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 一端是谁的
enum Server {
    /// 建实例的那一端，实例在这里
    Here(Arc<Instance>),
    /// 打开的那一端，连的实例在这里
    ThereOf(Weak<Instance>),
    /// 实例在别的进程里；是不是建它的那一端
    Elsewhere(bool),
}

/// 一对连着的套接字，不阻塞、不给子进程、不发 SIGPIPE，缓冲设好了
fn pair(shape: &Shape) -> io::Result<(OwnedFd, OwnedFd)> {
    let (one, two) = files::socket_pair()?;
    for fd in [&one, &two] {
        // 安全：刚开的 fd
        if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } != 0 {
            return Err(io::Error::last_os_error());
        }
        end::prepare(fd.as_raw_fd(), shape);
    }
    Ok((one, two))
}

impl Instance {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    fn turn_to(&self, state: &mut State, phase: Phase) -> Phase {
        self.phase.store(phase.number(), Ordering::Release);
        std::mem::replace(&mut state.phase, phase)
    }

    /// 连着没有（读写以前看）：还没人连是 C00000B3，断开了、关了是 C00000B0
    fn connected(&self) -> Result<(), Status> {
        match self.phase.load(Ordering::Acquire) {
            0 => Ok(()),
            1 => Err(Status::PIPE_LISTENING),
            _ => Err(Status::PIPE_DISCONNECTED),
        }
    }
    fn is_retired(&self) -> bool {
        self.phase.load(Ordering::Acquire) == 3
    }
    fn client_id(&self) -> u32 {
        self.state().client_id
    }
    /// 同名的实例还有几个
    fn count(&self) -> u32 {
        self.group.count.load(Ordering::Acquire)
    }
    fn wake(&self) {
        let _state = self.state();
        self.changed.notify_all();
    }

    /// 等人来连（ConnectNamedPipe）。`end` 是建实例的那一端。已经连着的答 C00000B2（535），连上又走了的 C00000B1（232）；
    /// 说好不等的答 C00000B3（536，Pipes/nowait_connect）；等的时候被断开了答 C00000B0（PipeListen/disconnect_while_waiting）
    pub fn listen(self: &Arc<Self>, end: &End, mut request: Request, sync: bool) -> Status {
        let mut state = self.state();
        match &state.phase {
            Phase::Connected => {
                drop(state);
                return if end.look().1 { Status::PIPE_CLOSING } else { Status::PIPE_CONNECTED };
            }
            Phase::Retired => return Status::PIPE_DISCONNECTED,
            Phase::Listening(_) => {}
            Phase::Disconnected(_) => {
                if let Phase::Disconnected(other) = self.turn_to(&mut state, Phase::Connected) {
                    self.turn_to(&mut state, Phase::Listening(other));
                    freed();
                }
            }
        }
        if end.mode().no_wait {
            return Status::PIPE_LISTENING;
        }
        if !sync {
            let status = request.wait();
            state.waiting.push(request);
            return status;
        }
        let blocked = Blocked::here(0, request.iosb, request.thread, Wake::Instance(Arc::downgrade(self)));
        let turn = state.turn;
        loop {
            if state.turn != turn {
                return Status::PIPE_DISCONNECTED;
            }
            if !matches!(state.phase, Phase::Listening(_)) {
                drop(state);
                return request.finish(Status::SUCCESS, 0);
            }
            if blocked.cancelled() {
                return base_nt::socket::status::CANCELLED;
            }
            state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// 有人来连：在等的话，拿走另一头。`by` 是哪个进程（Windows 的进程号）
    fn take(&self, by: u32) -> Option<OwnedFd> {
        let mut state = self.state();
        if !matches!(state.phase, Phase::Listening(_)) {
            return None;
        }
        let Phase::Listening(other) = self.turn_to(&mut state, Phase::Connected) else { return None };
        state.client_id = by;
        for request in std::mem::take(&mut state.waiting) {
            request.finish(Status::SUCCESS, 0);
        }
        self.changed.notify_all();
        Some(other)
    }

    /// 断开（DisconnectNamedPipe）。`end` 是建实例的那一端。已经断开了答 C00000B0（Pipes/disconnect_again）
    pub fn disconnect(&self, end: &End) -> Status {
        let Ok((mine, other)) = pair(&self.shape) else { return Status::INSUFFICIENT_RESOURCES };
        let (client, waiting) = {
            let mut state = self.state();
            if matches!(state.phase, Phase::Disconnected(_) | Phase::Retired) {
                return Status::PIPE_DISCONNECTED;
            }
            self.turn_to(&mut state, Phase::Disconnected(other));
            state.turn += 1;
            state.client_id = 0;
            self.changed.notify_all();
            (std::mem::take(&mut state.client), std::mem::take(&mut state.waiting))
        };
        for request in waiting {
            request.finish(Status::PIPE_DISCONNECTED, 0);
        }
        if let Some(client) = client.upgrade() {
            client.cut_off();
        }
        end.replace(mine.as_raw_fd()).err().unwrap_or(Status::SUCCESS)
    }

    /// 撤掉等连接的。`wanted` 看 IO_STATUS_BLOCK 和提出它的线程
    fn cancel(&self, wanted: &dyn Fn(u64, u64) -> bool) -> usize {
        let mut state = self.state();
        let (gone, kept): (Vec<_>, Vec<_>) =
            std::mem::take(&mut state.waiting).into_iter().partition(|r| wanted(r.iosb, r.thread));
        state.waiting = kept;
        let count = gone.len();
        for request in gone {
            request.finish(base_nt::socket::status::CANCELLED, 0);
        }
        count
    }

    /// 建它的那一端关了：名字里没有它了，等着的都收场。叫几次都行
    fn retire(&self) {
        let waiting = {
            let mut state = self.state();
            if matches!(state.phase, Phase::Retired) {
                return;
            }
            self.turn_to(&mut state, Phase::Retired);
            self.changed.notify_all();
            std::mem::take(&mut state.waiting)
        };
        for request in waiting {
            request.finish(Status::PIPE_BROKEN, 0);
        }
        self.group.count.fetch_sub(1, Ordering::AcqRel);
        if let Some(board) = self.board.upgrade() {
            let mut entries = lock(&board.entries);
            if let Some(entry) = entries.get_mut(&self.group.key).filter(|e| Arc::ptr_eq(&e.group, &self.group)) {
                entry.instances.retain(|other| !std::ptr::eq(other.as_ptr(), self));
                if entry.instances.is_empty() {
                    let gone = entries.remove(&self.group.key);
                    drop(entries);
                    drop(gone);
                }
            }
        }
        freed();
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.retire();
    }
}

/// 名字不分大小写（NtCreateNamedPipeFile/unlimited_upper_case、open_inbound_upper_case）。只问过英文字母，别的照原样
fn key(name: &[u16]) -> Vec<u16> {
    name.iter().map(|&c| if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }).collect()
}

/// 没有名字的管道（文档「CreatePipe」）：借来的 kernelbase 给它起的名字以这个开头
fn is_nameless(name: &[u16]) -> bool {
    const PREFIX: &str = "Win32.Pipes.";
    name.iter().copied().take(PREFIX.len()).eq(PREFIX.encode_utf16())
}

/// 这个进程的 Windows 进程号
fn my_id() -> u32 {
    base_nt::process::id_from_mac(std::process::id())
}

/// 有名字的管道：这个进程的，和别的进程的
#[derive(Default)]
pub struct Pipes {
    board: Arc<Board>,
}

impl Pipes {
    /// `NtCreateNamedPipeFile`：建一个实例，返回这一端和 IO_STATUS_BLOCK 的 Information。
    /// 别的进程有同名的，照它的样子、实例算在一起（Pipes/their_name_join、their_name_full）
    pub fn create(&self, name: &[u16], call: &pipe::Create, open: Open) -> Result<(File<MacFile>, u64), Status> {
        let key = key(name);
        let table = names::Table::shared();
        let far = table.map_or(Vec::new(), |table| table.owners(&key, std::process::id()));
        let far = far
            .into_iter()
            .filter_map(|mac| crate::peer::pipe_look(mac, &key))
            .reduce(|(shape, a), (_, b)| (shape, a + b));
        let mut entries = lock(&self.board.entries);
        let near = entries.get(&key).map(|entry| (entry.group.shape, entry.instances.len() as u32));
        let existing = match (near, far) {
            (Some((shape, here)), Some((_, there))) => Some((shape, here + there)),
            (near, far) => near.or(far),
        };
        let information = pipe::decide(existing, call)?;
        let mut asked = call.shape();
        if is_nameless(name) {
            // 真的 CreatePipe 建的两个方向都许（Pipes/anon_read 的 way=2），借来的 kernelbase 只许一个
            asked.share = 3;
        }
        // 原来有的话样子照原来的，只有配额是自己的
        let shape = existing.map_or(asked, |(shape, _)| Shape {
            share: shape.share,
            most: shape.most,
            message: shape.message,
            ..asked
        });
        let (mine, other) = pair(&shape).map_err(|_| Status::NO_MEMORY)?;
        let entry = entries.entry(key.clone()).or_insert_with(|| {
            let claim = table.and_then(|table| table.claim(&key, std::process::id()));
            let (name, count) = (Arc::from(name), AtomicU32::new(0));
            let group = Arc::new(Group { name, key, shape, timeout: call.timeout(), count, _claim: claim });
            Entry { group, instances: Vec::new() }
        });
        let instance = Arc::new(Instance {
            phase: AtomicU32::new(1),
            state: Mutex::new(State {
                phase: Phase::Listening(other),
                client: Weak::new(),
                client_id: 0,
                turn: 0,
                waiting: Vec::new(),
            }),
            changed: Condvar::new(),
            shape,
            group: entry.group.clone(),
            board: Arc::downgrade(&self.board),
        });
        entry.group.count.fetch_add(1, Ordering::AcqRel);
        entry.instances.push(Arc::downgrade(&instance));
        let name = entry.group.name.clone();
        drop(entries);
        freed();
        let mode = if shape.message { call.mode() } else { Mode { message: false, ..call.mode() } };
        let end = End::new(mine.as_raw_fd(), name, shape, mode, Server::Here(instance));
        let file = files::wrap_pipe_end(mine, open.keeps_position, end).map_err(|_| Status::NO_MEMORY)?;
        Ok((file, information))
    }

    /// 打开另一端（`NtOpenFile`、`NtCreateFile` 用管道的名字）：拿走一个还没人连的实例等着的那一头。
    /// 没有这个名字、实例都关了：C0000034（/open_missing、/open_after_close）；实例都有人连着了：C00000AC（/open_other_end_again）
    pub fn open(&self, name: &[u16], open: Open) -> Result<File<MacFile>, Status> {
        let key = key(name);
        let answer = match self.take(&key, open.access, my_id()) {
            Ok((instance, fd)) => {
                let (name, shape) = (instance.group.name.clone(), instance.shape);
                let whose = Server::ThereOf(Arc::downgrade(&instance));
                let end = End::new(fd.as_raw_fd(), name, shape, Mode::default(), whose);
                end.met(my_id());
                instance.state().client = Arc::downgrade(&end);
                return files::wrap_pipe_end(fd, open.keeps_position, end).map_err(|_| Status::NO_MEMORY);
            }
            Err(status) => status,
        };
        // 这里没有、都占着：看别的进程的
        let mut answer = answer;
        let others = names::Table::shared().map_or(Vec::new(), |table| table.owners(&key, std::process::id()));
        for mac in others {
            match crate::peer::pipe_open(mac, &key, open.access) {
                Ok((handed, fd)) => {
                    let end = End::arrived(fd.as_raw_fd(), handed);
                    return files::wrap_pipe_end(fd, open.keeps_position, end).map_err(|_| Status::NO_MEMORY);
                }
                Err(Status::OBJECT_NAME_NOT_FOUND) => {}
                Err(status) => answer = status,
            }
        }
        Err(answer)
    }

    /// 在这个进程里找一个等着的实例，拿走另一头
    fn take(&self, key: &[u16], access: u32, by: u32) -> Result<(Arc<Instance>, OwnedFd), Status> {
        // 先于锁放手的话，最后一个 Arc<Instance> 会在锁里收尾：放在锁外面（后声明的先放）
        let mut held = Vec::new();
        let entries = lock(&self.board.entries);
        let entry = entries.get(key).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        pipe::other_end_allowed(entry.group.shape, access)?;
        for instance in &entry.instances {
            let Some(instance) = instance.upgrade() else { continue };
            if let Some(fd) = instance.take(by) {
                return Ok((instance, fd));
            }
            held.push(instance);
        }
        // 实例都有人连着了，连过又走了的也算（/open_after_writer_left）；断开了还没再等的也连不上
        Err(Status::PIPE_NOT_AVAILABLE)
    }

    /// 别的进程来连（[`crate::peer`]）：答那一端要知道的和 fd
    pub fn open_for(&self, key: &[u16], access: u32, by: u32) -> Result<(Handed, OwnedFd), Status> {
        let (instance, fd) = self.take(key, access, by)?;
        let handed = Handed {
            server: false,
            name: instance.group.name.to_vec(),
            shape: instance.shape,
            mode: Mode::default(),
            left: None,
            other: my_id(),
        };
        Ok((handed, fd))
    }

    /// 这个名字在这个进程里的样子、几个实例
    pub fn look(&self, key: &[u16]) -> Option<(Shape, u32)> {
        lock(&self.board.entries).get(key).map(|entry| (entry.group.shape, entry.instances.len() as u32))
    }

    /// 建管道时说的默认等多久
    pub fn default_timeout(&self, key: &[u16]) -> Option<Duration> {
        lock(&self.board.entries).get(key).map(|entry| entry.group.timeout)
    }

    /// 等有空的实例（WaitNamedPipe，[MS-FSCC]「FSCTL_PIPE_WAIT Request」）：有了答成功，等够了 C00000B5（Pipes/wait_busy 121），
    /// 没有这个名字 C0000034（wait_missing 2）。`timeout` 不给是用建管道时说的那个；很久的当一直等
    pub fn wait(&self, name: &[u16], timeout: Option<Duration>) -> Status {
        let key = key(name);
        let status = self.wait_here(&key, timeout);
        if status != Status::OBJECT_NAME_NOT_FOUND {
            return status;
        }
        let others = names::Table::shared().map_or(Vec::new(), |table| table.owners(&key, std::process::id()));
        for mac in others {
            match crate::peer::pipe_wait(mac, &key, timeout) {
                Status::OBJECT_NAME_NOT_FOUND => {}
                status => return status,
            }
        }
        Status::OBJECT_NAME_NOT_FOUND
    }

    /// 同 [`Pipes::wait`]，只看这个进程的
    pub fn wait_here(&self, key: &[u16], timeout: Option<Duration>) -> Status {
        let start = Instant::now();
        loop {
            // 先记下号再看：看完以后才变的，号就不一样了，不会漏
            let seen = *lock(&FREED.0);
            let (free, default) = {
                let mut held = Vec::new();
                let entries = lock(&self.board.entries);
                let Some(entry) = entries.get(key) else { return Status::OBJECT_NAME_NOT_FOUND };
                held.extend(entry.instances.iter().filter_map(Weak::upgrade));
                let default = entry.group.timeout;
                drop(entries);
                (held.iter().any(|instance| instance.connected() == Err(Status::PIPE_LISTENING)), default)
            };
            if free {
                return Status::SUCCESS;
            }
            let Some(left) = timeout.unwrap_or(default).checked_sub(start.elapsed()) else { return Status::IO_TIMEOUT };
            let number = lock(&FREED.0);
            if *number == seen {
                let _ = FREED.1.wait_timeout(number, left.min(Duration::from_secs(3600)));
            }
        }
    }
}

#[cfg(test)]
mod tests;
