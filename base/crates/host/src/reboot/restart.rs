// SPDX-License-Identifier: LGPL-2.1-or-later
//! 环境怎么重启（ADR 0321）：谁把别的程序结束掉、谁来当头一个、留到登录时的步骤（RunOnce）什么时候跑、这时来的程序在哪等。
//!
//! 一回重启从头到尾：
//! 1. 程序叫 `ExitWindowsEx`（`NtInitiatePowerAction`）：底座从 Mac 这边开自己的 `--end-session`（[`ask_everyone`]、[`end_session`]），
//!    它在环境外面，不是那个程序的 Windows 子进程，不在它的作业里，那个程序没了它还在。从这时起 [`Gate::is_being_asked`]；
//! 2. 照停环境的那一套（[`crate::leaving`]）问每个程序走不走，都肯才一起走。有一个不肯，它就走了，这回不重启。都走了，关上门，
//!    换成一个只进环境的（`wineboot --shutdown`）当头一个；
//! 3. 头一个换文件，看有没有留到登录时的步骤；有的原地换成新的自己，到环境外面开 `wineboot --runonce`、等它跑完（[`arrive`]）：
//!    等的时候不占着步骤要换的文件；
//! 4. 步骤自己又要重启的：上面的 1、2 照走，只是都走了以后不用开头一个，留话给外面等着的那个，它回到 3；
//! 5. 都完了，头一个进环境，开门。
//!
//! 门关着、正在问的时候，用户另开的程序在外面等（[`arrive`]），接上账本以后再看一眼（[`begin_day`]、[`look_again`]）。程序自己开的子进程
//! 不等：步骤等着它的子进程，子进程等着步骤跑完，就谁都动不了；底座自己开来登记运行时的也不等，等着它的可能正关着门。
//! 等都有时限，过了就说一声、照常开。注销、关机的（和停环境一样）到第 2 步都走了为止。

use super::*;
use crate::gate::Gate;
use crate::leaving::{force, stop, Asking, Left};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// 从头再来过几回，写在环境变量里（只在底座自己的 Mac 环境里，程序看不到）。不会没完没了
const AGAIN: &str = "KEAINIE_BASE_AGAIN";
const MOST: u32 = 8;
/// 登录时该跑一回的（[`RUN_ONCE`]）到哪了：[`WAIT`] 是先在环境外面等它们，[`DONE`] 是这回跑过了，[`INSIDE`] 是自己就是去跑它们的、
/// 去问别的程序走不走的：不等门，不当头一个
const LOG_ON: &str = "KEAINIE_BASE_LOG_ON";
const WAIT: &str = "wait";
const DONE: &str = "done";
const INSIDE: &str = "inside";
/// 换成新的自己、开 wineboot 时把门交过去：是第几号 fd
const GATE: &str = "KEAINIE_BASE_GATE";
/// 最多等多久（秒），测试改短用
const LIMIT: &str = "KEAINIE_BASE_LOG_ON_LIMIT";
/// 一条卡住的安装步骤不能让别的程序都开不了；装一个大的运行库也用不了这么久。文档没说等不等、等多久，是我们自己定的
const PATIENCE: Duration = Duration::from_secs(600);

/// 登录时跑一回的命令写在这几把键里（文档「Run and RunOnce Registry Keys」）：所有人的、32 位程序写的所有人的、用户自己的
const RUN_ONCE: &str = r"Microsoft\Windows\CurrentVersion\RunOnce";

/// 手里的门：正关着它的、正在问的
static HELD: Mutex<Option<Gate>> = Mutex::new(None);
/// 等到了时限的不再回去等
static IMPATIENT: AtomicBool = AtomicBool::new(false);
/// 开门时用的 ntdll.dll
static NTDLL: OnceLock<PathBuf> = OnceLock::new();

fn held() -> std::sync::MutexGuard<'static, Option<Gate>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}
fn folder() -> Option<PathBuf> {
    crate::base_folder_from(|name| std::env::var_os(name))
}
fn state() -> String {
    std::env::var(LOG_ON).unwrap_or_default()
}
fn is_fresh() -> bool {
    !crate::child::is_child() && state() != INSIDE
}
fn patience() -> Duration {
    let set = std::env::var(LIMIT).ok().and_then(|seconds| seconds.parse().ok());
    set.map_or(PATIENCE, Duration::from_secs)
}
/// 门关着、或者正在问，都是别人
fn is_shut(folder: &Path) -> bool {
    Gate::there(folder).is_some_and(|gate| gate.is_closed_by_another() || gate.is_being_asked())
}

