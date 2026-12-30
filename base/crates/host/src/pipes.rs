// SPDX-License-Identifier: LGPL-2.1-or-later
//! 命名管道在 Mac 上怎么连（ADR 0173）：一个实例是一对连着的套接字（[`pair`]）。
//! 建实例的拿一头；另一头在实例里等着，第一个打开另一端的拿走。规矩（行不行、答什么）在 `base_nt::pipe`，
//! 每一端怎么读写、一条条的消息怎么分在 [`End`]。答什么照真 Windows（`tools/nt-answers/q_pipe.h`、`q_listen.h`、
//! `pipes.c`，后一个的题写成 Pipes/题）。
//!
//! 实例跟着建它的那一端走：那一端的句柄都关了，等着的另一头也跟着关，名字也没了（Pipes/open_after_server）。
//! 那一端给了别的进程（继承、复制）的，这边关了实例还在：等着的另一头留在这个进程的表里，照样让人连（`q_handed_pipe.c` 的
//! Handed/idle_*），那边也没了（另一头报 POLLHUP）才收。那边一断开，实例就搬到那边名下（[`Board::adopt`]，Handed/serve_*），
//! 跟这边说一声（[`Pipes::cut_for`]）：这边还留着自己那份的话，这一份也断开了，不再让人连、不算一个实例（Lent/cut_*、count_*）。
//! 和真 Windows 不一样的：建管道的进程整个退了、那边还没断开过，就连不上了（答都占着）；第三个进程连着的不算进「几个实例」；
//! 一边断开过以后，几边再等连接就是各等各的（真 Windows 上还是同一个实例，一个人连上，几边都等到了）。
//!
//! 断开再连（DisconnectNamedPipe、ConnectNamedPipe）：断开时新建一对套接字，用 `dup2` 把建实例那一端的 fd 原地换成新的一头
//! （句柄、MacFile 都不用变），老的客户端那头的对面就关了；在这个进程里的客户端还会知道自己是被断开的（C00000B0，233），
//! 不是对面关了（C000014B，109）——别的进程里的分不出来，答 109。新的另一头留着，但要等建实例的那一端再等连接才让人连。
//!
//! 别的进程按名字连过来：哪个进程有哪个名字记在共用的表里（[`names`]），连、问样子、等空位都去问那个进程（[`crate::peer`]），
//! 连上了它把等着的那一头的 fd 交过来（SCM_RIGHTS），以后读写不再经过它。
//!
//! 等人来连（ConnectNamedPipe）也是这样：拿着建实例那一端的进程，实例不在它那里的，去问实例所在的进程（[`Home`]），在那边排着，
//! 有人连上了那边说一声（Handed/wait_keep、later_two）；那个进程已经退了，实例就在这边重新做一个（wait_orphan）。
//!
//! # 锁
//!
//! 从外到里，拿着里面的不许再要外面的：
//! 1. 一端搬家的锁（[`End::moving`]）：把实例搬到这边来、断开、关都拿着它，所以搬到一半的谁也看不到，关了的不会再换 fd；
//! 2. 名字的表（[`Board`] 的 `entries`）；
//! 3. 一个实例的 `state`；
//! 4. 一端的读队、写队（[`end`] 的 `Line`）：同时只拿一把，换 fd 时两把都拿，先读后写；断开时拿着实例的，先后拿两端的；
//! 5. 最里层的：收尾（[`Request::finish`]）碰的、等着的线程（[`sleep`]）、[`FREED`]、[`GUESTS`]、收掉的连着谁（`parted`）、引擎的表、
//!    一端托出去的（`far`）。
//!
//! 拿着哪一把都只做当场做得完的事，**不等人**。要等的先排进队里、放开所有的锁再睡；断开、撤、关的人把它从队里拿出来、
//! 给它结果、叫一声就走，不等它醒。谁从队里拿出来谁收尾，所以每个只收一次。[`Board`] 的锁里不能放掉最后一个 `Arc<Instance>`，
//! 它收尾要拿这把锁。

mod end;
mod names;

// 管道名字在同一张定长表里，收掉死进程占的格子；从没建过管道的环境不新建。
#[cfg(target_arch = "x86_64")]
pub(crate) fn sweep_names(folder: &std::path::Path) {
    if folder.join("pipe-names-1").is_file() {
        if let Some(table) = names::Table::shared() {
            table.sweep_all();
        }
    }
}
mod sleep;

pub use end::{End, Handed};
pub use sleep::cancel_synchronous;
pub(crate) use sleep::told;

use crate::engine::{self, Watched};
use crate::files::{self, MacFile};
use crate::request::Request;
use base_nt::file::{File, Open};
use base_nt::pipe::{self, Mode, Shape};
use base_nt::socket::status::CANCELLED;
use base_nt::Status;
use end::Moving;
use sleep::{Sleeping, Who};
use std::collections::{HashMap, VecDeque};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// 一个实例
#[derive(Debug)]
pub struct Instance {
    /// 整个进程里不重样，别的进程按它找（[`Home`]）
    number: u64,
    state: Mutex<State>,
    /// [`State::phase`] 的样子，读写时不用锁就看得到
    phase: AtomicU32,
    shape: Shape,
    group: Arc<Group>,
    board: Weak<Board>,
    /// 建它的那一端在这个进程里关了，别的进程还拿着
    left: AtomicBool,
}

#[derive(Debug)]
struct State {
    phase: Phase,
    /// 本地建实例的一端。只在连着、且它还没离开时借用，换号和收尾都要拿着这把锁。
    server_fd: Option<RawFd>,
    /// pipewait.c 的 nowait_reader：本地建的还要看到它的读队，不能让实例留住这头。
    server: Weak<End>,
    /// 连着的那一端，在这个进程里的话
    client: Weak<End>,
    /// 连着的是哪个进程（Windows 的进程号）
    client_id: u32,
    /// 断开过几次
    turn: u64,
    /// 等人来连的
    waiting: Vec<Who>,
}

/// 实例在哪：Mac 的进程号、第几个实例，和交过去的时候断开过几次（又断开过的，交过去的那个 fd 就不是它的了）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Home {
    pub mac: u32,
    pub number: u64,
    pub turn: u64,
}

