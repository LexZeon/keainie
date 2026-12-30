// SPDX-License-Identifier: LGPL-2.1-or-later
//! 「舞台」（[`super`]）的一行命令给哪个进程做。
//!
//! 照 Mac 的样子：按键只到前面那个程序，鼠标只到光标下面那扇窗口的程序（按着键拖的时候一直是按下去的那个），别的程序一下也收不到。
//! 所以几个进程里只有一个读 `in`（带头的，锁着那个文件夹，`man 2 flock`），一行一行交给该做的那个，做完再下一行。各读各的，按键就一个
//! 进程送一份：几个进程合用一张桌面，全送到前台那扇窗口里，字打成两份、搅在一起。
//!
//! 头一个进程开门就带头。它没了，内核放开锁，别的进程接着带，做到了哪一行看 `done`，鼠标在哪、按在谁那里看 `mouse`。
//!
//! 带头的等该做的那个做完、别的都答过，才做下一行：先后不会乱。所以有一个给人停住了（SIGSTOP），后面的都等着它，过几秒在标准错误里
//! 说是哪个；带头的自己停住了，没有人说得出，它接着跑以后照样补做。

use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::Duration;

use super::super::*;
use super::{give, on, Commands};
use crate::mac_input::{deliver, MacInput};
use base_nt::remote::{Argument, Kind, Parcel, Piece};
use base_nt::window::WS_VISIBLE;

/// 交给别的进程的一行：不是真有的系统调用，程序按号叫不到
pub(in crate::calls) const NAME: &str = "KeainieStageLine";
/// 做哪一份（[`Part`]）、点在哪扇顶层窗口上、点在哪、文件夹是哪个（两个数）、这行多长、这行
pub(in crate::calls) const SHAPE: &[Kind] =
    &[Kind::Value, Kind::Value, Kind::Value, Kind::Value, Kind::Value, Kind::Value, Kind::In(5)];

/// 隔多久看一次 `in`
const LOOK_EVERY: Duration = Duration::from_millis(40);
/// 等别的进程这么久还没答，说一声在等谁
const SAY_AFTER: Duration = Duration::from_secs(3);

type Point = (i32, i32);

/// 一行里这个进程做哪一份
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    /// 照做
    Does,
    /// 别的进程做了：光标到了哪里跟着记，答一声
    Sees,
}

/// 一行给谁
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Goes {
    /// 前台窗口在的那个进程
    Keys,
    /// 光标下面那扇窗口的进程。带着哪一点；按下、松开的是哪个键
    Mouse(Option<Point>, Option<(u8, bool)>),
    /// 带头的自己
    Once,
    /// 依次给图标编号，每个进程接着上一个的号往下数
    Tray,
    /// 每个进程
    All,
}

fn goes(line: &str) -> Goes {
    let words: Vec<&str> = line.split_whitespace().collect();
    let point = |x: &str, y: &str| Some((x.parse().ok()?, y.parse().ok()?));
    let mouse = |x: &str, y: &str, button| point(x, y).map_or(Goes::All, |at| Goes::Mouse(Some(at), button));
    match words.as_slice() {
        ["key" | "text" | "say" | "compose" | "commit" | "uncompose", ..] => Goes::Keys,
        // 下一次点击可能去另一个进程，先让各自的台子记住 Command。只有收到键或点击的才送 Ctrl。
        ["command" | "inactive", ..] => Goes::All,
        ["drag" | "drop", x, y, ..] => mouse(x, y, None),
        ["move" | "click" | "double" | "rclick", x, y] => mouse(x, y, None),
        ["left", how @ ("down" | "up"), x, y] => mouse(x, y, Some((1, *how == "down"))),
        ["right", how @ ("down" | "up"), x, y] => mouse(x, y, Some((2, *how == "down"))),
        ["middle", how @ ("down" | "up"), x, y] => mouse(x, y, Some((4, *how == "down"))),
        ["wheel" | "hwheel", _] => Goes::Mouse(None, None),
        ["tray" | "trayclick" | "trayballoon", ..] => Goes::Tray,
        ["wait", _] => Goes::Once,
        _ => Goes::All,
    }
}