/// 还没进环境、还没找要开的程序以前叫。正在重启的在这里等；自己就是头一个、有留到登录时的步骤的，在这里等它们跑完
pub(crate) fn arrive(ntdll: &Path) {
    // 开门的那个另开来登记运行时的（种子要重建）：它正等着，手里可能关着门；登记的不进环境，用不着等
    let Some(folder) = folder().filter(|_| !crate::runtime_registry::is_registering()) else { return };
    let handed = std::env::var(GATE).ok().and_then(|fd| Gate::taken_over(fd.parse().ok()?, &folder));
    std::env::remove_var(GATE);
    match state().as_str() {
        INSIDE => *held() = handed,
        WAIT => {
            // 自己也不再看了：每回都给自己再写一条的，一回开门只跑一遍
            std::env::set_var(LOG_ON, DONE);
            if let Some(gate) = &handed {
                gate.begin_waiting();
            }
            take_the_steps(ntdll);
            if let Some(gate) = &handed {
                if !wait_until(|| !gate.is_being_asked(), "正等着一个要重启的安装步骤") {
                    IMPATIENT.store(true, Ordering::Relaxed);
                }
                if gate.done_waiting() {
                    // 步骤要重启，别的都结束掉了：当头一个，从换文件起再来一遍
                    std::env::remove_var(LOG_ON);
                }
            }
            *held() = handed;
        }
        _ if handed.is_some() => {
            // 别的都没了，门关着，后来的等在外面
            if let Some(gate) = &handed {
                gate.done_asking();
                gate.done_ending();
            }
            *held() = handed;
        }
        _ if !is_shut(&folder) => {}
        _ => {
            if !wait_until(|| !is_shut(&folder), "这个环境正在重启，等它把留到这次登录的安装步骤跑完")
            {
                IMPATIENT.store(true, Ordering::Relaxed);
            }
        }
    }
}

