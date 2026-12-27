// SPDX-License-Identifier: LGPL-2.1-or-later
//! 线程的句柄交给别的进程（文档「DuplicateHandle」「Handle Inheritance」，真 Windows 的答案 tools/nt-answers/chromium/xthread.c）。
//!
//! 线程只在它自己的进程里跑；交到别处的是它的号，和一条等它结束的连接：线程结束（[`tell`]）、整个进程结束（[`super::report_exit`]）
//! 时在上面说一次退出码。被强行结束的来不及说，连接断了，照进程的退出码。

use super::*;
use base_nt::thread::{About, Thread};

/// 线程结束了：后面跟着退出码。进程结束说的是 [`Told::Over`]
const THREAD_OVER: u8 = 2;
/// 还在跑（或者结束了、问得到）：后面跟着它是什么样（[`About`]）
const THREAD_LOOK: u8 = 3;

/// 等着这个进程里哪条线程的连接，和它在 [`WATCHERS`] 里的那一格
struct Waiting {
    thread: u64,
    line: UnixStream,
    slot: &'static AtomicI32,
}
static WAITING: Mutex<Vec<Waiting>> = Mutex::new(Vec::new());

impl Waiting {
    fn close(self) {
        self.slot.store(0, Ordering::SeqCst);
        if LEAVING.load(Ordering::SeqCst) {
            std::mem::forget(self.line);
        }
    }
    /// 那边已经不等了
    fn is_given_up(&self) -> bool {
        // 那边不会说话：读得回来就是断开了
        let mut byte = 0u8;
        // 安全：不等，读到的放进自己的一个字节
        let read = unsafe { libc::recv(self.line.as_raw_fd(), (&raw mut byte).cast(), 1, libc::MSG_DONTWAIT) };
        read == 0
    }
}

/// 这个进程里号是 `thread` 的线程结束了：说给等着的每一个（[`base_nt::thread::tell_elsewhere`]）
pub(crate) fn tell(thread: u64, code: u32) {
    let over: Vec<Waiting> = lock(&WAITING).extract_if(.., |one| one.thread == thread).collect();
    for one in over {
        // 那边没了的写不进去，不管
        let _ = send(&one.line, &Body::default().byte(THREAD_OVER).number(code).0, None);
        one.close();
    }
}

/// 记下 `line` 在等 `thread`（这个进程的），先说 `first`。记的当口线程、整个进程结束了的，也说：先进格子再看进程结束了没有
/// （同 [`super::watch`]），退出的那边走过格子了的，这边一定看得到 [`EXIT`]。说「结束了」可能比 `first` 早，收的人两样都认
fn wait_for(thread: &Thread, line: UnixStream, first: Option<&Body>) {
    {
        let mut waiting = lock(&WAITING);
        // 顺手把不等了的去掉：线程一直开着、句柄来来去去的，连接不会越留越多
        waiting.extract_if(.., |one| one.is_given_up()).for_each(Waiting::close);
        let slot = WATCHERS.add(line.as_raw_fd());
        let one = Waiting { thread: thread.id(), line, slot };
        let still = match EXIT.load(Ordering::SeqCst) {
            0 => first.is_none_or(|first| send(&one.line, &first.0, None).is_ok()),
            code => {
                say_over(one.line.as_raw_fd(), (code - 1) as u32, base_nt::tuning::PROCESS.look());
                false
            }
        };
        if !still {
            return one.close();
        }
        waiting.push(one);
    }
    if let Some(code) = thread.watched_from_elsewhere() {
        tell(thread.id(), code);
    }
}

/// 别的进程来等这里的一条线程（[`WATCH_THREAD`]）
pub(super) fn answer(line: UnixStream, id: u64) {
    let Some(thread) = Thread::by_id_even_ended(id) else { return };
    let about = thread.about();
    let look = Body::default().byte(THREAD_LOOK).thread(&about);
    if about.over.is_none() {
        wait_for(&thread, line, Some(&look));
    } else {
        // 那边没了的写不进去，不管
        let _ = send(&line, &look.0, None);
    }
}

