// SPDX-License-Identifier: LGPL-2.1-or-later
//! 子进程（ADR 0211）：`NtCreateUserProcess` 另起一个 `keainie-base`（同一个可执行文件，`--child`）跑子程序，
//! 父子之间一条私有的本地套接字，子进程那边是 3 号 fd。不经 shell，不写盘，Mac 的环境变量不进 Windows 那边。
//!
//! 消息（1 字节种类、4 字节长度、内容，都是小端）：
//! - 父 → 子 [`START`]：程序的 Windows 路径、当前文件夹、命令行、环境变量；
//! - 子 → 父 [`READY`]：装好了，主线程挂着，带进程号、主线程号；[`FAIL`]：没装成，带状态码；
//! - 父 → 子 [`RUN`]（内容是主线程先冒充着的令牌，没有是空的）：主线程第一次恢复到 0（kernelbase 普通启动时自己调 `NtResumeThread`，Wine 的 dlls/kernelbase/process.c）；
//! - 子 → 父 [`EXIT`]：进程结束的完整 32 位退出码，和最后怎么跑（[`Look`]：真 Windows 上结束了还查得到）。Mac 的退出码只有 8 位，0x12345600 会变成 1（ADR 0209 的 `return`）。
//!
//! 父进程这边每个子进程一条收尾线程：读到 EXIT 或者断开，再等 Mac 进程真的结束，才把退出码记到进程和主线程上。

use crate::carried::{Body, Carried, Fields};
use base_nt::info::Spent;
use base_nt::start::Startup;
use base_nt::tuning::Look;
use base_nt::Status;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

pub const START: u8 = 1;
pub const READY: u8 = 2;
pub const FAIL: u8 = 3;
pub const RUN: u8 = 4;
pub const EXIT: u8 = 5;

/// 子进程那边的通道在哪个 fd
pub const CHANNEL_FD: i32 = 3;
/// 一条消息最长多少（命令行最多 32767 个字，环境变量块文档没说上限，给宽一点）
const MOST: usize = 16 << 20;
/// 等子进程装好最多多久。装好只是放 exe 和 ntdll.dll，平时几十毫秒
const READY_WITHIN: Duration = Duration::from_secs(60);

/// 还没收完尾的子进程有几个。只剩一条线程、又要一直等时，有它们在就不算「没人能触发」
static LIVE: AtomicUsize = AtomicUsize::new(0);

pub fn any_running() -> bool {
    LIVE.load(Ordering::Acquire) > 0
}

/// 子程序启动要的东西，路径都是 Windows 的写法（和 [`base_nt::start::Start`] 一样）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Launch {
    pub image: String,
    /// 带最后的反斜杠
    pub directory: String,
    pub command_line: String,
    pub environment: Vec<String>,
    /// 在哪个窗口站的哪个桌面上（`窗口站\桌面`）
    pub desktop: String,
    /// 算谁开的它（[`base_nt::process::parent_id`]）
    pub parent: u32,
    /// 父进程在 STARTUPINFO 里填的，原样给
    pub startup: Startup,
    /// 标准输入、输出、错误三个句柄的号码（`RTL_USER_PROCESS_PARAMETERS` 的 hStdInput 这些），照 [`base_nt::console::Standards`]
    /// 定好的：[`base_nt::console::ITS_CONSOLE`] 由子进程按控制台类型补上（[`crate::run::run_in_ntdll`]）
    pub standard: [u64; 3],
    /// 启动参数里控制台那一格（[`base_nt::console::at_start`]）
    pub console: u64,
    /// 控制台通道，见 conpty 模块。0 没有，1 接入伪控制台，2 开窗口，3 接入窗口，其余是伪控制台的列数和行数
    pub pseudo: u32,
    /// 控制台服务端要父进程的 OEM 代码页（conpty.c）。
    pub oem: u32,
    /// 它的令牌（[`base_nt::token::Token::encode`]）
    pub token: Vec<u8>,
    /// 出错时弹不弹框，跟着父进程（dllerror.c 的 inherit）
    pub errors: u32,
    /// 交给子进程的句柄，fd 按顺序放在子进程的 [`FIRST_INHERITED_FD`] 起
    pub handles: Vec<Inherited>,
    /// 一开始怎么跑（[`Look::for_child`]）
    pub look: Look,
}

/// 子进程里继承来的句柄的 fd 从这里起，一个挨一个（3 号是通道）
pub const FIRST_INHERITED_FD: i32 = CHANNEL_FD + 1;

/// 交给子进程的一个句柄。号码、权限和父进程这边一样，继承的标志还在（文档「Handle Inheritance」：
/// same value and access privileges），关不掉的标志也照搬。要带 fd 的（[`Carried::has_fd`]），fd 按次序另外交。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inherited {
    pub(crate) handle: u64,
    pub(crate) access: u32,
    pub(crate) protect: bool,
    pub(crate) what: Carried,
}