/// 别的进程交来的一行，由这边盯着舞台的那条线程做：和自己读到的一样，不算替别人跑（[`abroad::is_for_another`]）
struct Order {
    line: String,
    part: Part,
    at: Option<Point>,
    done: Sender<u32>,
}

/// 盯着舞台的那条线程收 [`Order`] 的地方
static ORDERS: OnceLock<Sender<Order>> = OnceLock::new();
/// 这个进程的舞台是哪个文件夹（设备号、文件号）
static FOLDER: OnceLock<(u64, u64)> = OnceLock::new();

/// 照环境变量开始盯；没给、开着窗口的什么也不做
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn start<H, P>(calls: &Arc<Calls<H, P>>)
where
    H: Host<File = crate::files::MacFile>,
    P: ThisProcess,
    Calls<H, P>: Send + Sync + 'static,
{
    let Some(folder) = std::env::var_os("KEAINIE_BASE_STAGE").filter(|_| on()) else { return };
    let (sender, orders) = channel();
    let _ = ORDERS.set(sender);
    let mut stage = Stage::new(folder.into(), !crate::child::is_child());
    // 头一个进程还没开别的进程就先占着；子进程的窗口出来以前，交给它的就认得出是不是这个舞台的
    stage.leads();
    super::shot::start(calls, stage.folder.clone());
    let weak = Arc::downgrade(calls);
    // 每看一次都先歇一下，读不出来的也歇：不歇的话每个带着台子的进程白占大半个核，拿它量的快慢、处理器占用都不准
    let _ = std::thread::Builder::new().name("keainie-stage".into()).spawn(move || loop {
        match orders.recv_timeout(LOOK_EVERY) {
            Ok(order) => {
                let Some(calls) = weak.upgrade() else { continue };
                let reply = calls.stage_part(&stage, &order.line, order.part, order.at);
                let _ = order.done.send(reply);
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                for (line, end) in stage.more() {
                    let Some(calls) = weak.upgrade() else { break };
                    // 先记下再做：关掉带头的那个进程的一行（`quit`、`close`），接着带头的不再做一遍
                    stage.reached(end);
                    calls.stage_lead(&mut stage, &line);
                }
            }
        }
    });
}

/// 舞台的文件夹
struct Stage {
    folder: PathBuf,
    /// 不是谁的子进程
    head: bool,
    /// 打开着的文件夹，锁在它上面；还没有这个文件夹的是 None
    open: Option<std::fs::File>,
    /// 试过带头没有
    tried: bool,
    /// 轮到这个进程带头了
    commands: Option<Commands>,
    mouse: Mouse,
}

impl Stage {
    fn new(folder: PathBuf, head: bool) -> Stage {
        Stage { folder, head, open: None, tried: false, commands: None, mouse: Mouse::default() }
    }