/// 交出去：它是什么样，没结束的再带一条等它结束的连接
pub(super) fn pack(thread: &Arc<Thread>) -> Result<(About, Option<UnixStream>), Status> {
    let about = thread.about();
    if about.over.is_some() {
        return Ok((about, None));
    }
    if about.process == base_nt::process::this_id() {
        let (here, there) = UnixStream::pair().map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
        wait_for(thread, here, None);
        return Ok((about, Some(there)));
    }
    // 别人的：替那边连上去。连不上的是正在结束，等退出码到了交最后的样子
    let since = Instant::now();
    loop {
        if thread.exit_code().is_some() {
            return Ok((thread.about(), None));
        }
        match ask(about.process, about.id) {
            Ok((Said::Look(now), line)) => return Ok((now, now.over.is_none().then_some(line))),
            // 问的当口它、它的进程结束了
            Ok((Said::Over(code), _)) => return Ok((About { over: Some(code), ..thread.about() }, None)),
            Err(_) if since.elapsed() > Duration::from_secs(2) => return Err(GONE),
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// 问一条线程，头一句答的
enum Said {
    Look(About),
    /// 正好结束了：退出码
    Over(u32),
}

fn ask(process: u32, id: u64) -> io::Result<(Said, UnixStream)> {
    let line = connect(base_nt::process::mac_from_id(process))?;
    send(&line, &Body::default().byte(WATCH_THREAD).wide(id).0, None)?;
    let said = receive(&line)?.and_then(|(body, _)| match body.split_first()? {
        (&THREAD_LOOK, look) => Fields(look).thread().map(Said::Look),
        _ => last_words(&body).map(Said::Over),
    });
    line.set_read_timeout(None)?;
    Ok((said.ok_or(io::ErrorKind::UnexpectedEof)?, line))
}

/// 还有人拿着的别的进程的线程：同一条线程交过来几次是同一个对象（文档「CompareObjectHandles」）
static KNOWN: Mutex<Vec<Weak<Thread>>> = Mutex::new(Vec::new());

/// 记下自己开的子进程的主线程：别人再把它交过来时认得
pub(crate) fn know(thread: &Arc<Thread>) {
    let mut known = lock(&KNOWN);
    known.retain(|one| one.strong_count() > 0);
    known.push(Arc::downgrade(thread));
}

/// 别的进程的线程里，这边还拿着的那条
pub(crate) fn held(id: u64) -> Option<Arc<Thread>> {
    lock(&KNOWN).iter().filter_map(Weak::upgrade).find(|one| one.id() == id)
}

/// 按号打开 `process` 里的一条线程（文档「OpenThread」）。那边没有、问的当口结束了的答 None
pub(crate) fn open(process: u32, id: u64) -> Option<Arc<Thread>> {
    match ask(process, id).ok()? {
        (Said::Look(about), line) => unpack(about, about.over.is_none().then_some(line)).ok(),
        (Said::Over(_), _) => None,
    }
}

/// 外壳的那条线程（[`crate::progman`]）：没有真的线程，一直在跑
pub(crate) fn progman() -> Option<Arc<Thread>> {
    let created = crate::progman::times().created;
    let (process, id) = (crate::progman::process(), crate::progman::THREAD.into());
    unpack(About { process, id, start: 0, teb: 0, created, over: None }, None).ok()
}

/// 对象没了：断开，等着的那条 Mac 线程就走了
struct Tie(Arc<UnixStream>);
impl Drop for Tie {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

/// 接过来
pub(super) fn unpack(about: About, line: Option<UnixStream>) -> Result<Arc<Thread>, Status> {
    if about.process == base_nt::process::this_id() {
        if let Some(own) = Thread::by_id_even_ended(about.id) {
            return Ok(own);
        }
    }
    let mut known = lock(&KNOWN);
    known.retain(|one| one.strong_count() > 0);
    let same = |one: &Arc<Thread>| one.process() == about.process && one.id() == about.id;
    if let Some(one) = known.iter().filter_map(Weak::upgrade).find(same) {
        return Ok(one);
    }
    let thread = match line {
        None => Arc::new(Thread::handed_over(about, Box::new(()))),
        Some(line) => {
            let line = Arc::new(line);
            let thread = Arc::new(Thread::handed_over(about, Box::new(Tie(Arc::clone(&line)))));
            let mine = Arc::downgrade(&thread);
            let wait = move || {
                let told = receive(&line).ok().flatten().and_then(|(body, _)| last_words(&body));
                // 句柄都关了的也走到这里：没人要知道了，不去问
                if mine.strong_count() == 0 {
                    return;
                }
                let code = told.unwrap_or_else(|| killed(base_nt::process::mac_from_id(about.process)));
                if let Some(thread) = mine.upgrade() {
                    thread.ended_elsewhere(code);
                }
            };
            let started = std::thread::Builder::new().name("keainie-watch".into()).spawn(wait);
            started.map_err(|_| Status::INSUFFICIENT_RESOURCES)?;
            thread
        }
    };
    known.push(Arc::downgrade(&thread));
    Ok(thread)
}

/// 等着的连接上来的那一句里的退出码
pub(super) fn last_words(body: &[u8]) -> Option<u32> {
    match body.first()? {
        &THREAD_OVER => Fields(&body[1..]).number(),
        _ => match Told::read(body)? {
            Told::Over(ended) => Some(ended.exit),
            Told::Running(_) => None,
        },
    }
}

/// 进程被强行结束了，线程的退出码是进程的。自己开的等一会儿就知道；别人的问不到，记 1（和 [`Other`] 一样）
fn killed(mac: u32) -> u32 {
    use base_nt::process::Process;
    let since = Instant::now();
    while let Some(process) = ours(mac) {
        if let Some(code) = process.exit_code() {
            return code;
        }
        if since.elapsed() > Duration::from_secs(5) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let open = lock(&OPEN).iter().rev().filter_map(Weak::upgrade).find(|other| other.mac == mac);
    open.and_then(|other| other.exit_code()).unwrap_or(1)
}
