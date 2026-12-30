// SPDX-License-Identifier: LGPL-2.1-or-later
//! 看不见的控制台：CREATE_NO_WINDOW 开的，和没有终端时从 Mac 跑的。文档「Process Creation Flags」「Creation of a Console」：
//! 没有窗口，标题、代码页、进程名单、屏幕缓冲区都在，子孙接的是同一个（conquiet.c、conless.c）。
//!
//! 后台小程序多半一句也不问它，所以用到才建：开程序时只在 ConsoleHandle 里放这张条子，标准句柄和照名字开的留着弱引用。
//! 头一回问它才有屏幕，就在这个进程里答。要交给子孙、有人要等按键，才有服务线程，别的进程走的是有窗口的那条路，
//! 只是 HWND 是 0。FreeConsole 关掉 ConsoleHandle，条子没了，旧句柄都不认。
use super::*;
use base_nt::start::Startup;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex, PoisonError, Weak,
    },
};

pub(crate) struct Quiet {
    screen: OnceLock<Shared>,
    /// 接出去以后才有：服务线程，和自己登记在名单上的那一份
    session: Mutex<Option<Arc<window::Session>>>,
    seed: Seed,
}

pub(super) type Shared = Arc<Mutex<service::Screen>>;

type Pages = Box<dyn Fn() -> Option<(PathBuf, u32)> + Send + Sync>;

/// 建屏幕要知道的
pub(crate) struct Seed {
    pub start: Startup,
    /// 放代码页表的文件夹，和一开始用哪一页。建的时候才问
    pub pages: Pages,
    /// 从 Mac 跑的第一个程序：开它的那个也占着控制台，和从 cmd 里跑一样是两个。
    /// 只答自己一个的话，按「是不是双击开的」决定要不要停下等按键的程序会停住
    pub above: Option<u32>,
    /// 把程序的内存都还给 Mac：只在分出去接着管的那个进程里叫
    pub abandon: Arc<dyn Fn() + Send + Sync>,
}

impl std::fmt::Debug for Quiet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Quiet")
    }
}

static HERE: Mutex<Weak<Quiet>> = Mutex::new(Weak::new());
/// 服务线程在这个进程里时，跟它说「要走了」的那一头
static HOST: OnceLock<UnixStream> = OnceLock::new();
/// 这一头给过几个进程，连自己。登记过的没这么多，就还有刚开出来、没来得及登记的
static HANDED: AtomicU32 = AtomicU32::new(1);

/// 这个程序该有一个看不见的控制台：放一张条子。接着别人的、有终端的不用
pub(crate) fn promise(start: console::Start, seed: impl FnOnce() -> Seed) -> Option<Arc<Quiet>> {
    let wanted = match start {
        console::Start::None => false,
        console::Start::Hidden => true,
        console::Start::Terminal => !tty::paired(),
    };
    if !wanted || attached() {
        return None;
    }
    let quiet = Arc::new(Quiet { screen: OnceLock::new(), session: Mutex::new(None), seed: seed() });
    *HERE.lock().unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(&quiet);
    Some(quiet)
}

/// 条子还在、没接出去过
pub(super) fn unshared() -> Option<Arc<Quiet>> {
    let quiet = HERE.lock().unwrap_or_else(PoisonError::into_inner).upgrade()?;
    let shared = quiet.session.lock().unwrap_or_else(PoisonError::into_inner).is_some();
    (!shared).then_some(quiet)
}

/// 照名字开的控制台该是它：没有终端，或者说了不要看见
pub(crate) fn stands_in() -> bool {
    HERE.lock().unwrap_or_else(PoisonError::into_inner).strong_count() != 0 && !beside_terminal()
}

/// 标准输入输出转走了，终端还在（`foo.exe | less`）：照名字开的是终端，这里只管标题、代码页这些
fn beside_terminal() -> bool {
    static TERMINAL: OnceLock<bool> = OnceLock::new();
    !crate::calls::HIDDEN_CONSOLE.load(Ordering::Relaxed)
        && *TERMINAL.get_or_init(|| std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty").is_ok())
}

/// 交给别的进程的那一头。旁边有终端的不交：子程序照样找得到终端，各有各的一份
pub(crate) fn line_to_share() -> Option<Arc<UnixStream>> {
    let here = HERE.lock().unwrap_or_else(PoisonError::into_inner).upgrade();
    match here {
        Some(quiet) => quiet.share(),
        None => window_line(),
    }
}

impl Quiet {
    pub(super) fn share(&self) -> Option<Arc<UnixStream>> {
        if beside_terminal() {
            return None;
        }
        let line = self.session().ok()?.line.clone();
        HANDED.fetch_add(1, Ordering::Relaxed);
        Some(line)
    }

    fn screen(&self) -> Result<&Shared, Status> {
        if let Some(screen) = self.screen.get() {
            return Ok(screen);
        }
        let Seed { start, pages, above, .. } = &self.seed;
        let (folder, oem) = pages().ok_or(Status::UNSUCCESSFUL)?;
        // 两条线程一起到的，后到的那一份不要
        Ok(self.screen.get_or_init(|| Arc::new(Mutex::new(service::quiet::new(folder, oem, start, *above)))))
    }

    pub(super) fn ask(&self, end: End, code: u32, room: usize, input: &[u8]) -> Result<Vec<u8>, Status> {
        let screen = self.screen()?;
        let answer = answer(screen, 0, end, code, room, input);
        // 接出去以后由登记的那条线来说有没有键
        if code == console::WRITE_INPUT || code == console::FLUSH {
            let shared = self.session.lock().unwrap_or_else(PoisonError::into_inner);
            if shared.is_none() {
                match screen.lock().unwrap_or_else(PoisonError::into_inner).has_input() {
                    true => ready().set(),
                    false => ready().reset(),
                };
            }
        }
        answer
    }

    pub(super) fn session(&self) -> Result<Arc<window::Session>, Status> {
        let mut made = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(session) = &*made {
            return Ok(session.clone());
        }
        let short = |_| Status::INSUFFICIENT_RESOURCES;
        let screen = self.screen()?;
        let (server, client) = UnixStream::pair().map_err(short)?;
        let (ours, theirs) = UnixStream::pair().map_err(short)?;
        let (served, abandon) = (screen.clone(), self.seed.abandon.clone());
        std::thread::Builder::new()
            .name("keainie-console-quiet".into())
            .spawn(move || {
                if let Err(error) = service::quiet::run(server, Some((theirs, abandon)), served, &HANDED) {
                    diagnostic!("底座：看不见的控制台断开：{error}");
                }
            })
            .map_err(short)?;
        let session = window::join(Arc::new(client), Some(screen.clone()))?;
        let _ = HOST.set(ours);
        *made = Some(session.clone());
        Ok(session)
    }
}

pub(super) fn answer(
    screen: &Shared,
    id: u32,
    end: End,
    code: u32,
    room: usize,
    input: &[u8],
) -> Result<Vec<u8>, Status> {
    let mut screen = screen.lock().unwrap_or_else(PoisonError::into_inner);
    let answer = screen.target(id, end, code, room, input);
    screen.deliver();
    answer
}

/// 进程要走了，或者马上要被开它的那个用 SIGKILL 结束：服务线程在这里的话，等它把还接着的人安顿好。
/// 可能在信号处理里，不一直等
pub(crate) fn leave() {
    let Some(mut host) = HOST.get() else { return };
    let _ = host.set_read_timeout(Some(std::time::Duration::from_secs(1)));
    if io::Write::write_all(&mut host, &[1]).is_ok() {
        let _ = host.read_exact(&mut [0]);
    }
}