/// 等到 `ready`；等得久了说在等什么，过了时限说一声、答 false
fn wait_until(ready: impl Fn() -> bool, what: &str) -> bool {
    let start = Instant::now();
    let mut told = false;
    let folder = folder();
    while !ready() {
        if folder.as_deref().is_some_and(is_called_off) {
            diagnostic!("底座：{what}，可是这个环境停下来了，不开了");
            std::process::exit(126);
        }
        let waited = start.elapsed();
        if waited > patience() {
            diagnostic!("底座：{what}，等了 {} 秒还没完，不等了", waited.as_secs());
            return false;
        }
        if waited > Duration::from_secs(2) && !told {
            diagnostic!("底座：{what}……");
            told = true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// 登录时该跑一回的：所有人的一个个跑完了才回来，用户自己的只管开
fn take_the_steps(ntdll: &Path) {
    let mut command = wineboot(ntdll, &["--runonce"]);
    // 程序写到标准输出的不混进用户要的那个程序的
    command.env(LOG_ON, INSIDE).stdin(Stdio::null()).stdout(Stdio::null());
    match command.spawn() {
        Ok(child) => {
            let child = Mutex::new(child);
            let over = || !matches!(child.lock().unwrap_or_else(PoisonError::into_inner).try_wait(), Ok(None));
            wait_until(over, "正在跑留到这次登录的安装步骤");
        }
        Err(error) => diagnostic!("底座：上回留到这次开的安装步骤没跑起来（{error}）"),
    }
}

/// 要开的程序在盘上没有：上回说好重启以后再换的正包着它（装到一半断了，名字空着；新装的还没挪过去），就先开一个只进环境的
/// 把单子做完。回来再找一次
pub(crate) fn make_up_for_it(ntdll: &Path) {
    let Some(folder) = folder() else { return };
    let mut held = held();
    let waits = |name: &str| folder.join(name).symlink_metadata().is_ok();
    if !(waits(BOOK) || waits(DRIVES) || is_shut(&folder)) {
        return;
    }
    let mut command = wineboot(ntdll, &["--shutdown"]);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    // 门是自己关着的，它等不到：交给它，换它当头一个
    let gate = held.take();
    if let Some(gate) = &gate {
        hand_over(&mut command, gate);
    }
    let done = command.spawn().and_then(|mut child| {
        drop(gate);
        child.wait()
    });
    if let Err(error) = done {
        diagnostic!("底座：重启以后要换的文件没能先换（{error}）");
    }
}

/// 读到一半，要开的程序在盘上没有了：正叫人换着，从头再来
pub(crate) fn it_vanished() {
    if is_fresh() {
        start_again(held().as_ref(), false);
    }
}

/// 接上账本以后接着怎么走
#[derive(Debug, PartialEq)]
pub(crate) enum Next {
    /// 接着开程序
    Stay,
    /// 门是别人关着的：回外面等
    Back,
    /// 换过文件、或者有登录时该跑一回的（`steps`）：这个进程已经看过程序的开头、运行时和字体这些，可能正好是换掉的，
    /// 要跑的安装包也不能碰上占着文件的自己
    Again { steps: bool },
}

/// 没有别的进程在、独占着账本时叫，别的进程都等着：换上回说好重启再换的文件，看有没有登录时该跑的
pub(crate) fn begin_day(
    registry: &Registry,
    drives: &Drives,
    folder: &Path,
    user: &str,
    day: crate::hive::Day,
) -> Next {
    if day.empty() {
        return Next::Stay;
    }
    if !is_fresh() {
        // 开它的那个刚没了的子进程、去跑步骤的：只把做到一半的做完
        settle(registry, drives, folder, false);
        return Next::Stay;
    }
    let mut held = held();
    let first = state().is_empty();
    let steps = first && has_run_once(registry, user);
    let absent =
        |name: &str| folder.join(name).symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if !steps && listed(registry).is_none() && absent(BOOK) {
        // ADR 0321：跑过一次步骤的这一趟没有看 RunOnce，不能替下回作证。
        if !absent(DRIVES) {
            let _ = Record::read(&folder.join(DRIVES)).and_then(Record::remove_table);
        }
        if first {
            day.remember_empty();
        }
        return Next::Stay;
    }
    if held.is_none() {
        let patient = !IMPATIENT.load(Ordering::Relaxed);
        match Gate::open(folder) {
            Ok(gate) if gate.is_being_asked() && patient => return Next::Back,
            Ok(gate) if gate.close() => *held = Some(gate),
            Ok(_) if patient => return Next::Back,
            Ok(_) => {}
            Err(error) => diagnostic!("底座：正在重启的记号写不了（{error}）：这时另开的程序不会等"),
        }
    }
    let moved = settle(registry, drives, folder, true);
    if moved || steps {
        Next::Again { steps }
    } else {
        Next::Stay
    }
}

/// 接上账本以后叫：该从头再来的换成一个新的自己（进程号、标准输入输出、参数都不变），不回来；不用的开门，回来接着开程序。
/// `seen` 是接上以前读程序时看到的（[`seen`]）
pub(crate) fn look_again(next: Option<Next>, folder: &Path, exe: &Path, before: Seen) {
    if !is_fresh() {
        return;
    }
    let mut gate = held();
    // 正在结束大家的那一会儿，等够了的也不进来
    let patient = !IMPATIENT.load(Ordering::Relaxed) || Gate::there(folder).is_some_and(|gate| gate.is_ending());
    let left = next.is_none() && (gate.is_some() && state().is_empty() || folder.join(BOOK).symlink_metadata().is_ok());
    if next.is_none() && left {
        diagnostic!("底座：还有程序没关，重启以后要换的文件、留到登录时的安装步骤这回没做，都关了再开时做");
    }
    let asked = gate.as_ref().map(Gate::is_being_asked);
    let shut = gate.is_none() && is_shut(folder);
    match from_here(next.unwrap_or(Next::Stay), asked, shut, patient, seen(exe) != before) {
        Next::Again { steps } => start_again(gate.as_ref(), steps),
        Next::Back => become_it(myself_again()),
        Next::Stay => {}
    }
    *gate = None;
}

/// 在环境里露了面（[`crate::peer::serve`]，别的进程数得到了）、程序还没跑时叫：正在结束大家，就不能再进来。先露面再看记号，
/// 叫停的先立记号再数（[`crate::leaving`]）：不是它数到这个进程，就是这个进程看到记号，不会没问过就被结束。
/// 子进程开不起来（错误码 1115）；用户另开的，要重启的回外面等，停环境的就不开了。开门的那个另开来登记运行时的不看：开门的正等着它
pub(crate) fn may_stay() -> Result<(), Status> {
    let looks = !crate::runtime_registry::is_registering() && (crate::child::is_child() || state() != INSIDE);
    let Some(folder) = folder().filter(|_| looks) else { return Ok(()) };
    if !Gate::there(&folder).is_some_and(|gate| gate.is_ending()) {
        return Ok(());
    }
    if is_fresh() && !is_called_off(&folder) {
        become_it(myself_again());
    }
    Err(Status::SHUTDOWN_IN_PROGRESS)
}

/// 接上账本以后还要不要从头再来。`next` 是头一个自己定的，不是头一个的给 Stay；`asked` 是手里关着门的才有，又有人要重启了没有；
/// `shut` 是门由别人关着；`patient` 是还没等到过时限；`changed` 是要开的文件和接上以前看的不是同一个了
fn from_here(next: Next, asked: Option<bool>, shut: bool, patient: bool, changed: bool) -> Next {
    match next {
        // 要进来的时候又有人要重启（步骤留下的程序）：还当外面等着的那个
        Next::Stay if patient && asked == Some(true) => Next::Again { steps: true },
        Next::Stay if patient && shut => Next::Back,
        // 读了开头以后才换掉的：位数、清单都可能不一样了。多半门还关着，走上面那条；头一个都换完、开了门才醒的到这里
        Next::Stay if changed => Next::Again { steps: false },
        next => next,
    }
}

/// 盘上的哪个文件、什么时候改的
pub(crate) type Seen = Option<(u64, u64, u64, i64, i64)>;
pub(crate) fn seen(exe: &Path) -> Seen {
    use std::os::unix::fs::MetadataExt;
    let there = std::fs::metadata(exe).ok()?;
    Some((there.dev(), there.ino(), there.size(), there.mtime(), there.mtime_nsec()))
}

fn start_again(gate: Option<&Gate>, steps: bool) {
    let times = std::env::var(AGAIN).ok().and_then(|times| times.parse().ok()).unwrap_or(0u32);
    if times >= MOST {
        diagnostic!("底座：为了重启从头再来了 {MOST} 回，还有要换的、要跑的，这回不等了，先开程序");
        return;
    }
    let mut again = myself_again();
    again.env(AGAIN, (times + 1).to_string());
    if steps {
        again.env(LOG_ON, WAIT);
    }
    if let Some(gate) = gate {
        hand_over(&mut again, gate);
    }
    become_it(again);
    if let Some(gate) = gate {
        gate.pass_on(false);
    }
}

/// `command` 一开起来就接着拿着 `gate`。只有它拿得到，别的线程这时开的子进程拿不到
fn hand_over(command: &mut Command, gate: &Gate) {
    let fd = gate.fd();
    command.env(GATE, fd.to_string());
    // 安全：fork 以后、exec 以前只调 fcntl（异步信号安全），不分配内存
    unsafe {
        command.pre_exec(move || match libc::fcntl(fd, libc::F_SETFD, 0) {
            -1 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
}

fn has_run_once(registry: &Registry, user: &str) -> bool {
    let user = format!(r"\Registry\User\{user}\Software");
    [r"\Registry\Machine\Software", r"\Registry\Machine\Software\Wow6432Node", &user].iter().any(|root| {
        let key = registry.open(None, &wide(&format!(r"{root}\{RUN_ONCE}")), base_nt::names::OBJ_CASE_INSENSITIVE);
        // 真 Windows 上不是字的值不跑、也一直留着（tools/nt-answers/runonce.c 的 nie5）
        // 第 2 类（KeyValuePartialInformation）的第二个 4 字节是种类
        key.is_ok_and(|key| {
            let mut values = (0..).map_while(|at| key.enumerate_value(at, 2).ok());
            values.any(|value| matches!(value.bytes.get(4..8), Some([1 | 2, 0, 0, 0])))
        })
    })
}

fn myself_again() -> Command {
    // 从程序坞的壳里跑的还在壳里。读不到自己在哪的，照命令行头一个
    let program = std::env::current_exe().unwrap_or_else(|_| std::env::args_os().next().unwrap_or_default().into());
    let mut again = Command::new(program);
    again.args(std::env::args_os().skip(1));
    again
}
fn become_it(mut other: Command) {
    let error = other.exec();
    diagnostic!("底座：没能从头再来（{error}）");
}

/// 底座自己，从程序坞的壳里跑的也不带着壳（[`crate::shells`]）：不是那个程序
fn myself() -> Command {
    let first = || std::env::args_os().next().unwrap_or_default().into();
    Command::new(crate::shells::original().unwrap_or_else(|_| first()))
}
/// 借来的 wineboot.exe（补丁 0080），在 ntdll.dll 旁边
fn wineboot(ntdll: &Path, what: &[&str]) -> Command {
    let mut command = myself();
    command.arg("--ntdll-start").arg(ntdll).arg(ntdll.with_file_name("wineboot.exe")).args(what);
    settle_down(&mut command);
    command
}
fn settle_down(command: &mut Command) {
    command.env_remove(LOG_ON).env_remove(GATE).env_remove(AGAIN);
    crate::child::settle_environment(command);
}
/// 换到程序坞的壳里去跑（[`crate::shells::move_in`]）：手里的门带过去
pub(crate) fn carry(command: &mut Command) {
    if let Some(gate) = held().as_ref() {
        hand_over(command, gate);
    }
}

pub(crate) fn started_with(ntdll: &Path) {
    let _ = NTDLL.set(ntdll.to_path_buf());
}
/// 账本开不了的：不知道环境里还有没有别人，不当头一个，也不拦着别人
pub(crate) fn give_up() {
    *held() = None;
}

/// 正在重启、关机（文档「GetSystemMetrics」的 SM_SHUTTINGDOWN：「当前的会话正在关」）
pub(crate) fn is_shutting_down() -> bool {
    folder().and_then(|folder| Gate::there(&folder)).is_some_and(|gate| gate.is_being_asked())
}

/// 结束会话以后怎么样，和怎么问（文档「ExitWindowsEx」的标志）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum After {
    LogOff,
    ShutDown,
    Restart,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// 有一个不肯走就都留着；不理人的问用户要不要结束它
    Everyone,
    /// EWX_FORCE：谁都不问
    Nobody,
}
const AFTER: [(&str, After); 3] =
    [("logoff", After::LogOff), ("shutdown", After::ShutDown), ("restart", After::Restart)];
const ASK: [(&str, Ask); 2] = [("ask", Ask::Everyone), ("force", Ask::Nobody)];

/// 程序要重启、关机、注销（`ExitWindowsEx`）：从 Mac 这边开一个自己去问每个程序走不走（[`end_session`]）。
/// 不由那个程序去问、也不当它的子进程：它在作业里的话，作业一关就都没了（文档「Job Objects」：作业里的进程开的子进程也在作业里）。
/// 回来时已经算正在重启了，那个程序马上退出，等着它的也看得见
pub(crate) fn ask_everyone(after: After, ask: Ask) -> Status {
    let (Some(folder), Some(ntdll)) = (folder(), NTDLL.get()) else { return Status::UNSUCCESSFUL };
    let gate = match Gate::open(&folder) {
        Ok(gate) => gate,
        Err(error) => {
            diagnostic!("底座：程序要重启，可是正在重启的记号写不了（{error}）");
            return Status::UNSUCCESSFUL;
        }
    };
    // 已经在问了的不再问一遍。真 Windows 答什么没问过（问一次它就真的重启了），照 InitiateSystemShutdownEx 的文档答 1115
    if !gate.begin_asking() {
        return Status::SHUTDOWN_IN_PROGRESS;
    }
    let (Some((after, _)), Some((ask, _))) =
        (AFTER.iter().find(|(_, one)| *one == after), ASK.iter().find(|(_, one)| *one == ask))
    else {
        return Status::UNSUCCESSFUL;
    };
    let mut command = myself();
    command.args(["--end-session", after, ask]).arg(ntdll);
    settle_down(&mut command);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    hand_over(&mut command, &gate);
    match command.spawn() {
        Ok(mut child) => {
            // 没人收尸的一直占着进程号
            let _ = std::thread::Builder::new().name("keainie-end-session".into()).spawn(move || child.wait());
            Status::SUCCESS
        }
        Err(error) => {
            diagnostic!("底座：程序要重启，可是没开起来（{error}）");
            Status::UNSUCCESSFUL
        }
    }
}

/// `keainie-base --end-session <logoff|shutdown|restart> <ask|force> <ntdll.dll>`（[`ask_everyone`] 开的，在环境外面）：
/// 重启的是这个环境，不是用户的 Mac。别的程序都结束掉（[`crate::leaving`]），要重启的开一个当头一个，换文件、跑登录时该跑的
pub(crate) fn end_session(what: &[String]) -> i32 {
    fn read<T: Copy>(all: &[(&str, T)], word: &str) -> Option<T> {
        all.iter().find(|(name, _)| *name == word).map(|(_, one)| *one)
    }
    let [after, ask, ntdll] = what else { return 126 };
    let (Some(after), Some(ask), Some(folder)) = (read(&AFTER, after), read(&ASK, ask), folder()) else { return 126 };
    let ntdll = Path::new(ntdll);
    let gate = std::env::var(GATE).ok().and_then(|fd| Gate::taken_over(fd.parse().ok()?, &folder));
    let Some(gate) = gate else { return 126 };
    let reason = match after {
        After::LogOff => base_nt::session::Reason::LogOut,
        After::ShutDown | After::Restart => base_nt::session::Reason::ShutDown,
    };
    let asking = Asking::new(&folder, None, None).because(reason);
    let done = match ask {
        Ask::Nobody => {
            gate.begin_ending();
            force(&folder)
        }
        Ask::Everyone => {
            let mut question = Question { ntdll, about: None };
            stop(asking.when_stuck(move |left, except| question.end_them(left, except)), Some(&gate))
        }
    };
    match done {
        Ok(left) if left.is_empty() => {}
        Ok(left) => {
            let left: Vec<_> = left.iter().map(|(one, _)| one).collect();
            let names = crate::peer::images(&left).into_iter().flatten().collect::<Vec<_>>().join("、");
            diagnostic!("底座：程序要重启、关机或者注销，有程序不走（{names}），这回算了");
            return 2;
        }
        Err(0) => return 2,
        Err(_) => {
            diagnostic!("底座：程序要重启，可是还有程序结束不掉；都关了再开时才换文件");
            return 1;
        }
    }
    // 这时又有人来停环境：停了就停了，不再替它开起来，文件下回开时换
    if after != After::Restart || !gate.begin_ending() {
        return 0;
    }
    // 头一个正关着门进来：等它回到外面，或者进来了、放手
    let mut left_to_it = false;
    within(Duration::from_secs(10), || {
        left_to_it = gate.leave_it_to_the_waiting();
        left_to_it || gate.close()
    });
    if !left_to_it {
        let mut next = wineboot(ntdll, &["--shutdown"]);
        hand_over(&mut next, &gate);
        become_it(next);
    }
    0
}

/// 有程序不理人，问用户要不要结束它：wineboot 自己的框（补丁 0080）。真 Windows 也问（文档「Application Shutdown Changes in Windows
/// Vista」：5 秒没答的列在屏幕上，用户可以强行关掉，也可以取消）
struct Question<'a> {
    ntdll: &'a Path,
    /// 开着的框，说的是哪个程序（Mac 的进程号）
    about: Option<(Child, u32)>,
}

impl Question<'_> {
    /// wineboot 的退出码：用户说结束它
    const END_IT: i32 = 2;

    fn end_them(&mut self, left: &Left, except: &mut Option<u32>) -> bool {
        // 它又理人了、走了：框收起来
        if self.about.as_ref().is_some_and(|(_, about)| left.iter().all(|(one, _)| one.mac != *about)) {
            // ADR 0324：自己收框前，用户已经按了取消的不能当成答应。
            if !self.close(except) {
                return false;
            }
        }
        let Some((one, _)) = left.first() else { return true };
        let Some((child, about)) = &mut self.about else {
            let name = crate::peer::images(&[one]).pop().flatten();
            let name = one.shell().or(name.and_then(|name| name.rsplit('\\').next().map(str::to_string)));
            let mut command = wineboot(self.ntdll, &["--not-responding", &name.unwrap_or_default()]);
            command.env(LOG_ON, INSIDE).stdin(Stdio::null()).stdout(Stdio::null());
            let child = command.spawn();
            *except = child.as_ref().ok().map(Child::id);
            self.about = child.ok().map(|child| (child, one.mac));
            return self.about.is_some();
        };
        match child.try_wait() {
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(100));
                true
            }
            Ok(Some(status)) if status.code() == Some(Self::END_IT) => {
                left.iter().filter(|(one, _)| one.mac == *about).for_each(|(one, _)| {
                    crate::leaving::end_only(&[one]);
                    one.wait(Some(Instant::now() + Duration::from_secs(2)));
                });
                self.close(except);
                true
            }
            _ => false,
        }
    }

    fn close(&mut self, except: &mut Option<u32>) -> bool {
        use std::os::unix::process::ExitStatusExt;
        *except = None;
        let Some((mut child, _)) = self.about.take() else { return true };
        let closing = child.kill().is_ok();
        child.wait().is_ok_and(|s| s.code() == Some(Self::END_IT) || closing && s.signal() == Some(libc::SIGKILL))
    }
}

impl Drop for Question<'_> {
    fn drop(&mut self) {
        self.close(&mut None);
    }
}