impl Launch {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for text in [&self.image, &self.directory, &self.command_line, &self.desktop] {
            put(&mut out, text.as_bytes());
        }
        out.extend_from_slice(&(self.environment.len() as u32).to_le_bytes());
        for entry in &self.environment {
            put(&mut out, entry.as_bytes());
        }
        for text in [&self.startup.title, &self.startup.desktop, &self.startup.shell, &self.startup.libraries] {
            put(&mut out, text.as_bytes());
        }
        put(&mut out, &self.startup.runtime);
        for number in self.startup.numbers {
            out.extend_from_slice(&number.to_le_bytes());
        }
        for handle in self.standard.into_iter().chain([self.console]) {
            out.extend_from_slice(&handle.to_le_bytes());
        }
        out.extend_from_slice(&self.pseudo.to_le_bytes());
        if self.pseudo > 1 {
            out.extend_from_slice(&self.oem.to_le_bytes());
        }
        put(&mut out, &self.token);
        out.extend_from_slice(&self.parent.to_le_bytes());
        out.extend_from_slice(&self.errors.to_le_bytes());
        out.extend_from_slice(&(self.handles.len() as u32).to_le_bytes());
        for inherited in &self.handles {
            let body = Body::default().wide(inherited.handle).number(inherited.access);
            put(&mut out, &body.byte(inherited.protect.into()).carried(&inherited.what).0);
        }
        for word in self.look.to_words() {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Launch> {
        let mut from = Parts { bytes, at: 0 };
        let (image, directory, command_line) = (from.text()?, from.text()?, from.text()?);
        let desktop = from.text()?;
        let count = from.number()? as usize;
        let environment = (0..count).map(|_| from.text()).collect::<Option<Vec<String>>>()?;
        let (title, station, shell, libraries) = (from.text()?, from.text()?, from.text()?, from.text()?);
        let runtime = from.piece()?.to_vec();
        let mut startup = Startup { numbers: [0; 9], title, desktop: station, shell, libraries, runtime };
        for number in &mut startup.numbers {
            *number = from.number()?;
        }
        let standard = [from.wide()?, from.wide()?, from.wide()?];
        let console = from.wide()?;
        let pseudo = from.number()?;
        let oem = if pseudo > 1 { from.number()? } else { 0 };
        let token = from.piece()?.to_vec();
        let parent = from.number()?;
        let errors = from.number()?;
        let count = from.number()? as usize;
        let handles = (0..count).map(|_| from.inherited()).collect::<Option<Vec<Inherited>>>()?;
        let look = Look::from_words([from.wide()?, from.wide()?]);
        let launch = Launch {
            image,
            directory,
            command_line,
            environment,
            desktop,
            parent,
            startup,
            standard,
            console,
            pseudo,
            oem,
            token,
            errors,
            handles,
            look,
        };
        (from.at == bytes.len()).then_some(launch)
    }
}

/// 照 [`Launch::encode`] 的格式一项一项读
struct Parts<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Parts<'_> {
    fn number(&mut self) -> Option<u32> {
        let value = u32_at(self.bytes, self.at)?;
        self.at += 4;
        Some(value)
    }
    fn wide(&mut self) -> Option<u64> {
        let bytes = self.bytes.get(self.at..self.at.checked_add(8)?)?;
        self.at += 8;
        Some(u64::from_le_bytes(bytes.try_into().ok()?))
    }
    fn piece(&mut self) -> Option<&[u8]> {
        let len = self.number()? as usize;
        let piece = self.bytes.get(self.at..self.at.checked_add(len)?)?;
        self.at += len;
        Some(piece)
    }
    fn text(&mut self) -> Option<String> {
        String::from_utf8(self.piece()?.to_vec()).ok()
    }
    fn inherited(&mut self) -> Option<Inherited> {
        let mut from = Fields(self.piece()?);
        let (handle, access, protect) = (from.wide()?, from.number()?, from.byte()? != 0);
        Some(Inherited { handle, access, protect, what: from.carried()? })
    }
}

fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

/// 写一条消息，一次写完（短写由 write_all 接着写）。
pub fn send(to: &mut impl Write, kind: u8, body: &[u8]) -> std::io::Result<()> {
    let mut frame = Vec::with_capacity(5 + body.len());
    frame.push(kind);
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(body);
    to.write_all(&frame)
}

/// 读一条消息。对方关了（一个字节都没有）是 `Ok(None)`；读到一半断了、太长是错误。
pub fn receive(from: &mut impl Read) -> std::io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0u8; 5];
    let mut got = 0;
    while got < head.len() {
        match from.read(&mut head[got..])? {
            0 if got == 0 => return Ok(None),
            0 => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            n => got += n,
        }
    }
    let len = u32::from_le_bytes(head[1..].try_into().unwrap_or_default()) as usize;
    if len > MOST {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, crate::texts::say!("base.message.long")));
    }
    let mut body = vec![0u8; len];
    from.read_exact(&mut body)?;
    Ok(Some((head[0], body)))
}

fn u32_at(body: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(body.get(at..at + 4)?.try_into().ok()?))
}

/// 父进程这边的一个子进程。
#[derive(Debug)]
pub struct Child {
    /// 程序看到的进程号（子进程自己报的）
    pub id: u32,
    /// 它的 PEB 在它那边的哪里（子进程自己报的）
    pub peb: u64,
    /// 算谁开的它
    pub parent: u32,
    mac: u32,
    /// 什么时候开始的（Windows 的系统时间）
    created: u64,
    /// 映像的路径（Windows 的）。开的时候定下，它自己改 PEB 里的也不变（chromium/secname2.c 的 `kid seen`）
    image: String,
    state: Mutex<State>,
    /// 问它事的那条连接
    #[cfg(target_arch = "x86_64")]
    line: crate::peer::Line,
}

#[derive(Debug, Default)]
struct State {
    /// 收完尾的退出码
    exit: Option<u32>,
    /// 父进程这边结束了它（`NtTerminateProcess`）：给的退出码
    ended_with: Option<u32>,
    /// 那边交回的退出码（[`EXIT`]），一收到就记：之后父进程再结束它答 C000010A，不盖掉它（Codex T-224）
    reported: Option<u32>,
    /// 结束以后：什么时候结束的、用了多少 CPU（收尾时记的，收了就问不到了）
    times: Option<base_nt::process::Times>,
    /// 最后知道的怎么跑：开的时候给的、问到的、那边结束时交回的（[`EXIT`]）
    look: Look,
    /// 最后知道的一共用过多少，来处和 `look` 一样
    spent: Spent,
}

impl State {
    /// 结束请求：收完尾、结束过、已经交回退出码的都答 C000010A，不再找 Mac。`stop` 是 Mac 那边
    /// （看它是不是已经没了、发信号），它不成就什么都不记，下一次照常。
    fn request_end(&mut self, code: u32, stop: impl FnOnce() -> Result<(), Status>) -> Result<(), Status> {
        if self.exit.is_some() || self.ended_with.is_some() || self.reported.is_some() {
            return Err(Status::PROCESS_IS_TERMINATING);
        }
        stop()?;
        self.ended_with = Some(code);
        Ok(())
    }
    /// 收尾时定退出码，只定一次：受理过的结束请求给的；不然那边交回的；都没有（被信号结束、崩了）用 Mac 的，
    /// 0 改成 1（至少不是成功），拿不到是 FFFFFFFF。这是本项目的规矩，真 Windows 没有对应的题。
    fn finish(&mut self, mac: Option<i32>) -> u32 {
        let code = self.ended_with.or(self.reported).unwrap_or(match mac.unwrap_or(-1) {
            0 => 1,
            code => code as u32,
        });
        self.exit = Some(code);
        code
    }
}

