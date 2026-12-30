// SPDX-License-Identifier: LGPL-2.1-or-later
//! 调试别的程序（文档「Debugging Events」；对象、一件件怎么交在 [`base_nt::debug`]，真答案 tools/nt-answers/twenty/dbg.c、dbg2.c）。
//!
//! 调试器的进程连到被调试的进程平常的那个套接字（[`crate::peer`]），说一声挂上，连接留着：那边出了事在上面说（[`What`]），
//! 这边说接着跑。连接断了就是没人调试了：照说好的跟着结束，或者放开接着跑。
//!
//! 被调试的一边出了事，先把自己的线程全停住（[`base_nt::thread::Thread::hold`]，程序看不见这个数），再说；调试器说接着跑才放。
//! 停着时调试器照平常的路读写它的内存、寄存器。几件事一起来的，各停一回，答一件放一回。
//! 没人调试时，每处只看一眼 [`is_on`]。

use crate::carried::{Body, Fields};
use crate::peer::{connect, process, receive, send, Owner};
use base_nt::context::SIZE;
use base_nt::debug::{Debug, Debuggee, Report, What, DBG_EXCEPTION_NOT_HANDLED};
use base_nt::exception::RECORD_SIZE;
use base_nt::process::Process as _;
use base_nt::thread::Thread;
use base_nt::Status;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// 连接上调试器说的：放开第几件、怎么答；对象没了跟不跟着结束；不调试了
const GO_ON: u8 = 1;
const KILL: u8 = 2;
const LEAVE: u8 = 3;

/// 被调试的说的，出了什么事
const EXCEPTION: u8 = 1;
const CREATE_THREAD: u8 = 2;
const CREATE_PROCESS: u8 = 3;
const EXIT_THREAD: u8 = 4;
const EXIT_PROCESS: u8 = 5;
const LOAD: u8 = 6;
const UNLOAD: u8 = 7;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn body_of(what: &What, thread: u64, ticket: u64) -> Body {
    let body = |kind| Body::default().byte(kind).wide(thread).wide(ticket);
    match what {
        What::Exception { record, first } => body(EXCEPTION).byte(u8::from(*first)).piece(&record[..]),
        What::CreateThread { start } => body(CREATE_THREAD).wide(*start),
        What::CreateProcess { file, base, start } => body(CREATE_PROCESS).wide(*base).wide(*start).text(file),
        What::ExitThread(code) => body(EXIT_THREAD).number(*code),
        What::ExitProcess(code) => body(EXIT_PROCESS).number(*code),
        What::LoadDll { file, base, name } => body(LOAD).wide(*base).wide(*name).text(file),
        What::UnloadDll(base) => body(UNLOAD).wide(*base),
    }
}

fn read(body: &[u8], process: u32) -> Option<Report> {
    let mut from = Fields(body);
    let (kind, thread, ticket) = (from.byte()?, from.wide()?, from.wide()?);
    let what = match kind {
        EXCEPTION => {
            let first = from.byte()? != 0;
            What::Exception { record: Box::new(from.piece()?.try_into().ok()?), first }
        }
        CREATE_THREAD => What::CreateThread { start: from.wide()? },
        CREATE_PROCESS => What::CreateProcess { base: from.wide()?, start: from.wide()?, file: from.text()? },
        EXIT_THREAD => What::ExitThread(from.number()?),
        EXIT_PROCESS => What::ExitProcess(from.number()?),
        LOAD => What::LoadDll { base: from.wide()?, name: from.wide()?, file: from.text()? },
        UNLOAD => What::UnloadDll(from.wide()?),
        _ => return None,
    };
    Some(Report { process, thread, ticket, what })
}

// ———— 被调试的一边。每处先看 [`is_on`] ————

/// 有人在调试这个进程
static ON: AtomicBool = AtomicBool::new(false);
static SESSION: Mutex<Option<Session>> = Mutex::new(None);
/// 说到第几件了。放开以后又挂上的接着数：停着的线程可能正被挂起、上一回的答案还没取走，从头数会拿新的盖掉它，
/// 两条线程等一个答案，有一条永远不醒（twenty/dbg5.c）
static LAST: AtomicU64 = AtomicU64::new(0);
/// 有人等着答的那几件，答了什么
static ANSWERS: Mutex<BTreeMap<u64, u32>> = Mutex::new(BTreeMap::new());
static ANSWERED: Condvar = Condvar::new();

struct Session {
    line: UnixStream,
    /// 还没放开的：那一件停住了哪些线程、有没有人等着答
    stopped: BTreeMap<u64, (Vec<Arc<Thread>>, bool)>,
    /// 挂上时已经说了的线程：还没开跑的，开跑时不再说
    known: Vec<u64>,
    /// 已经有的还没说：PEB 在哪、装着的映像
    later: Option<(u64, Images)>,
    over: bool,
}