#[derive(Debug)]
enum Phase {
    /// 等人来连，另一头在这里
    Listening(OwnedFd),
    Connected,
    /// 断开了，还没再等：不让人连（PipeListen/async_already）
    Disconnected(OwnedFd),
    /// 别的进程断开了它，搬到那边名下了；建它的那一端这边还留着，自己再等才又有一个（[`Instance::renew`]）
    Away,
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
            Phase::Away => AWAY,
        }
    }
}

/// [`Phase::Away`] 的号
const AWAY: u32 = 4;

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
    /// 里面搬到别的进程去了的（[`Phase::Away`]）有几个
    away: AtomicU32,
    /// 让别的进程看得见
    _claim: Option<names::Claim>,
}

#[derive(Debug)]
struct Entry {
    group: Arc<Group>,
    instances: Vec<Weak<Instance>>,
    /// 建它的那一端只有别的进程还拿着的（[`Instance::leave`]）：没有人留着它们，留在这里
    left: Vec<Arc<Instance>>,
}

impl Entry {
    /// 样子、几个实例。搬走了的算在那边（Lent/count_cut_second、count_served_second）
    fn seen(&self) -> (Shape, u32) {
        let away = self.group.away.load(Ordering::Acquire);
        (self.group.shape, (self.instances.len() as u32).saturating_sub(away))
    }
}

/// 这个进程的管道，按名字（不分大小写）找
#[derive(Debug, Default)]
struct Board {
    entries: Mutex<HashMap<Vec<u16>, Entry>>,
    /// 从别的进程搬过来过几个实例（[`Board::adopt`]），拿着 `entries` 时改
    moved: AtomicU64,
    /// 收掉的里面，有人连上了、建它的那一端别的进程还拿着的（[`Instance::part`]）
    parted: Mutex<VecDeque<Parted>>,
}

/// 实例收了，拿着建它的那一端的进程还会来问连着的是谁：第几个实例、断开过几次、是哪个进程（Windows 的进程号）
#[derive(Debug)]
struct Parted {
    number: u64,
    turn: u64,
    client: u32,
}

/// 只记最近这么多个：那边还问不问、还在不在，这边不知道
const PARTED: usize = 512;

impl Board {
    /// 收掉 `key` 名下留着、别的进程也不拿着了的实例。看这个名字以前都先扫一遍；没有人再看的，另一头没了的时候引擎来说
    /// （[`Instance::leave`]），连着的客户端关的时候也扫（[`Instance::tidy`]）：名字不重样的不会越攒越多
    fn sweep(&self, key: &[u16]) {
        let gone: Vec<Arc<Instance>> = {
            let mut entries = lock(&self.entries);
            let Some(entry) = entries.get_mut(key).filter(|entry| !entry.left.is_empty()) else { return };
            let (held, gone) = std::mem::take(&mut entry.left).into_iter().partition(|instance| instance.is_held());
            entry.left = held;
            gone
        };
        gone.iter().for_each(|instance| instance.part());
    }

    /// 收掉了的那一个连着哪个进程（[`Parted`]），不记得的是 None
    fn parted(&self, home: Home) -> Option<u32> {
        let parted = lock(&self.parted);
        parted.iter().find(|one| (one.number, one.turn) == (home.number, home.turn)).map(|one| one.client)
    }
}

impl Board {
    /// 表里加一个实例，答它和这个名字头一回写的样子
    fn enlist(
        self: &Arc<Self>,
        entries: &mut HashMap<Vec<u16>, Entry>,
        key: Vec<u16>,
        name: Arc<[u16]>,
        shape: Shape,
        timeout: Duration,
        phase: Phase,
    ) -> (Arc<Instance>, Arc<[u16]>) {
        let entry = entries.entry(key.clone()).or_insert_with(|| {
            let claim = names::Table::shared().and_then(|table| table.claim(&key, std::process::id()));
            let (count, away) = (AtomicU32::new(0), AtomicU32::new(0));
            let group = Arc::new(Group { name, key, shape, timeout, count, away, _claim: claim });
            Entry { group, instances: Vec::new(), left: Vec::new() }
        });
        let instance = Arc::new(Instance {
            number: engine::next_number(),
            phase: AtomicU32::new(phase.number()),
            state: Mutex::new(State {
                phase,
                server_fd: None,
                server: Weak::new(),
                client: Weak::new(),
                client_id: 0,
                turn: 0,
                waiting: Vec::new(),
            }),
            shape,
            group: entry.group.clone(),
            board: Arc::downgrade(self),
            left: AtomicBool::new(false),
        });
        entry.group.count.fetch_add(1, Ordering::AcqRel);
        entry.instances.push(Arc::downgrade(&instance));
        (instance, entry.group.name.clone())
    }