/// 从来没有过窗口的程序给停掉时的退出码（STATUS_CONTROL_C_EXIT）：真 Windows 2025 上关掉控制台、CTRL_BREAK、重启管理器停掉的都是它
/// （tools/nt-answers/endcode.c）。没有控制台的也用它：重启管理器强制的给 0，可是开它的程序见 0 就当做成了，去删原件
pub(crate) const STOPPED_EXIT: u32 = 0xC000_013A;

/// 给信号 `signal` 停掉的退出码：停环境时收的（[`crate::leaving`]）、关了终端、按了 Ctrl-C、用户在 Mac 上强制退出的，和真 Windows 上
/// 关掉控制台的一样。崩了的不是
fn stopped_by(signal: i32) -> Option<i32> {
    let stops = matches!(signal, libc::SIGKILL | libc::SIGTERM | libc::SIGHUP | libc::SIGINT);
    stops.then_some(STOPPED_EXIT as i32)
}

/// 这个进程开的、还有人拿着的子进程
static CHILDREN: Mutex<Vec<std::sync::Weak<Child>>> = Mutex::new(Vec::new());

/// Mac 进程号是 `mac` 的子进程（这个进程开的）。已经收完尾的也算：句柄还开着，退出码查得到
pub fn known(mac: u32) -> Option<Arc<Child>> {
    let children = CHILDREN.lock().unwrap_or_else(PoisonError::into_inner);
    // 后开的在后面：系统把进程号再用了，找到的是新的那个
    children.iter().rev().filter_map(std::sync::Weak::upgrade).find(|child| child.mac == mac)
}

impl Child {
    pub fn mac(&self) -> u32 {
        self.mac
    }
    #[cfg(target_arch = "x86_64")]
    pub(crate) fn line(&self) -> &crate::peer::Line {
        &self.line
    }
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn exit_code(&self) -> Option<u32> {
        self.state().exit
    }
    pub fn image(&self) -> &str {
        &self.image
    }
    /// 现在怎么跑：在跑的问它自己，问不到的、结束了的是最后知道的
    pub fn look(&self) -> Look {
        self.ask(false)
    }
    /// `last`：问完就要结束它了
    fn ask(&self, #[cfg_attr(not(target_arch = "x86_64"), allow(unused_variables))] last: bool) -> Look {
        if self.exit_code().is_none() {
            // 不拿着状态锁问：那边可能正要结束，收尾线程要这把锁
            #[cfg(target_arch = "x86_64")]
            let asked = crate::peer::ask_about(self.mac, last);
            // 别的架构上没有套接字那一头，只有最后知道的
            #[cfg(not(target_arch = "x86_64"))]
            let asked: Option<(Look, String, Spent)> = None;
            let mut state = self.state();
            // 问的当口交回来了退出码的，那时一起交的才是最后的
            if let (Some((look, _, spent)), None, None) = (asked, state.exit, state.reported) {
                (state.look, state.spent) = (look, spent);
            }
        }
        self.state().look
    }
    /// 结束了以后换的（[`base_nt::process::Process::keep_look`]）
    pub fn keep_look(&self, look: Look) {
        self.state().look = look;
    }
    /// 结束了的一共用过多少
    pub fn spent(&self) -> Option<Spent> {
        let state = self.state();
        state.exit.map(|_| state.spent)
    }
    /// 什么时候开始、结束的，用了多少 CPU
    pub fn times(&self) -> base_nt::process::Times {
        let ended = self.state().times;
        ended.unwrap_or_else(|| self.times_now(0))
    }
    fn times_now(&self, exited: u64) -> base_nt::process::Times {
        let (kernel, user) = crate::times::cpu_of(self.mac).unwrap_or_default();
        base_nt::process::Times { created: self.created, exited, kernel, user }
    }
    /// 结束它（`NtTerminateProcess`）：退出码记成 `code`，Mac 进程用 SIGKILL 结束，收尾线程照常收。已经结束的答 C000010A。
    /// 拿着状态锁看、发信号：收尾在同一把锁里才真的收（[`reap`]），所以信号只会发给还是它的进程号。
    pub fn end(&self, code: u32) -> Result<(), Status> {
        let pid = self.mac as libc::pid_t;
        // SIGKILL 以后它没机会交回最后的样子，也没机会把看不见的控制台交给接着的人（conkill.c），先问一次
        self.ask(true);
        self.state().request_end(code, || {
            // 已经自己结束了、只等收尾：和交回了退出码一样，算已经结束
            if has_exited(pid) {
                return Err(Status::PROCESS_IS_TERMINATING);
            }
            // 安全：只发给自己开的、还没收尾的进程
            match unsafe { libc::kill(pid, libc::SIGKILL) } {
                0 => Ok(()),
                _ => Err(Status::UNSUCCESSFUL),
            }
        })
    }
}

/// 开好的子进程：进程，和它的主线程在这边的替身（挂起一次，恢复到 0 时让那边跑）。
pub struct Created {
    pub process: Arc<Child>,
    pub thread: Arc<base_nt::thread::Thread>,
}