type Images = Vec<(u64, Vec<u16>)>;

/// 一件事最多等别的线程停多久
const SETTLE: Duration = Duration::from_millis(20);

/// 调试器写进来的断点在哪（[`wrote`]）。信号处理里看，所以不用锁；满了从头盖
static BREAKS: [AtomicU64; 256] = [const { AtomicU64::new(0) }; 256];
static NEXT_BREAK: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    /// 这条线程上回停下以后从哪接着跑的：指令指针、栈顶
    static WENT_ON: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    /// 那时要它只走一步，还没报过走完了
    static STEPPING: Cell<bool> = const { Cell::new(false) };
}

/// 往这个进程的 `at` 写了 `bytes`（NtWriteVirtualMemory）。只写一个 CC 的是调试器下断点
pub(crate) fn wrote(at: u64, bytes: &[u8]) {
    if bytes == [0xcc] && !BREAKS.iter().any(|one| one.load(Ordering::Relaxed) == at) {
        BREAKS[NEXT_BREAK.fetch_add(1, Ordering::Relaxed) % BREAKS.len()].store(at, Ordering::Relaxed);
    }
}

/// 停过的线程从这里接着跑。`step`：带着单步标志
pub(crate) fn went_on(rip: u64, rsp: u64, step: bool) {
    WENT_ON.set((rip, rsp));
    STEPPING.set(step);
}
/// 单步报了，或者那条指令出了别的事
pub(crate) fn stepped() {
    STEPPING.set(false);
}

/// 叫它停的信号打断在这里：是不是刚过一个调试器的断点、那个断点却没报。叫停的信号正打在 int3 跟前时，Rosetta 有时把 SIGTRAP
/// 整个丢了，指令指针已经在它后面（[`crate::suspend::broke`]）；就这么接着跑，是从一条指令的中间跑起。调试时一处断点就叫停所有线程，
/// 几条线程撞同一处很容易碰上。刚走完一个字节的指令、停在它后面还没动过的不算
pub(crate) fn lost_break(rip: u64, rsp: u64) -> bool {
    BREAKS.iter().any(|one| one.load(Ordering::Relaxed) == rip.wrapping_sub(1))
        && WENT_ON.get() != (rip, rsp)
        // 安全：断点写进去过的地方，读得到
        && unsafe { *(rip.wrapping_sub(1) as *const u8) } == 0xcc
}
/// 同样丢了的单步：放行时只要它走一步，指令指针已经动过，却没报过。不补上，它带着单步标志再走一条才报（twenty/dbg4.c 的 `steps …`）。
/// 只答一回
pub(crate) fn lost_step(rip: u64) -> bool {
    WENT_ON.get().0 != rip && STEPPING.take()
}

/// 装好了，等父进程放行主线程
static WAITING: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// 停住这个进程的线程，说出了什么事。`asks` 是说的线程等着看怎么答（[`answer`]）；`here` 是它马上自己停下（正在信号里），不用叫。
/// 没人调试了答 None
fn tell(what: &What, thread: u64, asks: bool, here: bool) -> Option<u64> {
    tell_in(lock(&SESSION).as_mut()?, what, thread, asks, here)
}

fn tell_in(session: &mut Session, what: &What, thread: u64, asks: bool, here: bool) -> Option<u64> {
    introduce(session);
    if session.over {
        return None;
    }
    let me = crate::suspend::me().map(Thread::id);
    let mut held = Vec::new();
    for one in Thread::all() {
        // 答错的是已经结束的
        let Ok(fresh) = one.hold() else { continue };
        if fresh && !(here && me == Some(one.id())) {
            crate::suspend::stop(&one);
        }
        held.push(one);
    }
    // 都真停住了才说：调试器一知道就改程序的代码，还在跑的会从断点旁边溜过去（twenty/dbg4.c 的 `shared breakpoint`）。
    // 还没开跑的开跑以前自己会停；一直没动静的不为它一直等
    let until = Instant::now() + SETTLE;
    for one in held.iter().filter(|one| me != Some(one.id()) && one.host() != 0) {
        let _ = one.wait_stopped(until.saturating_duration_since(Instant::now()), || crate::suspend::stop(one));
    }
    let ticket = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    match what {
        // 线程号以后会给别的线程用
        What::ExitThread(_) => session.known.retain(|one| *one != thread),
        What::ExitProcess(_) => session.over = true,
        _ => {}
    }
    if send(&session.line, &body_of(what, thread, ticket).0, None).is_err() {
        held.iter().for_each(|one| one.release());
        return None;
    }
    session.stopped.insert(ticket, (held, asks));
    Some(ticket)
}

