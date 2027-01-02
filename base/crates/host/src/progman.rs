// SPDX-License-Identifier: MIT
//! 外壳：真 Windows 登录以后总有一个 explorer.exe，它开一扇铺满屏幕、在所有窗口下面的 Progman（文档「GetShellWindow」）。
//! 谁都不在前台时，GetForegroundWindow 答的是它；截屏、摆窗口的程序不看答没答就去问它的进程叫什么。
//!
//! 底座上桌面归 Mac，用不着真的跑一个 explorer.exe：窗口是一张算出来的牌（[`card`]），进程是进程单子里的一条、一个打得开的对象
//! （[`crate::peer::process`]）。给它发的消息没有人做，答 0。样子照 tools/nt-answers/progman.c（真 Windows Server 2025）。

use base_nt::desk::Card;
use base_nt::metrics::Rect;
use base_nt::process::{id_from_mac, Listed, ListedThread, Times};
use base_nt::token::Token;
use base_nt::Status;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// 当它的 Mac 进程号用：开机时系统自己用掉的，进程号数到头以后从 100 再来，不会轮到底座的进程
pub(crate) const MAC: u32 = 22;
/// nofront.c 的 desktop：桌面窗口由系统的客户服务器运行时子系统持有，和外壳分开。
/// 号码由底座分配，和外壳一样避开真正的进程、线程。
pub(crate) const DESKTOP_MAC: u32 = 24;
pub(crate) const DESKTOP_THREAD: u32 = 0x64;
pub(crate) const DESKTOP_IMAGE: &str = r"C:\Windows\System32\csrss.exe";

#[cfg(target_arch = "x86_64")]
pub(crate) fn system(mac: u32) -> bool {
    matches!(mac, MAC | DESKTOP_MAC)
}

pub(crate) fn desktop() -> Listed {
    let name = DESKTOP_IMAGE.rsplit('\\').next().unwrap_or_default().encode_utf16().collect();
    made(id_from_mac(DESKTOP_MAC), 0, name, DESKTOP_THREAD, 13)
}

/// 它们的次序号：照开始的时间来，再照号错开
pub(crate) fn nth(id: u32) -> u64 {
    crate::calls::sequence(times().created) + u64::from(id)
}

/// 单子里这两个的样子：开机时开始的，一条线程，等着
fn made(id: u32, parent: u32, name: Vec<u16>, thread: u32, priority: u32) -> Listed {
    let created = times().created;
    let figures = base_nt::process::Figures { created, sequence: nth(id), priority, ..Default::default() };
    let base = priority as i32;
    let thread = ListedThread { id: thread.into(), created, priority: base, base, ..Default::default() };
    Listed { id, parent, name, threads: vec![thread], figures }
}

/// 它的线程号，在发给线程的（从 0x80000 起）以外
pub(crate) const THREAD: u32 = 0x5c;
/// 开它的（userinit.exe）早走了：有这个号、没有这个进程
pub(crate) const PARENT: u32 = 0x54;
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) const IMAGE: &str = r"C:\Windows\explorer.exe";
pub(crate) const CLASS: &str = "Progman";
pub(crate) const TITLE: &str = "Program Manager";

/// WS_POPUP、WS_VISIBLE、WS_CLIPSIBLINGS、WS_CLIPCHILDREN
const STYLE: u32 = 0x9600_0000;
/// WS_EX_TOOLWINDOW、WS_EX_NOREDIRECTIONBITMAP
const EX_STYLE: u32 = 0x20_0080;

/// 程序看到的进程号
pub(crate) fn process() -> u32 {
    id_from_mac(MAC)
}

/// 它盖着的地方：整个虚拟屏幕。问一遍 Mac 有哪些显示器要一百多微秒，而每次顺着次序走到最下面都要这张牌，所以记一会儿
/// （真 Windows 上也是 explorer 收到 WM_DISPLAYCHANGE 才去改它的大小，比显示器晚一点）
fn area() -> Rect {
    static LAST: Mutex<Option<(Instant, Rect)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    match *last {
        Some((at, all)) if at.elapsed() < Duration::from_millis(100) => all,
        _ => last.insert((Instant::now(), crate::display::screen().all)).1,
    }
}

pub(crate) fn card() -> Card {
    let all = area();
    Card {
        scale: base_nt::metrics::process_scale(),
        hwnd: base_nt::window::SHELL,
        thread: THREAD,
        style: STYLE,
        ex_style: EX_STYLE,
        window: all,
        client: all,
        desktop: base_nt::winstation::INPUT_DESKTOP,
        last_popup: base_nt::window::SHELL,
        ..Card::default()
    }
}

/// 它的任务栏占着哪（[`base_nt::appbar::taskbar`]），这个进程的单位
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn taskbar() -> Rect {
    let (map, scale) = (crate::display::layout(), base_nt::metrics::process_scale());
    base_nt::appbar::taskbar(map.at(scale)[0].area, map.inside(map.free[0], 0, scale)).1
}

/// 进程单子里它那一条
pub(crate) fn listed() -> Listed {
    let name = "explorer.exe".encode_utf16().collect();
    made(process(), PARENT, name, THREAD, 8)
}

/// 用户登录时的令牌：谁也没换过的那一个
static TOKEN: OnceLock<Arc<Token>> = OnceLock::new();

#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn keep_token(token: &Arc<Token>) {
    let _ = TOKEN.set(Arc::clone(token));
}

#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn token() -> Result<Token, Status> {
    TOKEN.get().and_then(|token| Token::decode(&token.encode())).ok_or(Status::UNSUCCESSFUL)
}

/// 开机时开始的
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn times() -> Times {
    static STARTED: OnceLock<u64> = OnceLock::new();
    let created = *STARTED.get_or_init(|| crate::times::started(1).unwrap_or(1));
    Times { created, ..Times::default() }
}