/// 合成输入的脚本（测试用，ADR 0272）给子进程哪一份：自己的那份（`KEAINIE_BASE_FAKE_INPUT`）不给，
/// `KEAINIE_BASE_FAKE_INPUT_CHILD` 给了的当子进程自己的脚本，再往下的孙进程就没有了（里程碑 M2：7zFM 压缩时另开 7zG.exe，
/// 两个进程各点各的窗口）。答子进程的这两个变量：`Some` 设成它，`None` 去掉
fn fake_input_for_child(child_script: Option<std::ffi::OsString>) -> [(&'static str, Option<std::ffi::OsString>); 2] {
    [("KEAINIE_BASE_FAKE_INPUT", child_script), ("KEAINIE_BASE_FAKE_INPUT_CHILD", None)]
}

/// 开另一个底座进程时，它的 Mac 环境变量里哪些和自己的不一样
pub(crate) fn settle_environment(command: &mut std::process::Command) {
    // ADR 0320：父进程给的环境块已经定好，另开的系统程序也不用管理器给首进程的设置。
    command.env_remove(crate::configured::CONFIGURED);
    for (name, value) in fake_input_for_child(std::env::var_os("KEAINIE_BASE_FAKE_INPUT_CHILD")) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    // 剪贴板用自己起名的那块的，子进程也用它：上面去掉了的变量不会让子进程去碰用户的剪贴板
    if let Some((name, value)) = crate::cocoa::pasteboard::for_child(crate::cocoa::pasteboard::board()) {
        command.env(name, value);
    }
}

/// 跑起来、装好了的子进程，和它交过来的
struct Started {
    process: std::process::Child,
    channel: UnixStream,
    ready: Ready,
}

struct NotStarted {
    status: Status,
    /// 可执行文件自己没跑起来，和要开的程序没关系：换一个可执行文件可能就行
    never_ran: bool,
}

/// ADR 0211、0399。通道和继承的句柄连续摆在 3 号起，最后才放在途锁。另开的服务管理器只有最后一项。
/// 父进程这份打开留到 spawn 回来，失败也随它放掉。没有共享表的单进程退路仍用原来的命令行。
pub(crate) fn spawn(command: std::process::Command, moves: Vec<(i32, i32)>) -> io::Result<std::process::Child> {
    let pending = crate::shared::already_open().map(|table| table.pending_child()).transpose()?;
    spawn_with(command, moves, pending)
}

fn spawn_with(
    mut command: std::process::Command,
    mut moves: Vec<(i32, i32)>,
    pending: Option<std::fs::File>,
) -> io::Result<std::process::Child> {
    command.env_remove(crate::shared::arrival::FLAG);
    if let Some(file) = &pending {
        command.env(crate::shared::arrival::FLAG, "1");
        moves.push((file.as_raw_fd(), CHANNEL_FD + moves.len() as i32));
    }
    if moves.is_empty() {
        return command.spawn();
    }
    let above = moves.iter().map(|&(from, to)| from.max(to)).max().unwrap_or(CHANNEL_FD) + 1;
    let mut temporary = vec![0; moves.len()];
    // 安全：fork 以后、exec 以前只调 fcntl、dup2（异步信号安全），不分配内存（两个表在 fork 以前就备好了）。
    // 临时复制的带着 CLOEXEC、原来的 fd 也带着，exec 时自己关；dup2 放好的不带，子进程拿得到
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(move || {
            for (&(from, _), copy) in moves.iter().zip(temporary.iter_mut()) {
                *copy = libc::fcntl(from, libc::F_DUPFD_CLOEXEC, above);
                if *copy == -1 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            for (&(_, to), &copy) in moves.iter().zip(temporary.iter()) {
                if libc::dup2(copy, to) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    command.spawn()
}

/// 拿 `executable` 开一个底座跑 `programs`（ntdll.dll、程序），等它装好
fn begin(
    executable: &Path,
    programs: [&Path; 2],
    launch: &Launch,
    inherited: &[BorrowedFd],
) -> Result<Started, NotStarted> {
    let failed = |status| NotStarted { status, never_ran: false };
    let (mut parent, child_end) = UnixStream::pair().map_err(|_| failed(Status::INSUFFICIENT_RESOURCES))?;
    let mut command = std::process::Command::new(executable);
    command.arg("--child").args(programs);
    settle_environment(&mut command);
    // 通道放到 3 号，继承的从 4 号起。要放的号码上可能正是另一个要挪的 fd，所以先都复制到最大的号码上面，再放到位
    let mut moves = vec![(child_end.as_raw_fd(), CHANNEL_FD)];
    moves.extend(inherited.iter().zip(FIRST_INHERITED_FD..).map(|(fd, to)| (fd.as_raw_fd(), to)));
    // ADR 0356：孩子报到后，父程序才开的第一扇窗口也算。先留给它认亲的记号。
    if let Some(table) = crate::shared::already_open() {
        table.before_child(std::process::id());
    }
    let mut process =
        spawn(command, moves).map_err(|_| NotStarted { status: Status::INSUFFICIENT_RESOURCES, never_ran: true })?;
    drop(child_end);
    let mut fail = |why: NotStarted| {
        let _ = process.kill();
        let _ = process.wait();
        Err(why)
    };
    let gone = NotStarted { status: Status::UNSUCCESSFUL, never_ran: true };
    if send(&mut parent, START, &launch.encode()).is_err() {
        return fail(gone);
    }
    let _ = parent.set_read_timeout(Some(READY_WITHIN));
    let ready = match receive(&mut parent) {
        Ok(Some((READY, body))) => match Ready::decode(&body) {
            Some(ready) => ready,
            None => return fail(failed(Status::UNSUCCESSFUL)),
        },
        Ok(Some((FAIL, body))) => return fail(failed(Status(u32_at(&body, 0).unwrap_or(Status::UNSUCCESSFUL.0)))),
        // 一个字没说就断了：系统没让它跑（开不成的会说为什么，见 [`report_failure`]）
        Ok(None) => return fail(gone),
        // 没装好就断了、超时、乱了：算没开成
        _ => return fail(failed(Status::UNSUCCESSFUL)),
    };
    let _ = parent.set_read_timeout(None);
    Ok(Started { process, channel: parent, ready })
}

/// 开一个子进程跑 `exe`（Mac 路径）。等它装好才返回。它在 Mac 上的当前文件夹和这个进程一样：
/// 程序看到的当前文件夹是 `launch` 里的，底座找文件不看 Mac 的。
/// `inherited` 是 `launch.handles` 里带 fd 的那些的 fd，在子进程里放到 [`FIRST_INHERITED_FD`] 起（ADR 0211「后来」）。
pub fn create(ntdll: &Path, exe: &Path, launch: &Launch, inherited: &[BorrowedFd]) -> Result<Created, Status> {
    if inherited.len() != with_fds(launch) {
        return Err(Status::INVALID_PARAMETER);
    }
    let base = crate::shells::original().map_err(|_| Status::UNSUCCESSFUL)?;
    let shell = crate::shells::executable_for(exe).map_err(|_| Status::UNSUCCESSFUL)?;
    let started = match begin(&shell, [ntdll, exe], launch, inherited) {
        // 壳刚好被挪走、系统不让它跑：程序坞里没有名字也比开不了好
        Err(NotStarted { never_ran: true, .. }) if shell != base => begin(&base, [ntdll, exe], launch, inherited),
        started => started,
    };
    let Started { mut process, channel: parent, ready } = started.map_err(|why| why.status)?;
    let Ready { id, thread, start, teb, peb } = ready;
    let created =
        crate::times::started(process.id()).unwrap_or_else(|| base_nt::info::system_time(std::time::SystemTime::now()));
    let state = Mutex::new(State { look: launch.look, ..State::default() });
    let child = Arc::new(Child {
        id,
        peb,
        parent: launch.parent,
        mac: process.id(),
        created,
        image: launch.image.clone(),
        state,
        #[cfg(target_arch = "x86_64")]
        line: Default::default(),
    });
    let gate = parent.try_clone().map_err(|_| Status::INSUFFICIENT_RESOURCES);
    let mut gate = match gate {
        Ok(gate) => gate,
        Err(status) => {
            let _ = process.kill();
            let _ = process.wait();
            return Err(status);
        }
    };
    let thread = Arc::new(base_nt::thread::Thread::elsewhere(
        base_nt::thread::Main { process: id, id: thread.into(), start, teb },
        Box::new(move |token| {
            // 那边已经没了的话写不进去，收尾线程会照常收
            let _ = send(&mut gate, RUN, &token.map_or_else(Vec::new, |token| token.encode()));
        }),
    ));
    thread.keep_gate();
    #[cfg(target_arch = "x86_64")]
    crate::peer::threads::know(&thread);
    {
        let mut children = CHILDREN.lock().unwrap_or_else(PoisonError::into_inner);
        children.retain(|child| child.strong_count() > 0);
        children.push(Arc::downgrade(&child));
    }
    LIVE.fetch_add(1, Ordering::AcqRel);
    let (reaped, main) = (Arc::clone(&child), Arc::clone(&thread));
    std::thread::spawn(move || reap(parent, process, &reaped, &main));
    Ok(Created { process: child, thread })
}

/// 收尾：读到 EXIT 或者断开，等 Mac 进程结束，再把退出码记上、叫醒等它的。
fn reap(mut channel: UnixStream, mut process: std::process::Child, child: &Child, main: &base_nt::thread::Thread) {
    // 读到 EXIT 就不再等断开：同时开两个子进程时，通道的一端可能在设好 CLOEXEC 以前被另一个子进程继承，
    // 那样要等到那个子进程也结束才断开
    while let Ok(Some((kind, body))) = receive(&mut channel) {
        if kind == EXIT {
            if let Some(code) = u32_at(&body, 0) {
                let mut state = child.state();
                state.reported.get_or_insert(code);
                let mut last = Fields(&body[4..]);
                if let (Some(look), Some(spent)) = (last.look(), last.spent()) {
                    (state.look, state.spent) = (look, spent);
                }
            }
            break;
        }
    }
    // 先等它结束但不收（WNOWAIT）：收之前进程号一直是它的。真收（`wait`，这时马上回来）和定退出码在状态锁里，
    // 和结束请求排着队：收完以后来的结束请求答 C000010A，不会把信号发给拿到这个进程号的别人（Codex T-224）
    wait_without_reaping(process.id() as libc::pid_t);
    let times = child.times_now(base_nt::info::system_time(std::time::SystemTime::now()));
    let code = {
        let mut state = child.state();
        state.times = Some(times);
        let status = process.wait();
        use std::os::unix::process::ExitStatusExt;
        let mac = status.as_ref().ok().and_then(|status| status.code().or_else(|| stopped_by(status.signal()?)));
        if state.ended_with.is_none() && state.reported.is_none() && crate::verbose() {
            eprintln!("底座：子进程 {} 没交回退出码就结束了（Mac 的退出状态 {status:?}）", child.id);
        }
        state.finish(mac)
    };
    // 没人可问了：句柄还开着也不占着连接
    #[cfg(target_arch = "x86_64")]
    child.line.hang_up();
    // 它没来得及删的先删掉，再叫醒等它的（真 Windows 的 xgone.c 的 killed）；没来得及收的窗口、交的前台也是
    crate::files::process_gone(process.id(), child.created);
    #[cfg(target_arch = "x86_64")]
    crate::front::process_gone(process.id());
    // 先叫醒（`ended_elsewhere` 里有一次）再减「还有几个子进程」：一直等的看到一个也不剩时，世代一定已经变了，
    // 会再看一次自己等的东西（`NtWaitForSingleObject` 的 nobody_can_signal）。减完再叫一次，让还在等的重新判断
    // 作业先数清楚，再叫醒等这个进程的
    #[cfg(target_arch = "x86_64")]
    crate::jobs::settle();
    main.ended_elsewhere(code);
    LIVE.fetch_sub(1, Ordering::AcqRel);
    base_nt::wait::changed();
}

/// 等子进程结束，但不收（`waitid` 带 WNOWAIT，macOS 的 waitid(2)）。被信号打断就再等；别的错误就不等了，交给后面的 `wait`。
fn wait_without_reaping(pid: libc::pid_t) {
    loop {
        // 安全：info 是自己的
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let done = unsafe { libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT) };
        if done == 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return;
        }
    }
}

/// 子进程已经结束、还没收（不等，也不收）
fn has_exited(pid: libc::pid_t) -> bool {
    // 安全：info 是自己的
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let done = unsafe {
        libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT)
    };
    done == 0 && info.si_pid == pid
}

/// 子进程这边：从 3 号 fd 拿到的通道。拿到以后标上 CLOEXEC，再开的子进程不继承它。
static CHANNEL: OnceLock<Mutex<UnixStream>> = OnceLock::new();

/// `launch.handles` 里有几个带 fd 的
fn with_fds(launch: &Launch) -> usize {
    let extra = match launch.pseudo {
        0 => 0,
        1..=3 => 1,
        _ => 4,
    };
    launch.handles.iter().filter(|inherited| inherited.what.has_fd()).count() + extra
}

/// 子进程开头调：接上通道、读 START，拿到父进程交过来的 fd（`launch.handles` 里带 fd 的一项一个，ADR 0211「后来」）。
pub fn take_channel() -> std::io::Result<(Launch, Vec<OwnedFd>)> {
    // 安全：父进程在 exec 以前把通道放在 3 号；只拿一次
    let mut channel = unsafe { UnixStream::from_raw_fd(CHANNEL_FD) };
    // 安全：只改这个 fd 的标志
    unsafe { libc::fcntl(CHANNEL_FD, libc::F_SETFD, libc::FD_CLOEXEC) };
    let launch = match receive(&mut channel)? {
        Some((START, body)) => Launch::decode(&body),
        _ => None,
    };
    let launch = launch
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, crate::texts::say!("base.child.start")))?;
    let fds = (FIRST_INHERITED_FD..).take(with_fds(&launch)).map(|fd| {
        // 安全：父进程在 exec 以前把它们放在这里，每个只拿一次；没开着的 fcntl 答 EBADF，不拿
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } == -1 {
            return Err(std::io::Error::last_os_error());
        }
        // 安全：同上，是开着的
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    });
    let fds = fds.collect::<std::io::Result<Vec<OwnedFd>>>()?;
    let _ = CHANNEL.set(Mutex::new(channel));
    Ok((launch, fds))
}