    /// 别的进程交过来的建实例的那一端断开了：实例搬到这个进程名下，断开着，等它再等连接（Handed/serve_second）。
    /// 已经搬过来的就答它
    fn adopt<'a>(self: &Arc<Self>, end: &'a End, _: &Moving) -> Result<&'a Arc<Instance>, Status> {
        if let Some(instance) = end.instance() {
            return Ok(instance);
        }
        let (mine, other) = pair(end.shape()).map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
        let name = end.given_name();
        let key = key(&name);
        self.sweep(&key);
        let mut entries = lock(&self.entries);
        self.moved.fetch_add(1, Ordering::AcqRel);
        let (instance, _) =
            self.enlist(&mut entries, key, name, *end.shape(), DEFAULT_WAIT, Phase::Disconnected(other));
        drop(entries);
        end.settle(instance, mine.as_raw_fd())
    }

    /// 建它的进程没了、不管它了的：没有对面的就在这里重新做一个（Handed/wait_orphan），断开着、等它再等连接。
    /// 有人连着的答 C00000B2；连过又走了的答 C00000B1，要先断开。
    /// `maker` 是建它的那个进程（Mac 进程号），刚才连不上：还在的是正在退，先不让人连、过一会儿才关到实例的另一头，
    /// 这时那一头还开着不等于有人连着（Handed/crowded_after），等到关了、它没了再说，最多等 [`EXITING`]
    fn bring_home<'a>(self: &Arc<Self>, end: &'a End, maker: Option<u32>) -> Result<&'a Arc<Instance>, Status> {
        let start = Instant::now();
        loop {
            {
                let moving = end.moving();
                if let Some(instance) = end.instance() {
                    return Ok(instance);
                }
                // 先看它在不在，再看另一头：没了的，它的 fd 都关过了
                let settled = maker.is_none_or(names::is_gone) || start.elapsed() > EXITING;
                match end.look() {
                    // 交过来的时候就有人连着的，和走以前留了话的
                    (readable, true) if end.other() != 0 || readable > 0 => return Err(Status::PIPE_CLOSING),
                    (_, true) => return self.adopt(end, &moving),
                    (_, false) if settled => return Err(Status::PIPE_CONNECTED),
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// `who` 托实例所在的进程等着，隔着 `line`：记在那一端上，那边有话、断开了引擎来说（[`Far`]）。
    /// 问那边的时候这一端断开了的不等了，答为什么；那个进程没了、先托出去的那个已经把实例搬过来了的，跟着它在这边等（Lent/pair_open）
    fn entrust(self: &Arc<Self>, end: &Arc<End>, who: Who, line: UnixStream) -> Result<(), Status> {
        let _moving = end.moving();
        if end.connected() == Err(Status::PIPE_DISCONNECTED) {
            return Err(Status::PIPE_DISCONNECTED);
        }
        if let Some(instance) = end.instance() {
            instance.ask(false)?.waiting.push(who);
            return Ok(());
        }
        let (end_, board) = (Arc::downgrade(end), Arc::downgrade(self));
        let far = Arc::new(Far { number: engine::next_number(), line, end: end_, board });
        let weak: Weak<Far> = Arc::downgrade(&far);
        let place = engine::Place { id: far.number, fd: far.line.as_raw_fd() };
        end.listen_far(who, far);
        engine::watch(place, weak, end::READ);
        Ok(())
    }

    /// 托出去等的，那个进程没了：在这边接着等。没听到等到了就一定没有人连上（[`Came`]：来连的拿全了才算、就由它说），
    /// 不用看另一头关没关：进程退出时 fd 从大号往小号关，这条连接常常先断（Handed/crowded_before）。
    /// 搬好以前请求一直留在 `far` 里，拿着实例的锁一步挪过去：撤的先看那边、再看这边（[`End::cancel`]），总有一边看得到
    fn listen_here(self: &Arc<Self>, end: &End, far: &Far) {
        let moving = end.moving();
        // 撤了、断开了、关了
        if !end.is_entrusted(far) {
            return;
        }
        let asked = self.adopt(end, &moving).and_then(|instance| instance.ask(false));
        let Some(who) = end.heard(far) else { return };
        match asked {
            Ok(mut state) => state.waiting.push(who),
            // 同一端上托出去的另一个先搬过来，已经有人连上了
            Err(Status::PIPE_CONNECTED) => who.finish((Status::SUCCESS, 0)),
            Err(status) => who.finish((status, 0)),
        }
    }
}

/// 一个进程从不让人连到 fd 都关了，最多等多久。只有它没人收尸、又真有人连着的才会等满
const EXITING: Duration = Duration::from_millis(500);

/// 建管道时说的默认等多久，交过来的没带着：用没说时的
const DEFAULT_WAIT: Duration = pipe::DEFAULT_WAIT;

/// 别的进程交过来的、建实例的那一端，实例还没搬过来：这边关掉以前名字一直在，只是连不上（C00000AC）。有人用完关了、
/// 这边还没断开的那一会儿，建它的进程已经不知道有它了，全靠这里（Handed/serve_second）
#[derive(Debug)]
struct Guest {
    key: Vec<u16>,
    end: Weak<End>,
    /// 让别的进程看得见
    _claim: Option<names::Claim>,
}

static GUESTS: Mutex<Vec<Guest>> = Mutex::new(Vec::new());

/// 关了的、实例搬过来了的不算
fn guests() -> MutexGuard<'static, Vec<Guest>> {
    let mut guests = lock(&GUESTS);
    guests.retain(|guest| guest.end.upgrade().is_some_and(|end| end.instance().is_none()));
    guests
}

/// 交过来的有没有叫 `key` 的：它的样子
fn guest(key: &[u16]) -> Option<Shape> {
    guests().iter().find(|guest| guest.key == key).and_then(|guest| Some(*guest.end.upgrade()?.shape()))
}

/// 交过来的那一端关了，或者实例搬过来了：名字不再替它占着
fn farewell(end: &End) {
    lock(&GUESTS).retain(|guest| !std::ptr::eq(guest.end.as_ptr(), end));
}

/// 收到了建实例的那一端
fn welcome(end: &Arc<End>) {
    let name = end.given_name();
    if name.is_empty() || is_nameless(&name) {
        return;
    }
    let key = key(&name);
    let claim = names::Table::shared().and_then(|table| table.claim(&key, std::process::id()));
    guests().push(Guest { key, end: Arc::downgrade(end), _claim: claim });
}

/// 一个名字在一个进程里有没有空的实例（[`Pipes::wait_here`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Vacancy {
    pub free: bool,
    /// 建管道时说的默认等多久。实例不在那个进程里的不知道
    pub default: Option<Duration>,
}