/// 等第 `ticket` 件的答法
fn answer(ticket: u64) -> u32 {
    let mut answers = lock(&ANSWERS);
    loop {
        if let Some(status) = answers.remove(&ticket) {
            return status;
        }
        answers = ANSWERED.wait(answers).unwrap_or_else(PoisonError::into_inner);
    }
}

fn let_go(ticket: u64, held: Vec<Arc<Thread>>, asks: bool, status: u32) {
    if asks {
        lock(&ANSWERS).insert(ticket, status);
        ANSWERED.notify_all();
    }
    held.iter().for_each(|one| one.release());
}

/// 这条线程出的异常先给调试器看：停在 `registers`，等它答。答怎么说的、换过的寄存器；没人调试是 None
pub(crate) fn exception(
    me: &Thread,
    registers: Box<[u8; SIZE]>,
    record: &[u8; RECORD_SIZE],
    first: bool,
) -> Option<(u32, Option<Box<[u8; SIZE]>>)> {
    let what = What::Exception { record: Box::new(*record), first };
    // 先说自己停在哪再去说事：别的线程也正说着事的，会等这一条停下
    me.stands_at(registers);
    let ticket = tell(&what, me.id(), true, true);
    let changed = me.stay();
    Some((answer(ticket?), changed))
}

/// 线程要开跑了（文档：在它跑程序的代码以前）
pub(crate) fn thread_starts(me: &Thread) {
    if !is_on() {
        return;
    }
    if let Some(session) = lock(&SESSION).as_mut() {
        introduce(session);
        if !session.known.contains(&me.id()) {
            tell_in(session, &What::CreateThread { start: me.start() }, me.id(), false, false);
        }
    }
}

/// 子进程装好了，这就等父进程放行主线程（`waiting`）；放行了。挂起着开的，头一件事到放行才说（dbg3.c 的 `suspended`）
pub(crate) fn main_waits(waiting: bool) {
    let mut session = lock(&SESSION);
    WAITING.store(waiting, Ordering::Relaxed);
    if let Some(session) = session.as_mut().filter(|_| !waiting) {
        introduce(session);
    }
}

/// 线程要结束了；最后一条的由 [`process_ends`] 说
pub(crate) fn thread_ends(me: &Thread, code: u32) {
    if is_on() && !Thread::last() {
        if let Some(ticket) = tell(&What::ExitThread(code), me.id(), true, false) {
            answer(ticket);
        }
    }
}

/// 进程要结束了：说了，等调试器答完才真的走
pub(crate) fn process_ends(code: u32) {
    if is_on() {
        let who = crate::suspend::me().map(Thread::id).or_else(|| Some(Thread::next_after(None)?.id())).unwrap_or(0);
        if let Some(ticket) = tell(&What::ExitProcess(code), who, true, false) {
            answer(ticket);
        }
    }
}

/// 哪一格放着正在装的 dll 的名字：装载器映射以前把名字放进 TEB 开头 `NT_TIB` 的 ArbitraryUserPointer（<winnt.h>，0x28），
/// 映射完放回去（补丁 0975）
fn name_cell(thread: &Thread) -> u64 {
    match thread.teb() {
        0 => 0,
        teb => teb + 0x28,
    }
}

/// 映像装上了、卸掉了
pub(crate) fn loaded(base: u64, file: Vec<u16>) {
    let (who, name) = crate::suspend::me().map_or((0, 0), |me| (me.id(), name_cell(me)));
    tell(&What::LoadDll { base, file, name }, who, false, false);
}
pub(crate) fn unloaded(base: u64) {
    let who = crate::suspend::me().map_or(0, Thread::id);
    tell(&What::UnloadDll(base), who, false, false);
}

/// 文档「PEB」：BeingDebugged 是第 2 个字节
fn being_debugged(peb: u64, on: bool) {
    // 安全：自己的 PEB，进程在它就在
    unsafe { ((peb + 2) as *mut u8).write_volatile(on.into()) };
}

/// 不调试了：停着的都放开，等着答的当没处理（dbg2.c 的 `leave while stopped`：程序自己的处理函数看到了那个断点）
fn end(peb: u64) {
    let session = {
        let mut session = lock(&SESSION);
        ON.store(false, Ordering::Relaxed);
        session.take()
    };
    BREAKS.iter().for_each(|one| one.store(0, Ordering::Relaxed));
    being_debugged(peb, false);
    let _ = base_nt::tuning::PROCESS.set_debug_flags(1);
    for (ticket, (held, asks)) in session.into_iter().flat_map(|session| session.stopped) {
        let_go(ticket, held, asks, DBG_EXCEPTION_NOT_HANDLED);
    }
}