/// 是不是父进程开的子进程（拿到了通道）。
pub fn is_child() -> bool {
    CHANNEL.get().is_some()
}

/// 子进程装好了说的：进程号、主线程号，主线程从哪开始、TEB 在哪，PEB 在哪。
/// 父进程拿着主线程的句柄问得到 TEB 和起点（真 Windows：twenty/dbg6.c 的「主线程」）；调试器靠 TEB 找到程序装在哪
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ready {
    pub id: u32,
    pub thread: u32,
    pub start: u64,
    pub teb: u64,
    pub peb: u64,
}

impl Ready {
    fn encode(&self) -> Vec<u8> {
        let mut body = [self.id.to_le_bytes(), self.thread.to_le_bytes()].concat();
        body.extend([self.start, self.teb, self.peb].into_iter().flat_map(u64::to_le_bytes));
        body
    }
    fn decode(body: &[u8]) -> Option<Ready> {
        let wide = |at| Some(u64::from(u32_at(body, at + 4)?) << 32 | u64::from(u32_at(body, at)?));
        Some(Ready { id: u32_at(body, 0)?, thread: u32_at(body, 4)?, start: wide(8)?, teb: wide(16)?, peb: wide(24)? })
    }
}

/// 子进程这边：装好了，告诉父进程，等它放行（RUN）。父进程没了就跟着结束。
/// 不是子进程就马上返回。答的是主线程开始时冒充着的令牌（父进程趁它挂着时给的，文档「SetThreadToken」）
pub fn ready_and_wait(ready: Ready) -> Option<base_nt::token::Token> {
    let channel = CHANNEL.get()?;
    let body = ready.encode();
    let mut reader = {
        let mut channel = channel.lock().unwrap_or_else(PoisonError::into_inner);
        if send(&mut *channel, READY, &body).is_err() {
            give_up();
        }
        match channel.try_clone() {
            Ok(reader) => reader,
            Err(_) => give_up(),
        }
    };
    loop {
        match receive(&mut reader) {
            Ok(Some((RUN, body))) if body.is_empty() => return None,
            Ok(Some((RUN, body))) => return Some(base_nt::token::Token::decode(&body).unwrap_or_else(|| give_up())),
            Ok(Some(_)) => continue,
            // 父进程没放行就没了（它被结束、它取消了）：不跑
            _ => give_up(),
        }
    }
}