    /// 是不是这个进程带头；没人带的就占下来。头一个进程一来就占到的从头做，别的接着上一个带头的做
    fn leads(&mut self) -> bool {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::MetadataExt;
        if self.commands.is_some() {
            return true;
        }
        if self.open.is_none() {
            self.open = std::fs::File::open(&self.folder).ok();
            if let Some(data) = self.open.as_ref().and_then(|open| open.metadata().ok()) {
                let _ = FOLDER.set((data.dev(), data.ino()));
            }
        }
        let Some(open) = &self.open else { return false };
        let first = !std::mem::replace(&mut self.tried, true);
        // 安全：只锁自己打开着的
        if unsafe { libc::flock(open.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return false;
        }
        let path = self.folder.join("in");
        self.commands = Some(if first && self.head {
            self.note("done", b"");
            self.note("mouse", b"");
            Commands::new(path)
        } else {
            self.mouse = Mouse::said(&std::fs::read_to_string(self.folder.join("mouse")).unwrap_or_default());
            Commands::after(path, std::fs::read(self.folder.join("done")).ok())
        });
        true
    }

    /// 带头的：又多了哪几行，做完一行 `in` 做到了第几个字节
    fn more(&mut self) -> Vec<(String, usize)> {
        if !self.leads() {
            return Vec::new();
        }
        self.commands.as_mut().map(Commands::more).unwrap_or_default()
    }

    /// `in` 做到了第 `end` 个字节：做过的原文记在 `done` 里
    fn reached(&self, end: usize) {
        if let Some(text) = self.commands.as_ref().and_then(|commands| commands.script.text.get(..end)) {
            self.note("done", text);
        }
    }

    /// 先写在旁边再换名字：写到一半没了的，留下的还是上一份
    fn note(&self, name: &str, text: &[u8]) {
        let half = self.folder.join(format!("{name}.part"));
        let _ = std::fs::write(&half, text).and_then(|()| std::fs::rename(&half, self.folder.join(name)));
    }

    /// 鼠标成了 `now`，记在 `mouse` 里：接着带头的要知道松开该给谁
    fn moved(&mut self, now: Mouse) {
        if std::mem::replace(&mut self.mouse, now) != now {
            self.note("mouse", now.to_string().as_bytes());
        }
    }

    fn say(&self, line: &str, answer: &str) {
        let out = std::fs::OpenOptions::new().append(true).create(true).open(self.folder.join("out"));
        if let Ok(mut out) = out {
            let _ = give(&mut out, line, answer);
        }
    }
}

/// 带头的记着的鼠标：光标在哪，按着哪几个键、按在哪个进程里（自己的也是进程号：换了带头的还认得出）
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Mouse {
    at: Option<Point>,
    held: u8,
    holder: u32,
}

impl std::fmt::Display for Mouse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Some((x, y)) = self.at else { return Ok(()) };
        writeln!(f, "{x} {y} {} {}", self.held, self.holder)
    }
}

impl Mouse {
    /// 上一个带头的写下的，读不懂的当没动过
    fn said(text: &str) -> Mouse {
        let mut words = text.split_whitespace().map_while(|word| word.parse::<i64>().ok());
        let mut next = || words.next();
        let (Some(x), Some(y), Some(held), Some(holder)) = (next(), next(), next(), next()) else {
            return Mouse::default();
        };
        Mouse { at: Some((x as i32, y as i32)), held: held as u8, holder: holder as u32 }
    }
}