/// 环境停了（`keainie-base --stop`），在外面等着的不能接着开起来：等安装步骤跑完的、正在问大家要不要重启的都看见了、走了才放开
/// （[`is_called_off`]）
pub(crate) fn send_away(gate: &Gate) {
    let there = || gate.is_closed_by_another() || gate.is_being_asked();
    if there() {
        within(Duration::from_secs(5), || !there());
        // 不关着门、只在等的，每 10 毫秒看一眼
        std::thread::sleep(Duration::from_millis(50));
    }
}
/// 正在停环境：有人在结束大家，又不是要重启
fn is_called_off(folder: &Path) -> bool {
    Gate::there(folder).is_some_and(|gate| gate.is_ending() && !gate.is_being_asked())
}

fn within(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + limit;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// 手里关着门、说好来当头一个的：抢不到独占的多等一会儿，挡着的都是看一眼就走的
pub(crate) fn is_to_be_first() -> bool {
    is_fresh() && state().is_empty() && held().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 接上以后怎么走：头一个自己定的照旧；别的先看又要不要重启、门关没关，都不用等的再看文件换没换
    #[test]
    fn where_to_go_from_here() {
        let (again, with_steps) = (Next::Again { steps: false }, Next::Again { steps: true });
        for (next, asked, shut, patient, changed, wanted) in [
            (Next::Stay, None, false, true, false, Next::Stay),
            (Next::Stay, None, false, true, true, Next::Again { steps: false }),
            (Next::Stay, None, true, true, true, Next::Back),
            (Next::Stay, None, true, false, true, Next::Again { steps: false }),
            (Next::Stay, None, true, false, false, Next::Stay),
            (Next::Stay, Some(false), false, true, false, Next::Stay),
            (Next::Stay, Some(true), false, true, false, Next::Again { steps: true }),
            (Next::Stay, Some(true), false, false, false, Next::Stay),
            (Next::Back, None, true, true, false, Next::Back),
            (again, Some(true), false, true, true, Next::Again { steps: false }),
            (with_steps, Some(false), false, true, false, Next::Again { steps: true }),
        ] {
            let case = format!("{next:?} {asked:?} {shut} {patient} {changed}");
            assert_eq!(from_here(next, asked, shut, patient, changed), wanted, "{case}");
        }
    }

    /// 登录时该跑一回的：三把键里有一条是字的就算；不是字的真 Windows 不跑、一直留着，不能每次开门都为它开一趟
    #[test]
    fn only_commands_count_as_something_to_run() {
        const USER: &str = "S-1-5-21-1";
        let user = format!(r"\Registry\User\{USER}\Software");
        let machine = r"\Registry\Machine\Software";
        let setup: Vec<u8> = "setup.exe\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        for root in [machine, r"\Registry\Machine\Software\Wow6432Node", &user] {
            let registry = Registry::new(USER);
            assert!(!has_run_once(&registry, USER));
            let path = format!(r"{root}\{RUN_ONCE}");
            let parts: Vec<&str> = path.split('\\').collect();
            for end in 4..=parts.len() {
                let _ = registry.create(None, &wide(&parts[..end].join(r"\")), &[], 0, 0).unwrap();
            }
            let key = registry.open(None, &wide(&path), 0).unwrap();
            assert!(!has_run_once(&registry, USER));
            registry.set_value(&key, &wide("number"), 4, &1u32.to_le_bytes()).unwrap();
            assert!(!has_run_once(&registry, USER));
            registry.set_value(&key, &wide("!setup"), 1, &setup).unwrap();
            assert!(has_run_once(&registry, USER), "{root}");
            registry.delete_value(&key, &wide("!setup")).unwrap();
            assert!(!has_run_once(&registry, USER));
        }
    }
}