/// 没装成时告诉父进程的状态码：照 NtCreateSection 的（`base_nt::image::status_of`），别的没问过。
pub fn status_of(error: &crate::load::Error) -> Status {
    use crate::load::Error;
    match error {
        Error::Image(e) => base_nt::image::status_of(e.clone()),
        Error::Status(status) => *status,
        // ADR 0318、0391：宿主账本故障，沿用同一环境记账失败的状态。
        Error::Registry(_) => Status::REGISTRY_IO_FAILED,
        Error::File(_, e) if e.kind() == std::io::ErrorKind::NotFound => Status::OBJECT_NAME_NOT_FOUND,
        Error::File(..) => Status::ACCESS_DENIED,
        _ => Status::UNSUCCESSFUL,
    }
}

/// 子进程这边：父进程没了、通道坏了，程序还没开始跑，直接结束（不交退出码，也没人收）。
fn give_up() -> ! {
    // 安全：不再回来；用 _exit 不跑 Mac 这边的收尾函数，和 `run::exit_now` 一样
    unsafe { libc::_exit(1) }
}

/// 子进程这边：没装成，告诉父进程为什么。
pub fn report_failure(status: Status) {
    if let Some(channel) = CHANNEL.get() {
        let mut channel = channel.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = send(&mut *channel, FAIL, &status.0.to_le_bytes());
    }
}

/// 子进程这边：要结束了，交回完整的退出码。不是子进程就什么都不做。
pub fn report_exit(code: u32) {
    if let Some(channel) = CHANNEL.get() {
        // 别的线程可能正拿着锁在写（很少）：拿不到就不等，父进程会按 Mac 的退出码收。
        // fail-fast 在信号处理里走到这里（ADR 0265）：消息在栈上拼好，不申请内存，和 send 拼的一样
        if let Ok(mut channel) = channel.try_lock() {
            let _ = channel.write_all(&exit_message(code, base_nt::tuning::PROCESS.look(), crate::usage::spent()));
        }
    }
}