/// 进程 `mac` 还在不在。只问得出有窗口的：鼠标键只会按在它们那里
fn is_there(mac: u32) -> bool {
    mac == std::process::id() || crate::shared::already_open().is_some_and(|shared| shared.shows_windows(mac))
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 带头的做一行：交给该做的，别的进程答一声
    fn stage_lead(&self, stage: &mut Stage, line: &str) {
        // shot 不能走下面串行的 stage_hand。只画图、没有窗口的进程也有份。
        if let ["shot", path] = line.split_whitespace().collect::<Vec<_>>().as_slice() {
            stage.say(line, &self.stage_shot(&stage.folder, path));
            return;
        }
        // RegisterHotKey(NULL, …) 也能登记，没有窗口的也要问。
        let others = if line.split_whitespace().next() == Some("hotkey") {
            crate::peer::everyone()
        } else {
            self.elsewhere.get().map(|elsewhere| elsewhere.with_windows()).unwrap_or_default()
        };
        let me = std::process::id();
        let others: Vec<u32> = others.into_iter().filter(|&process| process != me).collect();
        let to = goes(line);
        let by = match to {
            // 自己留到最后：`quit` 会让自己先没了，别的进程就听不到了
            Goes::All => {
                for &process in &others {
                    self.stage_hand(process, line, Part::Does, None, 0);
                }
                self.stage_part(stage, line, Part::Does, None);
                return;
            }
            Goes::Tray => {
                // 台子共用一个编号。用原来送位置的格子送前面有几个，答 1 加自己有几个。
                let mut skip = self.stage_part(stage, line, Part::Does, None).saturating_sub(1);
                let mut sorted = others;
                sorted.sort_unstable();
                for process in sorted {
                    let reply = self.stage_request(process, line, Part::Does, Some((skip as i32, 0)), 0);
                    skip = skip.saturating_add(reply.saturating_sub(1));
                }
                return;
            }
            Goes::Once => None,
            Goes::Keys => self.stage_front(),
            Goes::Mouse(at, _) => {
                let mut mouse = stage.mouse;
                mouse.at = at.or(mouse.at);
                if !is_there(mouse.holder) {
                    // 按下去的那个没了：当没按着，松开给光标下面的，合用的那份键才放得开
                    mouse.held = 0;
                }
                stage.moved(mouse);
                match (mouse.held, mouse.at) {
                    (0, Some(at)) => match self.stage_click(stage, line, at) {
                        Some(by) => return self.stage_told(stage, to, by, &others, line),
                        // 点在哪扇窗口也不是：前台那个（它开着的菜单要收起来）
                        None => self.stage_front(),
                    },
                    (0, None) => self.stage_front(),
                    _ => Some(mouse.holder).filter(|&holder| holder != me),
                }
            }
        };
        // 不是这个舞台的，自己做：键还是到得了前台那扇窗口
        let at = stage.mouse.at;
        let by = by.filter(|&process| self.stage_hand(process, line, Part::Does, at, 0));
        if by.is_none() {
            self.stage_part(stage, line, Part::Does, at);
        }
        self.stage_told(stage, to, by, &others, line);
    }

    /// `by` 做完了（自己的是 None）：记着鼠标键，别的进程答一声
    fn stage_told(&self, stage: &mut Stage, to: Goes, by: Option<u32>, others: &[u32], line: &str) {
        if let Goes::Mouse(_, Some((button, down))) = to {
            let mut mouse = stage.mouse;
            if mouse.held == 0 {
                mouse.holder = by.unwrap_or_else(std::process::id);
            }
            mouse.held = if down { mouse.held | button } else { mouse.held & !button };
            stage.moved(mouse);
        }
        let at = stage.mouse.at.filter(|_| matches!(to, Goes::Mouse(..)));
        for &process in others.iter().filter(|&&process| Some(process) != by) {
            self.stage_hand(process, line, Part::Sees, at, 0);
        }
        if by.is_some() {
            self.stage_part(stage, line, Part::Sees, at);
        }
    }

    /// 键盘打在哪个进程里（自己的是 None）：前台窗口的；没有前台的，最上面那扇看得见的
    fn stage_front(&self) -> Option<u32> {
        match self.front_window() {
            Some((_, _, home)) => home,
            None => self.home_of(*self.windows.everywhere(|w| Self::stage_seen(w)).first()?),
        }
    }

    fn stage_seen(w: &base_nt::desk::Card) -> bool {
        w.parent == 0 && !w.message && w.style & WS_VISIBLE != 0
    }

    /// 从最上面那扇往下找，`at` 真落在哪扇窗口上，就由它的进程做这一行。答是哪个进程（自己的是 Some(None)），都没落上的 None
    fn stage_click(&self, stage: &Stage, line: &str, at: Point) -> Option<Option<u32>> {
        let inside = |r: &base_nt::metrics::Rect| at.0 >= r.left && at.0 < r.right && at.1 >= r.top && at.1 < r.bottom;
        for top in self.windows.everywhere(|w| Self::stage_seen(w) && inside(&w.window)) {
            match self.home_of(top) {
                None if self.stage_hits(top, at) => {
                    self.stage_part(stage, line, Part::Does, Some(at));
                    return Some(None);
                }
                Some(process) if self.stage_hand(process, line, Part::Does, Some(at), top) => {
                    return Some(Some(process))
                }
                _ => {}
            }
        }
        None
    }

    /// `at` 落在这个进程的顶层窗口 `top` 上（透明的、形状外面的不算）
    fn stage_hits(&self, top: u32, at: Point) -> bool {
        self.window_under(at.0, at.1).and_then(|hwnd| self.windows.root(hwnd.into())) == Some(top)
    }

    /// 交给进程 `process` 一行，等它做完。`top` 是点在它的哪扇窗口上，0 是不看。它不在这个舞台上、那一点其实没落在 `top` 上的答假
    fn stage_hand(&self, process: u32, line: &str, part: Part, at: Option<Point>, top: u32) -> bool {
        self.stage_request(process, line, part, at, top) == 1
    }

    fn stage_request(&self, process: u32, line: &str, part: Part, at: Option<Point>, top: u32) -> u32 {
        let Some((elsewhere, &(device, file))) = self.elsewhere.get().zip(FOLDER.get()) else { return 0 };
        // 带着换行交：空的一行也有东西可指
        let bytes = format!("{line}\n").into_bytes();
        let (x, y) = at.unwrap_or_default();
        let part = u64::from(part == Part::Does) | u64::from(at.is_some()) << 1;
        let point = u64::from(x as u32) | u64::from(y as u32) << 32;
        let values = [part, top.into(), point, device, file, bytes.len() as u64];
        let mut arguments = values.map(Argument::Value).to_vec();
        arguments.push(Argument::Piece(0));
        let parcel = Parcel { arguments, pieces: vec![Piece { bytes, ..Piece::default() }], asker: Self::thread_id() };
        let (answered, waiting) = channel::<()>();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                if waiting.recv_timeout(SAY_AFTER) == Err(RecvTimeoutError::Timeout) {
                    eprintln!("舞台：进程 {process} 还没答「{line}」，停住了？后面的都等着它");
                }
            });
            let outcome = elsewhere.run_in(process, NAME, &parcel, base_nt::duplicate::ReplyWait::Procedure(None));
            drop(answered);
            match outcome {
                Ok(outcome) => outcome.status.0,
                // 做到一半它没了（按的是 Alt+F4）：做过了
                Err(_) => 1,
            }
        })
    }

    /// [`NAME`]：带头的交来一行。做完再答
    pub(in crate::calls) fn stage_here(&self, a: &Arguments) -> Status {
        if !abroad::is_for_another() {
            return Status::NOT_IMPLEMENTED;
        }
        let mut bytes = vec![0; a.get(5) as u32 as usize];
        let ours = FOLDER.get() == Some(&(a.get(3), a.get(4)));
        let Some(orders) = ORDERS.get().filter(|_| ours && self.memory.read(a.get(6), &mut bytes)) else {
            return Status(0);
        };
        let (top, point) = (a.get(1) as u32, (a.get(2) as i32, (a.get(2) >> 32) as i32));
        if top != 0 && !self.stage_hits(top, point) {
            return Status(0);
        }
        let (done, finished) = channel();
        let order = Order {
            line: String::from_utf8_lossy(&bytes).trim_end_matches('\n').to_owned(),
            part: if a.get(0) & 1 != 0 { Part::Does } else { Part::Sees },
            at: (a.get(0) & 2 != 0).then_some(point),
            done,
        };
        let _ = orders.send(order);
        Status(finished.recv().unwrap_or(0))
    }

    /// 做自己那一份，答写进 `out`。没有看得见的窗口的子进程不答，每个进程都做的那几条也不做
    fn stage_part(&self, stage: &Stage, line: &str, part: Part, at: Option<Point>) -> u32 {
        if goes(line) == Goes::Tray {
            let (count, answer) = self.tray.stage(line, at.map_or(0, |p| p.0 as u32));
            if at.is_none() || !answer.is_empty() {
                stage.say(line, &answer);
            }
            return count.saturating_add(1);
        }
        let child = crate::child::is_child();
        let speaks = !child || self.windows.desktop_children(None).into_iter().any(|top| self.visible(u64::from(top)));
        let answer = match part {
            Part::Does if !speaks && goes(line) == Goes::All && !line.trim_start().starts_with("hotkey ") => return 1,
            Part::Does => self.stage_line(line),
            Part::Sees => {
                if matches!(line.split_whitespace().next(), Some("drag" | "drop")) {
                    file_drop::ask(None);
                    return 1;
                }
                // Mac 上光标到了别的程序的窗口上：这边盯着鼠标的算离开（[`MacInput::Gone`]）
                if let Some((x, y)) = at.filter(|_| speaks) {
                    deliver(MacInput::Gone { x, y });
                }
                String::new()
            }
        };
        if speaks {
            stage.say(line, &answer);
        }
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_line_goes_to_who_would_get_it_on_a_mac() {
        for line in ["key 41", "key a2 down", "text a b", "say 中文"] {
            assert_eq!(goes(line), Goes::Keys, "{line}");
        }
        assert_eq!(goes("command right down"), Goes::All);
        assert_eq!(goes("inactive"), Goes::All);
        assert_eq!(goes("click 30 -4"), Goes::Mouse(Some((30, -4)), None));
        assert_eq!(goes(" move 1 2 "), Goes::Mouse(Some((1, 2)), None));
        assert_eq!(goes("left down 1 2"), Goes::Mouse(Some((1, 2)), Some((1, true))));
        assert_eq!(goes("right up 1 2"), Goes::Mouse(Some((1, 2)), Some((2, false))));
        assert_eq!(goes("wheel -3"), Goes::Mouse(None, None));
        assert_eq!(goes("wait 20"), Goes::Once);
        // 问的每个进程都答；认不得的每个进程都说不认识
        for line in ["windows", "tree", "shot a.bmp", "close 1", "switch 1 A2", "quit", "", "click 1", "move a b"] {
            assert_eq!(goes(line), Goes::All, "{line}");
        }
    }

    /// 同一时刻只有一个带头；它没了别的接着，从它做到的下一行起，做过的不再做
    #[test]
    fn one_leads_and_the_next_goes_on_from_there() {
        let folder = std::env::temp_dir().join(format!("keainie-lead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        // 文件夹还没有：谁也不带头，有了再占
        let mut head = Stage::new(folder.clone(), true);
        assert!(!head.leads());
        std::fs::create_dir_all(&folder).unwrap();
        // 上一回留下的不算
        std::fs::write(folder.join("done"), "a\nb\n").unwrap();
        std::fs::write(folder.join("in"), "a\nb\n").unwrap();
        let (mut one, mut two) = (Stage::new(folder.clone(), false), Stage::new(folder.clone(), false));
        let lines = |stage: &mut Stage| stage.more().into_iter().map(|(line, _)| line).collect::<Vec<_>>();
        assert!(head.leads() && !one.leads() && !two.leads());
        let more = head.more();
        assert_eq!(more, [("a".to_owned(), 2), ("b".to_owned(), 4)]);
        assert!(lines(&mut one).is_empty());
        // 做到一半没了：b 还没做
        head.reached(2);
        drop(head);
        assert_eq!(lines(&mut one), ["b"]);
        one.reached(4);
        assert!(!two.leads());
        let write = |text: &str| {
            let mut end = std::fs::OpenOptions::new().append(true).open(folder.join("in")).unwrap();
            end.write_all(text.as_bytes()).unwrap();
        };
        write("c\n");
        assert_eq!(lines(&mut one), ["c"]);
        one.reached(6);
        drop(one);
        write("d\n");
        assert_eq!(lines(&mut two), ["d"]);
        // 接着带头的这当口整份重写了的从头做
        two.reached(8);
        drop(two);
        std::fs::write(folder.join("in"), "x\n").unwrap();
        assert_eq!(lines(&mut Stage::new(folder.clone(), false)), ["x"]);
        // 拖到一半没了：按在谁那里、光标在哪，接着的知道；头一个进程重新来过的不算
        let mut two = Stage::new(folder.clone(), false);
        assert!(two.leads());
        let held = Mouse { at: Some((-3, 40)), held: 5, holder: 77 };
        two.moved(held);
        drop(two);
        let mut one = Stage::new(folder.clone(), false);
        assert!(one.leads());
        assert_eq!(one.mouse, held);
        drop(one);
        let mut head = Stage::new(folder.clone(), true);
        assert!(head.leads());
        assert_eq!(head.mouse, Mouse::default());
        drop(head);
        let mut one = Stage::new(folder.clone(), false);
        assert!(one.leads());
        assert_eq!(one.mouse, Mouse::default());
        drop(one);
        // 没人带过头的：来以前就写着的不是给它的
        std::fs::remove_file(folder.join("done")).unwrap();
        assert!(lines(&mut Stage::new(folder.clone(), false)).is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