/// 在一个进程里一次最多等多久：醒来重新看还有哪些进程有这个名字；替别的进程等的，那边没了，这边的线程也不会一直等着
const SLICE: Duration = Duration::from_millis(500);
/// 实例分在几个进程里时，两圈之间最多歇多久
const LONGEST_REST: Duration = Duration::from_millis(16);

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
    /// 打开的那一端，连的实例在这里，但是建它的那一端只有别的进程拿着：断开、关了这边只看得到对面没了
    Kept(Weak<Instance>),
    /// 实例在别的进程里；是不是建它的那一端，是的话实例在哪
    Elsewhere(bool, Option<Home>),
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
        if matches!(phase, Phase::Away) {
            self.group.away.fetch_add(1, Ordering::AcqRel);
        }
        self.phase.store(phase.number(), Ordering::Release);
        let before = std::mem::replace(&mut state.phase, phase);
        if matches!(before, Phase::Away) {
            self.group.away.fetch_sub(1, Ordering::AcqRel);
        }
        before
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
    fn home(&self) -> Home {
        Home { mac: std::process::id(), number: self.number, turn: self.state().turn }
    }

    /// 要等人来连：在等人的话（断开着的变成在等）答锁着的样子，叫的人把自己放进 `waiting`。不用等的答为什么：已经连着的 C00000B2（535），
    /// 说好不等的 C00000B3（536，Pipes/nowait_connect）
    fn ask(&self, no_wait: bool) -> Result<MutexGuard<'_, State>, Status> {
        let mut state = self.state();
        match &state.phase {
            Phase::Connected => return Err(Status::PIPE_CONNECTED),
            Phase::Retired | Phase::Away => return Err(Status::PIPE_DISCONNECTED),
            Phase::Listening(_) => {}
            Phase::Disconnected(_) => {
                if let Phase::Disconnected(other) = self.turn_to(&mut state, Phase::Connected) {
                    self.turn_to(&mut state, Phase::Listening(other));
                    freed();
                }
            }
        }
        if no_wait {
            Err(Status::PIPE_LISTENING)
        } else {
            Ok(state)
        }
    }

    /// 等人来连（ConnectNamedPipe）。`end` 是建实例的那一端。连上又走了的答 C00000B1（232），别的见 [`Instance::ask`]；
    /// 等的时候被断开了答 C00000B0（PipeListen/disconnect_while_waiting）；同步等着的也撤得掉（Wait/connect_cancel_ex、_sync）
    pub fn listen(&self, end: &End, mut request: Request, sync: bool) -> Status {
        let mut state = match self.ask(end.mode().no_wait) {
            Ok(state) => state,
            Err(status) => return end.why_not(status),
        };
        if !sync {
            let status = request.wait();
            state.waiting.push(Who::Later(request));
            return status;
        }
        let sleeping = Sleeping::here((request.iosb, request.thread));
        state.waiting.push(Who::Here(sleeping.sleeper().clone()));
        drop(state);
        let (status, _) = sleeping.wait(|one| self.forget(&|who| who.is(one)));
        request.finish(status, 0)
    }

    /// 不等了。答还在不在：不在的刚被别人拿走
    fn forget(&self, which: &dyn Fn(&Who) -> bool) -> bool {
        let mut state = self.state();
        let before = state.waiting.len();
        state.waiting.retain(|who| !which(who));
        state.waiting.len() < before
    }

    /// 有人来连：在等的话，拿走另一头。答的号是断开过几次（[`Instance::met`]）。`by` 是哪个进程（Windows 的进程号）。
    /// 这个进程里等着的当场收场，别的进程等着的等来连的拿到了才说（[`Came`]）
    fn take(&self, by: u32) -> Option<(OwnedFd, u64, Came)> {
        let mut state = self.state();
        if !matches!(state.phase, Phase::Listening(_)) {
            return None;
        }
        let Phase::Listening(other) = self.turn_to(&mut state, Phase::Connected) else { return None };
        if self.left.load(Ordering::Acquire) {
            // 另一头归别人了，引擎不用再看着（[`Instance::leave`]）
            engine::unwatch(other.as_raw_fd(), end::READ);
            engine::forget(self.number);
        }
        state.client_id = by;
        let mut came = Came { lines: Vec::new(), by };
        for who in std::mem::take(&mut state.waiting) {
            match who {
                Who::Far(line) => came.lines.push(line),
                who => who.finish((Status::SUCCESS, 0)),
            }
        }
        Some((other, state.turn, came))
    }

    /// 连上来的那一端在这个进程里。中间已经又断开了的，它也断开
    fn met(&self, client: &Arc<End>, turn: u64) {
        let mut state = self.state();
        if state.turn == turn {
            state.client = Arc::downgrade(client);
            if let Some(server) = state.server.upgrade() {
                server.local_writer(client);
                client.local_writer(&server);
            }
        } else {
            client.cut_off();
        }
    }

    /// 断开（DisconnectNamedPipe）。`end` 是建实例的那一端。已经断开了答 C00000B0（Pipes/disconnect_again）。
    /// 先说断开了，再把两头挂着的收场、换上新的一头，一直拿着 `state`：中间没有人能再等、再连
    pub fn disconnect(&self, end: &End) -> Status {
        let Ok((mine, other)) = pair(&self.shape) else { return Status::INSUFFICIENT_RESOURCES };
        // 客户端那一端放在锁外面放手
        let _client;
        let mut state = self.state();
        if matches!(state.phase, Phase::Disconnected(_) | Phase::Retired | Phase::Away) {
            return Status::PIPE_DISCONNECTED;
        }
        _client = self.cut(&mut state, Phase::Disconnected(other));
        end.replace(mine.as_raw_fd()).err().unwrap_or(Status::SUCCESS)
    }

    /// 断开成 `phase`：等着的、连着的那一端在这个进程里的，都收场。答连着的那一端，放开锁再放手
    fn cut(&self, state: &mut State, phase: Phase) -> Option<Arc<End>> {
        self.turn_to(state, phase);
        state.turn += 1;
        state.client_id = 0;
        for who in std::mem::take(&mut state.waiting) {
            who.finish((Status::PIPE_DISCONNECTED, 0));
        }
        let client = std::mem::take(&mut state.client).upgrade();
        if let Some(client) = &client {
            client.cut_off();
        }
        client
    }

    /// 拿着建它的那一端的别的进程断开了它，交过去的时候这边断开过 `turn` 次（以后又断开过的不是一回事了）
    fn taken_away(&self, turn: u64) {
        let _client;
        let mut state = self.state();
        if state.turn == turn && !matches!(state.phase, Phase::Retired | Phase::Away) {
            _client = self.cut(&mut state, Phase::Away);
        }
    }

    /// 搬走了的（[`Phase::Away`]），这边自己又要用：换上新的一头，断开着，等它再等连接（Lent/both_again、takeover_open）
    fn renew(&self, end: &End, _: &Moving) -> Result<(), Status> {
        let (mine, other) = pair(&self.shape).map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
        let mut state = self.state();
        if matches!(state.phase, Phase::Away) {
            self.turn_to(&mut state, Phase::Disconnected(other));
            end.replace(mine.as_raw_fd())?;
        }
        Ok(())
    }

    /// 撤掉等连接的。`wanted` 看 IO_STATUS_BLOCK 和提出它的线程
    fn cancel(&self, wanted: &dyn Fn(u64, u64) -> bool) -> usize {
        self.end_waiting(&|who| who.is_wanted(wanted), CANCELLED)
    }

    /// 等连接的，`which` 说是的照 `status` 收场，答几个
    fn end_waiting(&self, which: &dyn Fn(&Who) -> bool, status: Status) -> usize {
        let mut state = self.state();
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut state.waiting).into_iter().partition(|who| which(who));
        state.waiting = kept;
        let count = gone.len();
        gone.into_iter().for_each(|who| who.finish((status, 0)));
        count
    }

    /// 建它的那一端在这个进程里关了，别的进程还拿着：等着人连的留在表里（Handed/idle_open），别的照关了算
    ///
    /// 引擎看着等着的那一头：那边也没了就收（Handed/idle_gone）。没有人再看这个名字的也收得掉，不会一直占着 fd 和名字
    fn leave(self: &Arc<Self>) {
        // 别的进程托这边等的还等着
        self.end_waiting(&|who| !matches!(who, Who::Far(_)), Status::PIPE_BROKEN);
        let kept = self.board.upgrade().is_some_and(|board| {
            let mut entries = lock(&board.entries);
            let entry = entries.get_mut(&self.group.key).filter(|entry| Arc::ptr_eq(&entry.group, &self.group));
            let state = self.state();
            let (Some(entry), Phase::Listening(other)) = (entry, &state.phase) else { return false };
            entry.left.push(self.clone());
            self.left.store(true, Ordering::Release);
            let weak: Weak<Self> = Arc::downgrade(self);
            engine::watch(engine::Place { id: self.number, fd: other.as_raw_fd() }, weak, end::READ);
            true
        });
        if !kept {
            self.part();
        }
    }

    /// 这个进程用不着它了，建它的那一端别的进程还拿着：收掉，有人连着的记下是谁（Lent/third_never_left、third_gone_late）
    fn part(&self) {
        {
            let state = self.state();
            if let Some(board) = self.board.upgrade().filter(|_| state.client_id != 0) {
                let mut parted = lock(&board.parted);
                if parted.len() == PARTED {
                    parted.pop_front();
                }
                parted.push_back(Parted { number: self.number, turn: state.turn, client: state.client_id });
            }
        }
        self.retire();
    }

    /// 客户端关 fd 前摘下它。旧连接关得晚的，不摘掉新连接。
    fn left_by(&self, client: &End) {
        let mut state = self.state();
        if std::ptr::eq(state.client.as_ptr(), client) {
            state.client = Weak::new();
        }
    }
    fn tidy(&self) {
        if let Some(board) = self.board.upgrade() {
            board.sweep(&self.group.key);
        }
    }

    /// 留着的还有没有用：建它的那一端还有进程拿着（都关了，另一头报 POLLHUP）。连上了的另一头在客户端手里，
    /// 客户端在这个进程里就看它的（Handed/idle_wait_busy），在别的进程里的看不到，当没有用了
    fn is_held(&self) -> bool {
        let state = self.state();
        let Phase::Listening(other) = &state.phase else {
            let client = state.client.upgrade();
            return matches!(state.phase, Phase::Connected) && client.is_some_and(|client| !client.look().1);
        };
        // events 是 0 的，macOS 连 POLLHUP 也不答：要问收那一边
        let mut poll = libc::pollfd { fd: other.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // 安全：一个自己的 pollfd，不等
        unsafe { libc::poll(&mut poll, 1, 0) };
        poll.revents & libc::POLLHUP == 0
    }

    /// 建它的那一端关了：名字里没有它了，等着的都收场。叫几次都行
    fn retire(&self) {
        {
            let mut state = self.state();
            if matches!(state.phase, Phase::Retired) {
                return;
            }
            self.turn_to(&mut state, Phase::Retired);
            if self.left.load(Ordering::Acquire) {
                engine::forget(self.number);
            }
            for who in std::mem::take(&mut state.waiting) {
                who.finish((Status::PIPE_BROKEN, 0));
            }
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

/// 有人连上了，托这边等着的别的进程还没说。放手就说，连着连上来的是哪个进程（那边的程序马上会问，Handed/wait_keep_who_0）
///
/// 来连的也在别的进程里的，这几条连接跟着另一头一起交给它，它拿全了就由它说（[`crate::peer`]）。这个进程随时会没：由这边说的话，
/// 说了、没交成，那边以为连上了，来连的却没连上；交成了、没来得及说，那边接着等，来连的写的都没人读。说两遍不要紧，那边只听头一遍
#[derive(Debug)]
pub struct Came {
    pub lines: Vec<Arc<UnixStream>>,
    pub by: u32,
}

impl Drop for Came {
    fn drop(&mut self) {
        self.lines.iter().for_each(|line| sleep::tell(line, Status::SUCCESS, self.by));
    }
}

/// 留下来的实例等着的那一头有动静（[`Instance::leave`]）：来了数据的还留着，那边没了的收掉
impl Watched for Instance {
    fn changed(self: Arc<Self>, _side: usize) {
        self.tidy();
    }
    fn timed_out(self: Arc<Self>, _number: u64) {}
}

/// 替别的进程排着（[`Pipes::listen_for`]），放手就不排了
#[derive(Debug)]
pub struct ForFar {
    instance: Weak<Instance>,
    line: Arc<UnixStream>,
}

impl Drop for ForFar {
    fn drop(&mut self) {
        if let Some(instance) = self.instance.upgrade() {
            instance.forget(&|who| who.is_line(&self.line));
        }
    }
}

/// 托实例所在的进程等人来连（[`Pipes::listen`]）：一条连接，那边等到了就说一声。谁在等记在那一端上（[`End::listen_far`]）
#[derive(Debug)]
struct Far {
    number: u64,
    line: UnixStream,
    end: Weak<End>,
    board: Weak<Board>,
}

impl Drop for Far {
    fn drop(&mut self) {
        engine::forget(self.number);
    }
}

impl Watched for Far {
    fn changed(self: Arc<Self>, _side: usize) {
        let (Some(end), Some(board)) = (self.end.upgrade(), self.board.upgrade()) else { return };
        match told(&self.line) {
            Some((status, client)) => {
                // 先记下是谁再收场：程序醒了马上会问
                if status == Status::SUCCESS {
                    end.met(client);
                }
                // 撤了的不在了
                if let Some(who) = end.heard(&self) {
                    who.finish((status, 0));
                }
            }
            // 那个进程没了，等的人接着在这边等
            None => board.listen_here(&end, &self),
        }
    }
    fn timed_out(self: Arc<Self>, _number: u64) {}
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

/// 给没有名字的管道起的名字：建的人、开另一头的人都不拿它问（照根建、照服务端的句柄开，piperoot.c 的 `nameless*`），不重样就行
pub fn nameless() -> Vec<u16> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let one = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("Win32.Pipes.nt.{:x}.{one:x}", std::process::id()).encode_utf16().collect()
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
        // 先问别的进程有几个，再数自己的。中间有实例从那边搬过来的话，同一个数了两遍，重来（Handed/second_while_moving）
        let (far, mut entries) = loop {
            let moved = self.board.moved.load(Ordering::Acquire);
            let far = table.map_or(Vec::new(), |table| table.owners(&key, std::process::id()));
            let far = far.into_iter().filter_map(|mac| crate::peer::pipe_look(mac, &key));
            let far = far.reduce(|(shape, a), (_, b)| (shape, a + b));
            self.board.sweep(&key);
            let entries = lock(&self.board.entries);
            if self.board.moved.load(Ordering::Acquire) == moved {
                break (far, entries);
            }
        };
        let near = entries.get(&key).map(Entry::seen);
        let near = near.or_else(|| guest(&key).map(|shape| (shape, 0)));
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
        let (instance, name) =
            self.board.enlist(&mut entries, key, name.into(), shape, call.timeout(), Phase::Listening(other));
        drop(entries);
        freed();
        let mode = if shape.message { call.mode() } else { Mode { message: false, ..call.mode() } };
        let end = End::new(mine.as_raw_fd(), name, shape, mode, Server::Here(instance.clone()));
        let server = Arc::downgrade(&end);
        let file = files::wrap_pipe_end(mine, open.keeps_position, end).map_err(|_| Status::NO_MEMORY)?;
        let mut state = instance.state();
        state.server_fd = Some(file.storage().raw());
        state.server = server;
        Ok((file, information))
    }

    /// 建实例的那一端断开（DisconnectNamedPipe）。实例在别的进程里的，断开以后就归这边了：再等、再连都在这边（Handed/serve_*）
    pub fn disconnect(&self, end: &End) -> Status {
        let mut moving = end.moving();
        let far = end.instance().is_none();
        if far {
            // 先断开再说，说的时候不拿锁：这中间别的线程要等连接，看到断开了，自己先搬
            end.hang_up();
            drop(moving);
            self.take_away(end);
            moving = end.moving();
        }
        // 同一端上托出去的，头一个已经搬过来、别的还没搬（Lent/pair_cut）
        end.stop_listening(&|_| true, Status::PIPE_DISCONNECTED);
        match end.instance() {
            Some(instance) => match instance.disconnect(end) {
                // 刚搬过来，就是断开着的
                Status::PIPE_DISCONNECTED if far => Status::SUCCESS,
                status => status,
            },
            None => self.board.adopt(end, &moving).err().unwrap_or(Status::SUCCESS),
        }
    }

    /// 实例要搬到这边来了，跟它现在所在的进程说一声，等它答应：答应了就不会再有人在那边连上断开了的
    fn take_away(&self, end: &End) {
        if let Some(home) = end.home() {
            crate::peer::pipe_cut(home, &key(&end.given_name()));
        }
    }

    /// 别的进程断开了这里的第 `home` 个实例（[`crate::peer`]）
    pub fn cut_for(&self, key: &[u16], home: Home) {
        if let Some(instance) = self.at_home(key, home) {
            instance.taken_away(home.turn);
        }
        lock(&self.board.parted).retain(|one| one.number != home.number);
    }

    /// 建实例的那一端等人来连（ConnectNamedPipe）。实例在这个进程里的见 [`Instance::listen`]；在别的进程里的去那边等：
    /// 还没人连就真的等着（Handed/wait_keep、wait_left，异步的 later_one），两个进程一起等的都等得到（later_two）。
    /// 交过来以后，那边（或者一起拿着它的第三个进程）断开过的，这边拿着的已经不是它的那一头：在这边另做一个（Lent/relay_two_keep）
    pub fn listen(&self, end: &Arc<End>, mut request: Request, sync: bool) -> Status {
        if end.instance().is_none() && end.connected().is_err() {
            // 交过来的时候就断开着
            self.take_away(end);
            if let Err(status) = self.board.adopt(end, &end.moving()) {
                return status;
            }
        }
        if let Some(instance) = end.instance() {
            if instance.phase.load(Ordering::Acquire) == AWAY {
                if let Err(status) = instance.renew(end, &end.moving()) {
                    return status;
                }
            }
            return instance.listen(end, request, sync);
        }
        let no_wait = end.mode().no_wait;
        let asked = end.home().and_then(|home| crate::peer::pipe_listen(home, &key(&end.given_name()), no_wait));
        let line = match asked {
            Some(((Status::PENDING, _), line)) => line,
            // 那个进程没了、正在退，或者那边已经不管它了
            None | Some(((Status::OBJECT_NAME_NOT_FOUND, _), _)) => {
                let maker = end.home().map(|home| home.mac).filter(|_| asked.is_none());
                return match self.board.bring_home(end, maker) {
                    Ok(instance) => instance.listen(end, request, sync),
                    Err(status) => status,
                };
            }
            Some(((Status::NOT_SUPPORTED, _), _)) => {
                let adopted = self.board.adopt(end, &end.moving());
                return adopted.map_or_else(|status| status, |instance| instance.listen(end, request, sync));
            }
            Some(((status, client), _)) => {
                if status == Status::PIPE_CONNECTED {
                    end.met(client);
                }
                return end.why_not(status);
            }
        };
        if !sync {
            let status = request.wait();
            let entrusted = self.board.entrust(end, Who::Later(request), line);
            return entrusted.map_or_else(|why| end.why_not(why), |()| status);
        }
        let sleeping = Sleeping::here((request.iosb, request.thread));
        if let Err(status) = self.board.entrust(end, Who::Here(sleeping.sleeper().clone()), line) {
            return end.why_not(status);
        }
        let (status, _) = sleeping.wait(|one| {
            end.stop_listening(&|who| who.is(one), CANCELLED) > 0
                || end.instance().is_some_and(|instance| instance.forget(&|who| who.is(one)))
        });
        request.finish(status, 0)
    }

    /// 对面是哪个进程（Windows 的进程号，0 是没有人连着）。建实例的那一端、实例在别的进程里、这边从没等过连接的，
    /// 不知道有没有人连上了：去问那个进程（Handed/never_keep_who_0、never_left_who_0）
    pub fn other(&self, end: &End) -> u32 {
        let known = end.other();
        match end.home().filter(|_| known == 0 && end.instance().is_none() && end.connected().is_ok()) {
            Some(home) => {
                let client = crate::peer::pipe_client(home, &key(&end.given_name()));
                // 没有的不记：这一会儿引擎可能刚记下
                if client != 0 {
                    end.met(client);
                }
                client
            }
            None => known,
        }
    }

    /// 别的进程拿着建它的那一端的，这里的第 `home` 个实例
    fn at_home(&self, key: &[u16], home: Home) -> Option<Arc<Instance>> {
        self.board.sweep(key);
        let mut held = Vec::new();
        {
            let entries = lock(&self.board.entries);
            held.extend(entries.get(key).into_iter().flat_map(|entry| &entry.instances).filter_map(Weak::upgrade));
        }
        held.into_iter().find(|instance| instance.number == home.number)
    }

    /// 别的进程问（[`crate::peer`]）：第 `home` 个实例连着哪个进程，没有就是 0
    pub fn client_for(&self, key: &[u16], home: Home) -> u32 {
        match self.at_home(key, home) {
            Some(instance) => {
                let state = instance.state();
                if state.turn == home.turn {
                    state.client_id
                } else {
                    0
                }
            }
            None => self.board.parted(home).unwrap_or(0),
        }
    }

    /// 别的进程要在这里的第 `home` 个实例上等人来连（[`crate::peer`]），隔着 `line`：先答一声等着（PENDING）还是不用等、为什么；
    /// 等到了再说一声。等着的答一个 [`ForFar`]
    pub fn listen_for(&self, key: &[u16], home: Home, no_wait: bool, line: &Arc<UnixStream>) -> Option<ForFar> {
        let instance = self.at_home(key, home);
        let asked = match &instance {
            None => Err(Status::OBJECT_NAME_NOT_FOUND),
            Some(instance) if instance.state().turn != home.turn => Err(Status::NOT_SUPPORTED),
            Some(instance) => instance.ask(no_wait).and_then(|mut state| {
                // 刚才那一下又断开过
                if state.turn != home.turn {
                    return Err(Status::NOT_SUPPORTED);
                }
                // 先答等着，再排进去：排进去以后随时会说等到了
                sleep::tell(line, Status::PENDING, 0);
                state.waiting.push(Who::Far(line.clone()));
                Ok(ForFar { instance: Arc::downgrade(instance), line: line.clone() })
            }),
        };
        let client = |status| match status {
            Status::PIPE_CONNECTED => (status, instance.map_or(0, |one| one.client_id())),
            // 收了；说断开了的，是刚才那一下收的（断开过的号对不上，走不到这里）
            Status::OBJECT_NAME_NOT_FOUND | Status::PIPE_DISCONNECTED => match self.board.parted(home) {
                Some(client) => (Status::PIPE_CONNECTED, client),
                None => (Status::OBJECT_NAME_NOT_FOUND, 0),
            },
            _ => (status, 0),
        };
        asked
            .map_err(|status| {
                let (status, client) = client(status);
                sleep::tell(line, status, client);
            })
            .ok()
    }

    /// 打开另一端（`NtOpenFile`、`NtCreateFile` 用管道的名字）：拿走一个还没人连的实例等着的那一头。
    /// 没有这个名字、实例都关了：C0000034（/open_missing、/open_after_close）；实例都有人连着了：C00000AC（/open_other_end_again）
    pub fn open(&self, name: &[u16], open: Open) -> Result<File<MacFile>, Status> {
        let key = key(name);
        let answer = match self.take(&key, open.access, my_id()) {
            Ok((instance, fd, turn, _came)) => {
                let (name, shape, weak) = (instance.group.name.clone(), instance.shape, Arc::downgrade(&instance));
                let left = instance.left.load(Ordering::Acquire);
                let whose = if left { Server::Kept(weak) } else { Server::ThereOf(weak) };
                let end = End::new(fd.as_raw_fd(), name, shape, Mode::default(), whose);
                end.met(my_id());
                // 包成文件以后才让对端查这个 fd。若包装失败，没人会在关 fd 前叫 End::close。
                let file = files::wrap_pipe_end(fd, open.keeps_position, end.clone()).map_err(|_| Status::NO_MEMORY)?;
                instance.met(&end, turn);
                return Ok(file);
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
    fn take(&self, key: &[u16], access: u32, by: u32) -> Result<(Arc<Instance>, OwnedFd, u64, Came), Status> {
        // 先于锁放手的话，最后一个 Arc<Instance> 会在锁里收尾：放在锁外面（后声明的先放）
        let mut held = Vec::new();
        self.board.sweep(key);
        let entries = lock(&self.board.entries);
        let Some(entry) = entries.get(key) else {
            return Err(guest(key).map_or(Status::OBJECT_NAME_NOT_FOUND, |_| Status::PIPE_NOT_AVAILABLE));
        };
        pipe::other_end_allowed(entry.group.shape, access)?;
        for instance in &entry.instances {
            let Some(instance) = instance.upgrade() else { continue };
            if let Some((fd, turn, came)) = instance.take(by) {
                return Ok((instance, fd, turn, came));
            }
            held.push(instance);
        }
        // 实例都有人连着了，连过又走了的也算（/open_after_writer_left）；断开了还没再等的也连不上
        Err(Status::PIPE_NOT_AVAILABLE)
    }

    /// 别的进程来连（[`crate::peer`]）：答那一端要知道的、fd、等它拿到了要去说的
    pub fn open_for(&self, key: &[u16], access: u32, by: u32) -> Result<(Handed, OwnedFd, Came), Status> {
        let (instance, fd, _, came) = self.take(key, access, by)?;
        let handed = Handed {
            server: false,
            name: instance.group.name.to_vec(),
            shape: instance.shape,
            mode: Mode::default(),
            left: None,
            cut: false,
            other: my_id(),
            home: None,
        };
        // 留下来的实例，两头都不在这个进程里了：没有它的事了
        instance.tidy();
        Ok((handed, fd, came))
    }

    /// 这个名字在这个进程里的样子、几个实例
    pub fn look(&self, key: &[u16]) -> Option<(Shape, u32)> {
        self.board.sweep(key);
        let here = lock(&self.board.entries).get(key).map(Entry::seen);
        // 交过来的，实例算在建它的进程里
        here.or_else(|| guest(key).map(|shape| (shape, 0)))
    }

    /// 等有空的实例（WaitNamedPipe，[MS-FSCC]「FSCTL_PIPE_WAIT Request」）：有了答成功，等够了 C00000B5（Pipes/wait_busy 121），
    /// 没有这个名字 C0000034（wait_missing 2）。`timeout` 不给是用建管道时说的那个；很久的当一直等
    pub fn wait(&self, name: &[u16], timeout: Option<Duration>) -> Status {
        let key = key(name);
        let me = std::process::id();
        let others = || names::Table::shared().map_or(Vec::new(), |table| table.owners(&key, me));
        self.wait_among(&key, timeout, others, |mac, most| crate::peer::pipe_wait(mac, &key, most))
    }

    /// 同名的实例可以分在几个进程里（各建各的，或者搬去了拿着建实例那一端的子进程），空的在哪个里都算（Handed/slow_*、twin_*、
    /// asker_*），所以每次都问一圈。`others` 是别的哪些进程有这个名字，`ask` 去问一个（见 [`Pipes::wait_here`]）
    fn wait_among(
        &self,
        key: &[u16],
        timeout: Option<Duration>,
        others: impl Fn() -> Vec<u32>,
        ask: impl Fn(u32, Option<Duration>) -> Option<Vacancy>,
    ) -> Status {
        const AT_ONCE: Option<Duration> = Some(Duration::ZERO);
        // 多半一来就有空的：没有才看表
        let mut start = None;
        let (mut default, mut rest) = (None, Duration::from_millis(1));
        // 上一圈说没有这个名字的：进程没了，表里它那一项还在（[`names`]）
        let mut without = Vec::new();
        loop {
            let here = self.wait_here(key, AT_ONCE);
            if here.is_some_and(|here| here.free) {
                return Status::SUCCESS;
            }
            let start = *start.get_or_insert_with(Instant::now);
            let others = others();
            // 只有别的一个进程有它：就睡在它那里，有了空的马上知道。它一次最多等一片，回来再看别的进程有没有新建的，
            // 说没有的也再问一声
            let alone = here.is_none() && others.iter().filter(|mac| !without.contains(*mac)).count() == 1;
            let whole = timeout.or(default);
            let most = if alone { whole.map(|whole| whole.saturating_sub(start.elapsed())) } else { AT_ONCE };
            let mut there = 0;
            let before = std::mem::take(&mut without);
            for mac in others {
                let Some(seen) = ask(mac, if before.contains(&mac) { AT_ONCE } else { most }) else {
                    without.push(mac);
                    continue;
                };
                if seen.free {
                    return Status::SUCCESS;
                }
                there += 1;
                default = default.or(seen.default);
            }
            if here.is_none() && there == 0 {
                return Status::OBJECT_NAME_NOT_FOUND;
            }
            default = here.and_then(|here| here.default).or(default);
            let left = timeout.or(default).unwrap_or(DEFAULT_WAIT).saturating_sub(start.elapsed());
            if left.is_zero() {
                return Status::IO_TIMEOUT;
            }
            if alone {
                continue;
            }
            // 只有这个进程有它的睡到有空的；分在几个进程里的歇一会儿再问一圈，越歇越长，一直等的也不费什么
            let nap = if there == 0 { left } else { left.min(rest) };
            rest = (rest * 2).min(LONGEST_REST);
            if here.is_none() {
                std::thread::sleep(nap);
            } else if self.wait_here(key, Some(nap)).is_some_and(|here| here.free) {
                return Status::SUCCESS;
            }
        }
    }

    /// 同 [`Pipes::wait`]，只看这个进程的，没有这个名字答 None。最多等 `most`（不给是用建管道时说的那个），一次也不超过 [`SLICE`]
    pub(crate) fn wait_here(&self, key: &[u16], most: Option<Duration>) -> Option<Vacancy> {
        let mut start = None;
        loop {
            // 先记下号再看：看完以后才变的，号就不一样了，不会漏
            let seen = *lock(&FREED.0);
            self.board.sweep(key);
            let (free, default) = {
                let mut held = Vec::new();
                let entries = lock(&self.board.entries);
                let default = match entries.get(key) {
                    Some(entry) => {
                        held.extend(entry.instances.iter().filter_map(Weak::upgrade));
                        Some(entry.group.timeout)
                    }
                    // 交过来的，实例在建它的进程里，空的也在那边
                    None => guest(key).map(|_| None)?,
                };
                drop(entries);
                (held.iter().any(|instance| instance.connected() == Err(Status::PIPE_LISTENING)), default)
            };
            let vacancy = Vacancy { free, default };
            let most = most.or(default).unwrap_or(DEFAULT_WAIT).min(SLICE);
            if free || most.is_zero() {
                return Some(vacancy);
            }
            let left = most.saturating_sub(start.get_or_insert_with(Instant::now).elapsed());
            if left.is_zero() {
                return Some(vacancy);
            }
            let number = lock(&FREED.0);
            if *number == seen {
                let _ = FREED.1.wait_timeout(number, left);
            }
        }
    }
}

#[cfg(test)]
mod tests;