/// 交回退出码的那条消息：种类、长度、[`last_words`]（和 [`send`] 拼的一样）
fn exit_message(code: u32, look: Look, spent: Spent) -> [u8; 5 + LAST] {
    let mut message = [0u8; 5 + LAST];
    message[0] = EXIT;
    message[1..5].copy_from_slice(&(LAST as u32).to_le_bytes());
    message[5..].copy_from_slice(&last_words(code, look, spent));
    message
}

/// [`last_words`] 多长：退出码 4 个字节，后面十个 8 字节的
pub(crate) const LAST: usize = 84;

/// 结束时说的：退出码、怎么跑、一共用过多少。信号处理里也拼，不申请内存
pub(crate) fn last_words(code: u32, look: Look, spent: Spent) -> [u8; LAST] {
    let mut words = [0u8; LAST];
    words[..4].copy_from_slice(&code.to_le_bytes());
    let numbers = look.to_words().into_iter().chain(spent.to_words());
    for (place, number) in words[4..].as_chunks_mut::<8>().0.iter_mut().zip(numbers) {
        place.copy_from_slice(&number.to_le_bytes());
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carried::What;

    // ADR 0399：真 exec 后再查。只在单独的验收家里运行，本进程没有进程号锁。
    // 0 是服务入口，1 是只有通道，5 再带四份打开。用文件长度查每份都在原位。
    #[cfg(target_arch = "x86_64")]
    #[test]
    #[ignore = "在沙盒外用临时家验跨进程的 fd 和在场锁"]
    fn arrival_across_exec() -> io::Result<()> {
        use crate::shared::{arrival, table_in, Shared};
        let dir = std::env::temp_dir().join(format!("handoff-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let parent = Shared::open(&table_in(&dir))?;
        for count in [0, 1, 5] {
            let mut command = std::process::Command::new(std::env::current_exe()?);
            command
                .args(["--ignored", "--exact", "child::tests::arrival_received", "--test-threads=1"])
                .env("KEAINIE_BASE_HOME", &dir)
                .env("KEAINIE_TEST_FD_COUNT", count.to_string());
            let files = (0..count)
                .map(|i| {
                    let file = std::fs::File::create_new(dir.join(format!("input-{count}-{i}")))?;
                    file.set_len(i + 1)?;
                    Ok(file)
                })
                .collect::<io::Result<Vec<_>>>()?;
            let moves = files.iter().rev().zip(CHANNEL_FD..).map(|(file, to)| (file.as_raw_fd(), to)).collect();
            let mut child = spawn_with(command, moves, Some(parent.pending_child()?))?;
            assert!(child.wait()?.success());
            assert_eq!(std::fs::read(dir.join("received"))?, count.to_le_bytes());
            std::fs::remove_file(dir.join("received"))?;
            assert!(!arrival::busy(&dir, None)?);
        }
        let missing = std::process::Command::new(dir.join("missing"));
        assert!(spawn_with(missing, Vec::new(), Some(parent.pending_child()?)).is_err());
        assert!(!arrival::busy(&dir, None)?);
        std::fs::remove_dir_all(dir)
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    #[ignore = "仅由 arrival_across_exec 调用"]
    fn arrival_received() -> io::Result<()> {
        use crate::shared::{arrival, shared, Present};
        let Some(count) = std::env::var("KEAINIE_TEST_FD_COUNT").ok().and_then(|n| n.parse::<u64>().ok()) else {
            return Ok(());
        };
        assert!(matches!(count, 0 | 1 | 5));
        let dir = crate::run::base_folder().map_err(|_| io::ErrorKind::InvalidInput)?;
        let fd = CHANNEL_FD + count as i32;
        let reservation = arrival::take(fd)?.ok_or(io::ErrorKind::NotFound)?;
        assert!(arrival::take(fd)?.is_none(), "再次启动不应再收");
        // 安全：只查本次交来的描述符。
        assert_eq!(unsafe { libc::fcntl(reservation.as_raw_fd(), libc::F_GETFD) }, libc::FD_CLOEXEC);
        for i in 0..count {
            let mut info = std::mem::MaybeUninit::<libc::stat>::uninit();
            // 安全：只询问文件长度，fstat 成功才读结果。
            assert_eq!(unsafe { libc::fstat(CHANNEL_FD + i as i32, info.as_mut_ptr()) }, 0);
            // 安全：上一句已确认填好。
            assert_eq!(unsafe { info.assume_init() }.st_size as u64, count - i);
        }
        assert!(arrival::busy(&dir, None)?);
        assert!(Present::at(&dir).everyone().is_empty());
        shared().ok_or(io::ErrorKind::NotFound)?.here()?;
        drop(reservation);
        assert_eq!(Present::at(&dir).everyone(), [std::process::id()]);
        std::fs::write(dir.join("received"), count.to_le_bytes())
    }

    /// 在栈上拼的退出消息和 send 拼的一字不差，receive 读得回来
    #[test]
    fn a_child_gets_only_the_script_meant_for_it() {
        let given = fake_input_for_child(Some("b.txt".into()));
        assert_eq!(given[0], ("KEAINIE_BASE_FAKE_INPUT", Some("b.txt".into())));
        assert_eq!(given[1], ("KEAINIE_BASE_FAKE_INPUT_CHILD", None), "孙进程没有");
        assert_eq!(fake_input_for_child(None)[0], ("KEAINIE_BASE_FAKE_INPUT", None), "自己的那份不给");
    }

    #[test]
    fn the_exit_message_is_what_send_would_write() {
        let mut sent = Vec::new();
        let look = Look::NEW.with_class(base_nt::tuning::CLASS_IDLE).unwrap();
        let spent = Spent { resident_peak: 1 << 40, faults: 2, traffic: [3, 4, 5, 6, 7, 8] };
        send(&mut sent, EXIT, &Body::default().number(0xC000_0409).look(look).spent(spent).0).unwrap();
        assert_eq!(exit_message(0xC000_0409, look, spent).as_slice(), sent.as_slice());
        let (kind, body) = receive(&mut sent.as_slice()).unwrap().unwrap();
        let mut last = Fields(&body[4..]);
        assert_eq!((kind, u32_at(&body, 0)), (EXIT, Some(0xC000_0409)));
        assert_eq!((last.look(), last.spent()), (Some(look), Some(spent)));
    }

    /// Codex T-224：那边交回了完整的退出码以后，迟到的结束请求不能把它盖掉
    #[test]
    fn a_late_end_request_never_replaces_the_reported_code() {
        let mut state = State { reported: Some(0x1234_5600), ..State::default() };
        let mut asked = false;
        assert_eq!(
            state.request_end(7, || {
                asked = true;
                Ok(())
            }),
            Err(Status::PROCESS_IS_TERMINATING)
        );
        assert!(!asked, "已经交回退出码的不再发信号");
        assert_eq!(state.finish(Some(0)), 0x1234_5600);
    }

    #[test]
    fn an_accepted_end_request_gives_the_code() {
        let mut state = State::default();
        assert_eq!(state.request_end(7, || Ok(())), Ok(()));
        // 信号到之前那边刚好交回了退出码：结束请求先受理，照它给的
        state.reported = Some(0x1234_5600);
        assert_eq!(state.finish(None), 7);
        assert_eq!(state.request_end(8, || Ok(())), Err(Status::PROCESS_IS_TERMINATING));
    }

    #[test]
    fn a_refused_end_request_leaves_nothing_behind() {
        let mut state = State::default();
        assert_eq!(state.request_end(7, || Err(Status::PROCESS_IS_TERMINATING)), Err(Status::PROCESS_IS_TERMINATING));
        assert_eq!(state.ended_with, None);
        assert_eq!(state.request_end(9, || Ok(())), Ok(()), "没受理的不算结束过，下一次照常");
        assert_eq!(state.finish(None), 9);
    }

    #[test]
    fn after_the_end_nothing_changes() {
        let mut state = State::default();
        assert_eq!(state.finish(Some(3)), 3);
        let mut asked = false;
        assert_eq!(
            state.request_end(7, || {
                asked = true;
                Ok(())
            }),
            Err(Status::PROCESS_IS_TERMINATING)
        );
        assert!(!asked, "收完尾的进程号可能给了别人，不能再发信号");
        assert_eq!(state.exit, Some(3));
    }

    #[test]
    fn without_a_report_the_mac_code_is_used_and_never_zero() {
        assert_eq!(State::default().finish(Some(0)), 1);
        assert_eq!(State::default().finish(Some(42)), 42);
        assert_eq!(State::default().finish(None), u32::MAX);
        assert_eq!(State::default().finish(stopped_by(libc::SIGKILL)), 0xC000_013A);
        assert_eq!(State::default().finish(stopped_by(libc::SIGSEGV)), u32::MAX);
    }

    #[test]
    fn launch_survives_the_channel_exactly() {
        let launch = Launch {
            image: r"Z:\tmp\probe.exe".into(),
            directory: r"Z:\tmp\有 空格\".into(),
            command_line: "\"Z:\\tmp\\probe.exe\" spawn line \"two words\" 雪 \"\"".into(),
            environment: vec!["KEAINIE_SPAWN=雪".into(), "=C:=C:\\".into(), String::new()],
            desktop: r"WinSta0\另一个".into(),
            startup: Startup {
                numbers: [1, 2, 3, 4, 5, 6, 7, 8, u32::MAX],
                title: "标题".into(),
                desktop: "另一个".into(),
                shell: "x".into(),
                libraries: r"D:\库".into(),
                runtime: vec![0, 255, 1],
            },
            standard: [0x1c, 0, 0xffff_ffff_ffff_fff4],
            console: 0xffff_ffff_ffff_fffe,
            pseudo: 1,
            oem: 0,
            token: base_nt::token::Token::this_process().encode(),
            parent: 2004,
            errors: 0x8001,
            look: Look::NEW.with_class(base_nt::tuning::CLASS_BELOW_NORMAL).unwrap(),
            handles: vec![
                Inherited {
                    handle: 0x1c,
                    access: 0x12_0089,
                    protect: false,
                    what: Carried {
                        what: What::File(crate::files::Passed {
                            keeps_position: true,
                            root: false,
                            pipe: None,
                            socket: None,
                            guarded: true,
                            hides_links: false,
                            link: None,
                            leaves: Some((5 << 32 | 6, 7)),
                            console: None,
                            stream: None,
                        }),
                        security: Vec::new(),
                    },
                },
                Inherited {
                    handle: 0x40,
                    access: 0x1F_0003,
                    protect: true,
                    what: Carried {
                        what: What::Event(base_nt::shared::Shared { index: 3, serial: 4 }),
                        security: vec![1, 0, 0, 0x80],
                    },
                },
            ],
        };
        assert_eq!(Launch::decode(&launch.encode()), Some(launch.clone()));
        let mut bytes = launch.encode();
        bytes.push(0);
        assert_eq!(Launch::decode(&bytes), None, "多出来的不收");
        assert_eq!(Launch::decode(&launch.encode()[..10]), None, "短了不收");
    }

    #[test]
    fn frames_survive_short_reads_and_tell_a_clean_end_from_a_cut() {
        let mut wire = Vec::new();
        send(&mut wire, EXIT, &0x1234_5600u32.to_le_bytes()).unwrap();
        send(&mut wire, RUN, &[]).unwrap();
        // 一次只给一个字节
        struct Trickle(Vec<u8>, usize);
        impl Read for Trickle {
            fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                if self.1 >= self.0.len() || out.is_empty() {
                    return Ok(0);
                }
                out[0] = self.0[self.1];
                self.1 += 1;
                Ok(1)
            }
        }
        let mut from = Trickle(wire.clone(), 0);
        assert_eq!(receive(&mut from).unwrap(), Some((EXIT, 0x1234_5600u32.to_le_bytes().to_vec())));
        assert_eq!(receive(&mut from).unwrap(), Some((RUN, vec![])));
        assert_eq!(receive(&mut from).unwrap(), None);
        // 读到一半断了：是错误，不是「关了」
        let mut cut = Trickle(wire[..3].to_vec(), 0);
        assert!(receive(&mut cut).is_err());
    }
}