/// 别的进程来调试这个进程：连接上的事都在这里做，到不调试了为止
pub(crate) fn serve(line: &UnixStream, mut from: Fields, owner: &impl Owner) {
    let (Some(kill), Some(inherit)) = (from.byte(), from.byte()) else { return };
    let mut kill = kill != 0;
    let peb = owner.peb();
    {
        // 一直占着，到已经有的都说完：同时来挂的只成一个，这时候刚开跑的线程排在「进程建好了」后面
        let mut session = lock(&SESSION);
        let copy = match line.try_clone() {
            // 32 位程序停下、交异常是另一套，还没做
            _ if base_nt::wow::is_on() => Err(Status::NOT_IMPLEMENTED),
            _ if session.is_some() => Err(Status::PORT_ALREADY_SET),
            copy => copy.map_err(|_| Status::INSUFFICIENT_RESOURCES),
        };
        let said = copy.as_ref().err().copied().unwrap_or(Status::SUCCESS);
        if let Ok(line) = copy {
            let later = Some((peb, owner.images()));
            *session = Some(Session { line, stopped: BTreeMap::new(), known: Vec::new(), later, over: false });
            // 先摆好再答：调试器一知道挂上了就往这里建中断用的线程，它看见没人调试会自己走掉
            being_debugged(peb, true);
            let _ = base_nt::tuning::PROCESS.set_debug_flags(inherit.into());
            ON.store(true, Ordering::Relaxed);
        }
        let sent = send(line, &Body::default().number(said.0).0, None);
        if said != Status::SUCCESS {
            return;
        }
        if sent.is_err() {
            drop(session);
            return end(peb);
        }
        let Some(session) = session.as_mut() else { return };
        if !WAITING.load(Ordering::Relaxed) {
            introduce(session);
        }
    }
    let _ = line.set_read_timeout(None);
    while let Ok(Some((body, _))) = receive(line) {
        let mut from = Fields(&body);
        match from.byte() {
            Some(GO_ON) => {
                let (Some(ticket), Some(status)) = (from.wide(), from.number()) else { break };
                let stopped = lock(&SESSION).as_mut().and_then(|session| session.stopped.remove(&ticket));
                if let Some((held, asks)) = stopped {
                    let_go(ticket, held, asks, status);
                }
            }
            Some(KILL) => kill = from.byte() != Some(0),
            Some(LEAVE) => {
                kill = false;
                break;
            }
            _ => break,
        }
    }
    // 说过结束了的不算调试器没了：它答完就断开，这个进程正照自己的退出码走，不抢（twenty/dbg5.c）
    if kill && !lock(&SESSION).as_ref().is_some_and(|session| session.over) {
        ON.store(false, Ordering::Relaxed);
        crate::run::exit_now(Status::DEBUGGER_INACTIVE.0);
    }
    end(peb);
    let _ = line.shutdown(Shutdown::Both);
}

/// 先把已经有的说一遍，只说一回：进程和主线程、别的线程、装着的映像（文档「Debugging Events」；dbg2.c 的 `attach`）
fn introduce(session: &mut Session) {
    let Some((peb, images)) = session.later.take() else { return };
    // 安全：自己的 PEB；文档「PEB」没写，Wine 的 include/winternl.h 说 0x10 是 ImageBaseAddress
    let exe = unsafe { ((peb + 0x10) as *const u64).read() };
    let file_at =
        |base: u64| images.iter().find(|(at, _)| *at == base).map(|(_, file)| file.clone()).unwrap_or_default();
    let threads = Thread::all();
    let Some(main) = threads.first() else { return };
    session.known = threads.iter().map(|one| one.id()).collect();
    let mut tell = |what: &What, thread: u64| {
        tell_in(session, what, thread, false, false);
    };
    tell(&What::CreateProcess { file: file_at(exe), base: exe, start: main.start() }, main.id());
    for one in &threads[1..] {
        tell(&What::CreateThread { start: one.start() }, one.id());
    }
    for (base, file) in images.iter().filter(|(base, _)| *base != exe) {
        tell(&What::LoadDll { base: *base, file: file.clone(), name: name_cell(main) }, main.id());
    }
}

// ———— 调试器的一边 ————

/// 挂着的一个进程
struct There {
    line: UnixStream,
    gone: Arc<(Mutex<bool>, Condvar)>,
}

impl Debuggee for There {
    fn go_on(&self, ticket: u64, status: u32) {
        // 那边没了的写不进去，不管
        let _ = send(&self.line, &Body::default().byte(GO_ON).wide(ticket).number(status).0, None);
    }
    fn kill_on_close(&self, on: bool) {
        let _ = send(&self.line, &Body::default().byte(KILL).byte(on.into()).0, None);
    }
    /// 等那边放开了才回来：接着问它有没有人调试，要答没有
    fn leave(&self) {
        let _ = send(&self.line, &[LEAVE], None);
        let (gone, told) = &*self.gone;
        let _ = told.wait_timeout_while(lock(gone), Duration::from_secs(2), |gone| !*gone);
    }
}

impl Drop for There {
    fn drop(&mut self) {
        let _ = self.line.shutdown(Shutdown::Both);
    }
}

/// 把 Mac 进程 `mac`（程序看到的号是 `id`）挂到 `port` 上。`message` 是连接上头一个字节（[`crate::peer`]）
pub(crate) fn attach(mac: u32, id: u32, port: &Arc<Debug>, inherit: bool, message: u8) -> Result<(), Status> {
    let line = connect(mac).map_err(|_| Status::PROCESS_IS_TERMINATING)?;
    let ask = Body::default().byte(message).byte(port.kills().into()).byte(inherit.into());
    let said = send(&line, &ask.0, None).and_then(|()| receive(&line)).ok().flatten();
    match said.and_then(|(body, _)| Fields(&body).number()).map(Status) {
        Some(Status::SUCCESS) => {}
        Some(status) => return Err(status),
        None => return Err(Status::PROCESS_IS_TERMINATING),
    }
    let _ = line.set_read_timeout(None);
    let mine = line.try_clone().map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
    let gone = Arc::new((Mutex::new(false), Condvar::new()));
    port.attach(id, Arc::new(There { line: mine, gone: gone.clone() }));
    let port = Arc::downgrade(port);
    let listen = move || listen(&line, mac, id, &port, &gone);
    std::thread::Builder::new().name("keainie-debug".into()).spawn(listen).map_err(|_| Status::NO_MEMORY).map(drop)
}

/// 收那边说的，放进对象；那边没来得及说就没了的（被强行结束），替它说
fn listen(line: &UnixStream, mac: u32, id: u32, port: &Weak<Debug>, gone: &(Mutex<bool>, Condvar)) {
    let (mut over, mut last) = (false, 0);
    while let Ok(Some((body, _))) = receive(line) {
        let (Some(report), Some(port)) = (read(&body, id), port.upgrade()) else { break };
        over |= matches!(report.what, What::ExitProcess(_));
        last = report.thread;
        port.push(report);
    }
    *lock(&gone.0) = true;
    gone.1.notify_all();
    let Some(port) = port.upgrade().filter(|port| !over && port.has(id)) else { return };
    let until = Instant::now() + Duration::from_secs(5);
    let code = loop {
        match process(mac, None).map(|process| process.exit_code()) {
            Some(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(5)),
            Some(Some(code)) => break code,
            _ => break 0,
        }
    };
    port.push(Report { process: id, thread: last, ticket: 0, what: What::ExitProcess(code) });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 停在调试器的断点后一格、不是从那里放行的，是断点丢了；放行到那里的、断点撤了的、程序自己的 CC 都不是
    #[test]
    fn a_lost_break_is_told_from_standing_behind_one() {
        let mut code = [0xccu8, 0x90, 0xcc, 0x90];
        let at = &raw mut code as u64;
        wrote(at, &[0xcc]);
        wrote(at + 2, &[0xcc, 0x90]);
        assert!(lost_break(at + 1, 0x100));
        assert!(!lost_break(at, 0x100) && !lost_break(at + 3, 0x100));
        went_on(at + 1, 0x100, false);
        assert!(!lost_break(at + 1, 0x100), "刚从这里放行，还没动");
        assert!(lost_break(at + 1, 0x108), "走过一圈又来的");
        // 安全：自己的数组
        unsafe { (at as *mut u8).write_volatile(0x55) };
        assert!(!lost_break(at + 1, 0x108), "撤了");
    }

    /// 要走一步、动过了、没报过的才补，只补一回
    #[test]
    fn a_lost_step_is_told_once() {
        went_on(0x1000, 0x100, true);
        assert!(!lost_step(0x1000), "还没走");
        assert!(lost_step(0x1003) && !lost_step(0x1003));
        went_on(0x1000, 0x100, true);
        stepped();
        assert!(!lost_step(0x1003), "报过了");
        went_on(0x1000, 0x100, false);
        assert!(!lost_step(0x1003), "没要它单步");
    }
}
