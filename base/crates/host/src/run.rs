// SPDX-License-Identifier: LGPL-2.1-or-later
//! 装好一个 exe，从它的入口开始执行，到它结束为止（第 ① 关）。
//!
//! 走的是近路（ADR 0133）：不经过 ntdll.dll 自己的启动流程，exe 导入的函数由这里直接接上，只认 ntdll.dll。
//! exe 和 ntdll.dll 照程序自己映射 exe、dll 的同一条路放进内存表（ADR 0139），PEB、TEB、启动参数也从内存表要（ADR 0140），程序查得到。
//!
//! 第 ② 关要走 ntdll.dll 自己的启动流程（ADR 0162，[`run_in_ntdll`]）：底座只放 exe 和 ntdll.dll，从 `LdrInitializeThunk` 进去，
//! 装 dll、接导入、跑初始化都由 ntdll.dll 的装载器做。能跑通以后它成为默认，近路删掉。

use crate::bundled::Bundled;
use crate::calls::Calls;
use crate::child::Inherited;
use crate::files::{self, MacFile};
use crate::load::{self, Error};
use crate::pages::MacPages;
use crate::thread::{Process, Thread};
use base_nt::console;
use base_nt::handles::{Handle, HandleFlags, Lent, Opened};
use base_nt::process::{self, mac_exit_code, ThisProcess};
use base_nt::registry::Registry;
use base_nt::remote::{Outcome, Parcel};
use base_nt::start::Start;
use base_nt::{Host, Object, Status};
use base_pe::{Image, DIR_TLS, FILE_DLL};
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::ffi::c_void;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::Path;
use std::sync::Arc;

/// 真的在跑的进程用到的 Mac 这边的东西。
pub struct Mac;

impl Host for Mac {
    type File = MacFile;
    type Process = MacProcess;
    type Pages = MacPages;
}

/// 进程句柄能指的：这个进程自己（复制当前进程的伪句柄得来的，ADR 0171），它开的子进程（ADR 0211），
/// 和别的底座进程（按进程号打开的、别的进程交过来的，[`crate::peer`]）
pub enum MacProcess {
    This,
    Child(Arc<crate::child::Child>),
    Other(Arc<crate::peer::Other>),
}

impl process::Process for MacProcess {
    fn is_this_process(&self) -> bool {
        matches!(self, MacProcess::This)
    }
    fn id(&self) -> u32 {
        match self {
            MacProcess::This => process::this_id(),
            MacProcess::Child(child) => child.id,
            MacProcess::Other(other) => other.id(),
        }
    }
    fn exit_code(&self) -> Option<u32> {
        match self {
            MacProcess::This => None,
            MacProcess::Child(child) => child.exit_code(),
            MacProcess::Other(other) => other.exit_code(),
        }
    }
    fn parent(&self) -> u32 {
        match self {
            MacProcess::This => process::parent_id(),
            MacProcess::Child(child) => child.parent,
            MacProcess::Other(other) => other.parent(),
        }
    }
    fn peb(&self) -> u64 {
        match self {
            MacProcess::This => 0,
            MacProcess::Child(child) => child.peb,
            MacProcess::Other(other) => other.peb(),
        }
    }
    fn look(&self) -> base_nt::tuning::Look {
        match self {
            MacProcess::This => base_nt::tuning::PROCESS.look(),
            MacProcess::Child(child) => child.look(),
            MacProcess::Other(other) => other.look(),
        }
    }
    fn spent(&self) -> Option<base_nt::info::Spent> {
        match self {
            MacProcess::This => None,
            MacProcess::Child(child) => child.spent(),
            MacProcess::Other(other) => other.spent(),
        }
    }
    fn keep_look(&self, look: base_nt::tuning::Look) {
        match self {
            MacProcess::This => {}
            MacProcess::Child(child) => child.keep_look(look),
            MacProcess::Other(other) => other.keep_look(look),
        }
    }
    fn image(&self) -> Option<String> {
        match self {
            MacProcess::This => None,
            MacProcess::Child(child) => Some(child.image().to_string()),
            MacProcess::Other(other) => Some(other.image().to_string()),
        }
    }
    fn image_by_id(id: u32) -> Option<String> {
        id.is_multiple_of(4).then(|| crate::peer::image_of(process::mac_from_id(id))).flatten()
    }
    fn end(&self, code: u32) -> Result<(), Status> {
        match self {
            // 自己也在要结束的作业里
            MacProcess::This => exit_now(code),
            MacProcess::Child(child) => child.end(code),
            MacProcess::Other(other) => other.end(code),
        }
    }
    fn times(&self) -> Option<process::Times> {
        match self {
            MacProcess::This => None,
            MacProcess::Child(child) => Some(child.times()),
            MacProcess::Other(other) => Some(other.times()),
        }
    }
    fn by_id(id: u32) -> Option<Self> {
        // 从程序看到的进程号换回 Mac 的（[`process::this_id`]）
        id.is_multiple_of(4).then(|| crate::peer::process(process::mac_from_id(id), None)).flatten()
    }
    fn this() -> Option<Self> {
        Some(MacProcess::This)
    }
    fn join_job(&self, job: u64, together: bool) -> Result<base_nt::job::Tie, Status> {
        crate::jobs::join(self, job, together)
    }
    fn token(&self) -> Result<base_nt::token::Token, Status> {
        match self {
            MacProcess::This => Err(Status::NOT_IMPLEMENTED),
            // 结束了的问不到了
            gone if gone.exit_code().is_some() => Err(Status::NOT_IMPLEMENTED),
            other if crate::jobs::mac_of(other) == crate::progman::MAC => crate::progman::token(),
            // nofront.c 只问映像名。桌面的主人是底座造的，不能拿同号的 Mac 进程当它。
            other if crate::jobs::mac_of(other) == crate::progman::DESKTOP_MAC => Err(Status::NOT_IMPLEMENTED),
            other => crate::peer::token(crate::jobs::mac_of(other)),
        }
    }
    fn security(&self) -> Option<&base_nt::security::Secured> {
        static MINE: base_nt::security::Secured = base_nt::security::Secured::new();
        // 别的进程的：在这里改了那边看不见，不收
        matches!(self, MacProcess::This).then_some(&MINE)
    }
    fn in_a_job(&self) -> Result<bool, Status> {
        crate::jobs::in_any(self)
    }
    fn current_job(class: u32, length: u32) -> Result<(Vec<u8>, bool), Status> {
        crate::jobs::current(class, length)
    }
    fn keep_job(job: &Arc<base_nt::job::Job<Self>>) {
        crate::jobs::keep(job);
    }
}

struct Current;

// Apple NSSystemClockDidChangeNotification：建窗口才订阅。回调不延长进程寿命。
static CLOCK_TARGET: std::sync::OnceLock<std::sync::Weak<Calls<Mac, Current>>> = std::sync::OnceLock::new();

pub(crate) fn clock_changed() {
    if let Some(calls) = CLOCK_TARGET.get().and_then(std::sync::Weak::upgrade) {
        calls.clock_changed();
    }
}

/// 别的进程往这个进程的句柄表里放、从里面拿
impl crate::peer::Owner for Calls<Mac, Current> {
    fn registry(&self) -> Option<&base_nt::registry::Registry> {
        Some(&self.registry)
    }
    fn handles(&self) -> &base_nt::handles::Handles<Object<Mac>> {
        &self.handles
    }
    fn close(&self, handle: Handle) -> Status {
        self.close_handle(handle)
    }
    fn peb(&self) -> u64 {
        self.this_process().peb
    }
    fn listed(&self) -> process::Listed {
        Calls::listed(self)
    }
    fn token(&self) -> Vec<u8> {
        self.token.encode()
    }
    fn images(&self) -> Vec<(u64, Vec<u16>)> {
        self.space.images().into_iter().map(|(at, path)| (at, self.nt_name(path.as_deref()))).collect()
    }
    fn image(&self) -> String {
        String::from_utf16_lossy(&self.image_path().unwrap_or_default())
    }
    fn asks_before_leaving(&self) -> bool {
        Calls::asks_before_leaving(self)
    }
    fn is_opening(&self) -> bool {
        Calls::is_opening(self)
    }
    fn ask_again(&self) {
        Calls::ask_again(self);
    }
    fn leave(self: Arc<Self>, hard: bool, last: bool, reason: base_nt::session::Reason) -> u64 {
        Calls::leave(self, hard, last, reason)
    }
    fn go_ahead(&self, caller: u64) {
        Calls::go_ahead(self, caller);
    }
    fn call_off(&self, caller: u64) {
        Calls::call_off(self, caller);
    }
    fn standing(&self) -> base_nt::session::Standing {
        Calls::standing(self)
    }
    fn run(&self, name: &str, parcel: Parcel, section: Option<Opened<Object<Mac>>>) -> Outcome {
        self.run_for_another(name, parcel, section)
    }
    fn frames(&self, hwnd: u32, line: std::os::unix::net::UnixStream) {
        if crate::cocoa::headless() {
            return;
        }
        let Some((port, key)) = crate::cocoa::relay::Port::listen() else { return };
        if crate::peer::send(&line, &key, None).is_ok() {
            self.receive_frames(hwnd, &line, port);
        }
    }
    fn look(&self, window: u32, whole: bool) -> Option<base_nt::view::View> {
        Calls::look(self, window, whole)
    }
    fn read_picture(&self, top: u32, r: base_nt::metrics::Rect, out: &mut [u32]) {
        self.give_picture(top, r, out);
    }
    fn read_layer(&self, top: u32, area: base_nt::metrics::Rect, out: &mut [u32]) {
        self.give_layer(top, area, out);
    }
    fn write_picture(&self, top: u32, r: base_nt::metrics::Rect, parts: &[base_nt::metrics::Rect], pixels: &[u32]) {
        self.take_strokes(top, r, parts, pixels);
    }
    fn pipes(&self) -> &crate::pipes::Pipes {
        &self.pipes
    }
}

impl ThisProcess for Current {
    fn end_other_threads(&self, code: u32) {
        crate::suspend::end_others(code);
    }

    fn exit(&self, code: u32) -> ! {
        exit_now(code)
    }
}

/// 整个进程马上结束，退出码照 Windows 的换成 Mac 的。
/// 用 _exit：exit 会执行 Mac 这边的收尾函数，别的线程这时可能拿着它们要的锁。
pub fn exit_now(code: u32) -> ! {
    crate::debug::process_ends(code);
    finish(code);
    // 安全：不再回来
    unsafe { libc::_exit(mac_exit_code(code).into()) }
}

/// 进程要没了：该告诉别人的都告诉，该收拾的收拾掉
pub(crate) fn finish(code: u32) {
    crate::calls::stage::stamp("程序退出");
    crate::calls::file_drop::content::finish();
    // 别的线程可能正在开子进程：从现在起不放行（作业，[`crate::jobs::place_new`]）
    crate::peer::leave();
    // 前台交给别的进程，自己的窗口从桌面上收掉
    crate::front::leave();
    // 等着它结束的人看到以前：关掉时要删的文件先删了；从这里起别的线程动不了名字
    let _still = crate::files::finish();
    crate::conpty::window::leave();
    // 是别的底座开的子进程：先把完整的退出码交回去（ADR 0211）
    crate::child::report_exit(code);
    crate::runtime_registry::finish(code);
    crate::peer::report_exit(code);
    crate::net::finish();
    crate::calls::stage::stamp("收尾完毕");
}

/// 执行 `exe`。`start` 里的三个句柄不用填：是这个 Mac 进程自己的标准输入、输出、错误。
///
/// 只有没能开始才返回；开始以后，这个 Mac 进程和程序一起结束，退出码也是它的（只留低 8 位，见 [`mac_exit_code`]）。
pub fn run(ntdll: &Path, exe: &Path, mut start: Start) -> Result<Infallible, Error> {
    if let Ok(folder) = base_folder() {
        files::remains::sweep(&folder);
        crate::pipes::sweep_names(&folder);
    }
    let head = load::Head::read(exe).map_err(|e| Error::File(exe.to_path_buf(), e))?;
    let image = head.image()?;
    if image.characteristics & FILE_DLL != 0 {
        return Err(Error::Unsupported("base.dll"));
    }
    if image.dirs[DIR_TLS].size != 0 {
        return Err(Error::Unsupported("base.tls"));
    }
    let calls = Arc::new(Calls::<Mac, Current>::new(Current, MacPages::new()?));
    // 两个 BaseNamedObjects 里的事件、互斥体、信号量几个进程共用（ADR 0288）
    if let Some(shelf) = crate::shared::named() {
        calls.share_names(shelf);
    }
    // Mac 窗口里的键盘鼠标由输入线程交给它（ADR 0272）；进程里只有这一个
    let weak = Arc::downgrade(&calls);
    let _ = CLOCK_TARGET.set(weak.clone());
    crate::mac_input::set_sink(move |input| {
        if let Some(calls) = weak.upgrade() {
            calls.mac_input(input);
        }
    });
    connect_sockets(&calls);
    connect_web(&calls);
    crate::calls::clipboard::start(&calls);
    calls.watch_faults();
    let ntdll_path = ntdll;
    let ntdll = load::place(&calls, ntdll, |_| Err(Error::Unsupported("base.imports")))?;
    calls.space.follow_exe(image.high_entropy(), image.large_address_aware());
    let module = load::place(&calls, exe, |import| load::from_ntdll(&ntdll, import))?;
    let entry = module.entry().ok_or(Error::Unsupported("base.no_entry"))?;

    standard_handles(&calls, &mut start, Some(console::SUBSYSTEM_CONSOLE), console::Start::Terminal)?;
    let (numbers, checked) = system_calls(ntdll_path, ntdll.system_calls()?)?;
    calls.set_wine_checked(checked);
    let mut process = Process::in_table(Arc::clone(&calls).by_number(numbers), Arc::clone(&calls) as _)?;
    calls.set_peb(process.peb() as u64);
    // 新老程序（ADR 0285）：系统度量、窗口框、SystemParametersInfo 跟着变
    base_nt::metrics::set_subsystem_version(image.subsystem_version.0);
    place_gdi(&calls, process.peb() as u64)?;
    process.set_start(&start, module.base() as *const u8, (image.stack_reserve, image.stack_commit))?;

    let thread = Thread::new(&process)?;
    // 主线程从 exe 的入口开始跑：查它的起始地址时给这个（NtQueryInformationThread/start_address_current）
    let main = Arc::new(base_nt::thread::Thread::new(entry));
    main.register();
    calls.idle().start(image.subsystem, main.id());
    let _main = main.enter();
    main.set_host(crate::times::this_mac_thread());
    crate::suspend::here(&main);
    // 安全：入口在刚放好的映像里，导入的函数都接上了，这条线程的数据块也备好了
    let entry: extern "win64" fn() -> u32 = unsafe { std::mem::transmute::<*const c_void, _>(entry as *const c_void) };
    let code = thread.windows(|| entry());
    // 入口返回，就是最后一条线程结束，进程的退出码是它的（文档「Terminating a Process」）
    calls.this.exit(code)
}

/// 套接字要底座做的两件事（[`crate::net::Hooks`]）：接到的连接放进句柄表、WSAAsyncSelect 的消息投给窗口
fn connect_sockets(calls: &Arc<Calls<Mac, Current>>) {
    let (one, two) = (Arc::downgrade(calls), Arc::downgrade(calls));
    crate::net::set_hooks(crate::net::Hooks {
        insert: Box::new(move |fd, socket| one.upgrade()?.insert_socket(fd, socket)),
        post: Box::new(move |hwnd, message, wparam, lparam| {
            if let Some(calls) = two.upgrade() {
                calls.post(hwnd.into(), message, wparam, lparam);
            }
        }),
    });
}

/// 网页那边有了新事件，投给它的消息窗口（ADR 0403）；网页要本地文件，照盘符表找（ADR 0157）
fn connect_web(calls: &Arc<Calls<Mac, Current>>) {
    const WM_APP: u32 = 0x8000;
    let calls = Arc::downgrade(calls);
    let drives = calls.clone();
    crate::cocoa::webview::set_drives(Box::new(move |letter| drives.upgrade()?.drives.folder_of(letter)));
    if let Some(image) = calls.upgrade().and_then(|calls| calls.image_path().ok()) {
        crate::cocoa::webview::set_program(&String::from_utf16_lossy(&image));
    }
    crate::cocoa::webview::set_wake(Box::new(move |hwnd| {
        if let Some(calls) = calls.upgrade() {
            calls.post(hwnd.into(), WM_APP, 0, 0);
        }
    }));
}

/// 父进程交过来的句柄放到同样的号码上（ADR 0211「后来」）。要在开别的句柄以前放。
///
/// 注册表的键答回去：这时注册表还没接上流水账，先占着号，接上以后 [`place_keys`] 再放
fn place_inherited(
    calls: &Calls<Mac, Current>,
    inherited: Vec<Inherited>,
    fds: Vec<OwnedFd>,
) -> Result<Vec<(Inherited, Option<OwnedFd>)>, Error> {
    let (mut fds, mut keys) = (fds.into_iter(), Vec::new());
    let shelf = crate::shared::named().map(|shelf| shelf as _);
    for one in inherited {
        let fd = if one.what.has_fd() { fds.next() } else { None };
        if one.what.is_key() {
            calls.handles.leave_empty(one.handle as Handle);
            keys.push((one, fd));
            continue;
        }
        let Inherited { handle, access, protect, what } = one;
        let (object, name) = match crate::peer::unpack(what, fd, shelf, access) {
            Ok(unpacked) => unpacked,
            // 接不了的说一句、跳过：为一个句柄整个进程开不成，比少一个句柄糟
            Err(status) => {
                diagnostic!("底座：父进程交过来的句柄 {handle:#x} 接不了（{:08X}），这里没有它", status.0);
                continue;
            }
        };
        let flags = HandleFlags { inherit: true, protect };
        let lent = Lent { opened: Opened { object, access }, flags, name };
        calls.handles.insert_at(handle as Handle, lent).map_err(Error::Status)?;
    }
    Ok(keys)
}

/// 继承来的键（objnames.c 的 `another process, a key`）。父进程那边随后删了、改了名的接不上，这里就没有它
fn place_keys(calls: &Calls<Mac, Current>, keys: Vec<(Inherited, Option<OwnedFd>)>) {
    for (Inherited { handle, access, protect, what }, fd) in keys {
        let placed = crate::peer::unpack_key(what, fd, &calls.registry).and_then(|object| {
            let flags = HandleFlags { inherit: true, protect };
            calls.handles.insert_at(handle as Handle, Lent { opened: Opened { object, access }, flags, name: None })
        });
        if let Err(status) = placed {
            diagnostic!("底座：父进程交过来的键 {handle:#x} 接不了（{:08X}），这里没有它", status.0);
        }
    }
}

// stdgui 的「没有、不能继承的文件、文件」和 conptystd 的 quiet/inherit：
// 接到号码却没接到对象的那一格，补别的标准句柄时不能占用。
fn reserve_standard(calls: &Calls<Mac, Current>, start: &Start, console: console::Start) {
    if console == console::Start::Hidden || crate::conpty::attached() {
        for h in [start.input, start.output, start.error] {
            if h > 0 && calls.handles.get(h).is_err() {
                calls.handles.leave_empty(h);
            }
        }
    }
}

/// `start` 里的三个句柄。子进程的（`first` 是 None）父进程定好了，只补「它的控制台」。
/// 从 Mac 这边开的第一个（`first` 是它的 Subsystem）用 Mac 的；窗口程序没有控制台，终端、Keainie 接去记日志的不给它
/// （[`files::is_console_of_mac`]），终端里 `>` 转走的照给：真 Windows 上双击、在 cmd 里敲都是这样（stdgui.c）
fn standard_handles(
    calls: &Calls<Mac, Current>,
    start: &mut Start,
    first: Option<u16>,
    console: console::Start,
) -> Result<(), Error> {
    use base_nt::console::{ITS_CONSOLE, SUBSYSTEM_CONSOLE};
    for (fd, handle) in [(0, &mut start.input), (1, &mut start.output), (2, &mut start.error)] {
        if first.is_none() && *handle as u64 != ITS_CONSOLE {
            continue;
        }
        // stdgui、stdinherit 的「看不见的控制台」：三端能问模式、能继承。
        // 和 conopen 的 no_window 共用控制台，不读写 Mac 的终端、管道或日志。
        let file = if console == console::Start::Hidden || crate::conpty::attached() {
            let end = if fd == 0 { console::End::Input } else { console::End::Output };
            Some(crate::conpty::standard(end).map_err(Error::Status)?)
        } else {
            // 安全：只是去问系统这个 fd 开没开着；没开的返回 None
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            if first.is_some_and(|subsystem| subsystem != SUBSYSTEM_CONSOLE) && files::is_console_of_mac(fd) {
                *handle = 0;
                continue;
            }
            files::standard(fd).map_err(Error::Memory)?
        };
        // 能继承：真 Windows 上哪种开法开出来的都是（tools/nt-answers/stdinherit.c）。不能的话，再开的子进程里号码会换，
        // 把号码记在自己内存里、fork 出去照旧用的（MSYS2 的 shell）就写到别处去了
        let flags = HandleFlags { inherit: true, protect: false };
        *handle = file
            .map_or(0, |(file, access)| calls.handles.insert_with(Object::File(Arc::new(file)), access, flags, None));
    }
    Ok(())
}

/// ntdll.dll 所在的文件夹：运行时的 PE dll 都在这里，挂成 `C:\windows\system32`，API 集合表也从这里拿（ADR 0165）。
/// 底座从 Mac 这边开的第一个进程的起始环境（ADR 0215）：照真 Windows 的默认环境造，处理器那几项照这台机器，
/// 电脑名是这个环境第一次起时生成、存在底座自己的文件夹里的那个。Mac 的环境变量不给（ADR 0133）。
pub fn default_environment() -> Result<Vec<String>, Error> {
    let folder = base_folder()?;
    std::fs::create_dir_all(&folder).map_err(|e| Error::File(folder.clone(), e))?;
    let computer = computer_name_in(&folder).map_err(|e| Error::File(folder.join("computer-name"), e))?;
    let vars = base_nt::start::default_environment(&crate::calls::machine(), &crate::calls::vendor(), &computer);
    Ok(vars)
}

/// 底座自己的文件夹（电脑名、C: 盘放在这里）。Keainie 开的程序，每个环境一个：`KEAINIE_BASE_HOME` 说在哪（ADR 0320）。
/// 单独用底座时是 Keainie 的根目录（`KEAINIE_HOME`，没有就是 `~/.keainie`）下面的 `base`。
/// 不放 Mac 的临时文件夹：系统会定期清掉好几天没碰的文件，一清电脑名就变了、C: 盘上的东西也没了（ADR 0215「后来」，顾问审 f36997b）。
pub fn base_folder() -> Result<std::path::PathBuf, Error> {
    base_folder_from(|name| std::env::var_os(name)).ok_or(Error::Unsupported("base.home"))
}

/// Mac 上的路径换成 Windows 的写法：在底座的 C 盘（[`base_folder`] 里的 `drive_c`）里的写成 `C:\…`，别的是 `Z:\…`
/// （[`base_nt::start::windows_path_in`]，ADR 0241）。`path` 要是 canonicalize 过的。
pub fn windows_name(path: &Path) -> Option<String> {
    let c = base_folder().ok().and_then(|folder| std::fs::canonicalize(folder.join("drive_c")).ok());
    base_nt::start::windows_path_in(path.to_str()?, c.as_deref().and_then(Path::to_str))
}

use crate::base_folder_from;

/// 这个环境的电脑名（ADR 0215「后来」），见 [`kept_in`]
fn computer_name_in(folder: &Path) -> std::io::Result<String> {
    use base_nt::start::{computer_name, valid_computer_name};
    kept_in(folder, "computer-name", valid_computer_name, computer_name)
}

/// 这个环境的机器号（[`base_nt::system_keys::machine_guid`]），见 [`kept_in`]
fn machine_guid_in(folder: &Path) -> std::io::Result<String> {
    use base_nt::system_keys::{machine_guid, valid_machine_guid};
    kept_in(folder, "machine-guid", valid_machine_guid, machine_guid)
}

/// 每个环境只生成一次的名字：`folder/file` 里存着能用的就用它；没有或者坏了，用随机数生成一个再存下来。
/// 先写进临时文件再一下子放到位：两个底座同时第一次起时，后到的用先存好的那个。
fn kept_in<const N: usize>(
    folder: &Path,
    file: &str,
    valid: fn(&str) -> bool,
    make: fn([u8; N]) -> String,
) -> std::io::Result<String> {
    use std::io::{Read, Write};
    let path = folder.join(file);
    let stored = std::fs::read_to_string(&path).ok();
    if let Some(name) = stored.as_deref().map(str::trim_end).filter(|n| valid(n)) {
        return Ok(name.to_string());
    }
    let mut random = [0u8; N];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut random)?;
    let name = make(random);
    let temporary = folder.join(format!("{file}.{}", std::process::id()));
    std::fs::File::create(&temporary)?.write_all(format!("{name}\n").as_bytes())?;
    // 原来没有：建链接（已经有了就失败，不盖掉别人刚存的）；原来是坏的：直接换掉
    let placed =
        if stored.is_some() { std::fs::rename(&temporary, &path) } else { std::fs::hard_link(&temporary, &path) };
    let _ = std::fs::remove_file(&temporary);
    match placed {
        Ok(()) => Ok(name),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => kept_in(folder, file, valid, make),
        Err(e) => Err(e),
    }
}

/// 系统调用的编号：ntdll.dll 的，加上同一个文件夹里 win32u.dll 的窗口调用（有的话，ADR 0214「后来」）。
/// 两边的编号撞了说明入口的约定变了，不往下跑。另答借来的 Wine 是不是对接表认得的那一版（[`crate::wine::check`]：
/// win32u.dll 的调用表，加同一个运行时里 `../x86_64-unix/ntdll.so` 的版本串；没有 win32u.dll 时答 true：那就没有窗口调用，也用不上那些子号）
fn system_calls(ntdll: &Path, mut numbers: BTreeMap<u32, String>) -> Result<(BTreeMap<u32, String>, bool), Error> {
    let path = ntdll.with_file_name("win32u.dll");
    // ADR 0214、man mmap：两份只为查对接表的文件都借用只读页，仍按原规则验入口和版本。
    let read = std::fs::File::open(&path)
        .and_then(|f| crate::runtime_registry::Mapped::inspect(&f, base_nt::numbers::read_file));
    let Ok(window) = read else { return Ok((numbers, true)) };
    let window = window?;
    let unix = ntdll.parent().and_then(Path::parent).map(|lib| lib.join("x86_64-unix").join("ntdll.so"));
    let build = unix.and_then(|path| {
        let file = std::fs::File::open(path).ok()?;
        crate::runtime_registry::Mapped::inspect(&file, crate::wine::build_of).ok()?
    });
    let table = crate::wine::fingerprint(
        // 指纹只算 Nt 开头的（Wine 自己加的后来才收进表里）
        window.iter().filter(|(_, name)| !base_nt::numbers::is_own_extra(name)).map(|(n, name)| (*n, name.as_str())),
    );
    let checked = crate::wine::check(table, build.as_deref());
    for (number, name) in window {
        if numbers.insert(number, name).is_some() {
            return Err(Error::Unsupported("base.conflict"));
        }
    }
    Ok((numbers, checked))
}

/// GDI 对象表放好、地址写进 PEB（ADR 0224）。借来的 win32u.dll 没核过就不放（gdi32 一用就出错，和以前一样）
fn place_gdi(calls: &Calls<Mac, Current>, peb: u64) -> Result<(), Error> {
    match calls.place_gdi() {
        Ok(table) => calls
            .patch(peb + crate::wine::PEB_GDI_SHARED_HANDLE_TABLE, &table.to_le_bytes())
            .and_then(|()| patch_narrow_peb(calls, peb, base_nt::wow::PEB_GDI_HANDLES, table))
            .map_err(Error::Status),
        Err(_) => Ok(()),
    }
}

/// 登记项里写着的环境变量摆进 `start`（[`base_nt::start::environment_with`]）；三把键都没有、也没挂附件时答 None
fn kept_environment(registry: &Registry, user: &str, start: &[String], powershell: bool) -> Option<Vec<String>> {
    registry.fresh();
    let read = |path: String| Some(registry.open(None, &path.encode_utf16().collect::<Vec<_>>(), 0).ok()?.texts());
    let machine = read(r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet\Control\Session Manager\Environment".into());
    let person = read(format!(r"\REGISTRY\USER\{user}\Environment"));
    let volatile = read(format!(r"\REGISTRY\USER\{user}\Volatile Environment"));
    if !powershell && machine.is_none() && person.is_none() && volatile.is_none() {
        return None;
    }
    let of = |table: Option<Vec<_>>| table.unwrap_or_default();
    let mut start = start.to_vec();
    // 文档「Installing PowerShell on Windows」的 ADD_PATH。只在机器没有 Path 时补起始值。
    if powershell && !machine.iter().flatten().any(|(name, _, _)| name.eq_ignore_ascii_case("Path")) {
        if let Some(line) = start.iter_mut().find(|line| line.starts_with("PATH=")) {
            let mut path = line.split_off("PATH=".len());
            base_nt::bundled::add_powershell(&mut path);
            line.push_str(&path);
        }
    }
    Some(base_nt::start::environment_with(start, &of(machine), &of(person), &of(volatile)))
}

/// 32 位的进程数据块里 `at` 那一格写上低处的地址 `value`；不是 32 位程序的不用写
fn patch_narrow_peb(calls: &Calls<Mac, Current>, peb: u64, at: usize, value: u64) -> Result<(), base_nt::Status> {
    if !base_nt::wow::is_on() {
        return Ok(());
    }
    let low = u32::try_from(value).map_err(|_| base_nt::Status::NO_MEMORY)?;
    calls.patch(peb + base_nt::wow::PEB_AFTER + at as u64, &low.to_le_bytes())
}

/// 32 位程序：把 32 位的 ntdll.dll 也放好，告诉两边 32 位那边从哪进（两份 ntdll.dll 里各有一块 `LdrSystemDllInitBlock`，
/// `block` 是 64 位那块在哪）。答 32 位 ntdll.dll 的 `RtlUserThreadStart` 和控制事件的入口
fn place_narrow_ntdll(calls: &Calls<Mac, Current>, system: &Path, block: u64) -> Result<(u64, u64), Error> {
    let path = crate::runtime_registry::narrow_folder(system).join("ntdll.dll");
    let ntdll = load::map(calls, &path, false)?;
    if crate::verbose() {
        eprintln!("底座[{}]：32 位的 ntdll.dll 在 {:#x}", std::process::id(), ntdll.base());
    }
    let export =
        |name: &str| ntdll.export(name)?.ok_or_else(|| Error::Missing(crate::texts::say!("base.export32", name)));
    let mut addresses = [0; 8];
    for ((name, _), address) in base_nt::wow::INIT_BLOCK_EXPORTS.iter().zip(&mut addresses) {
        // 有的运行时不带的那几个（查调试信息的、改时间差的）：没有就是 0，没人叫
        *address = ntdll.export(name)?.unwrap_or(0);
    }
    if addresses[..5].contains(&0) {
        return Err(Error::Missing(crate::texts::say!("base.entry32")));
    }
    let bytes = base_nt::wow::init_block(addresses, ntdll.base());
    for at in [block, export("LdrSystemDllInitBlock")?] {
        calls.patch(at, &bytes).map_err(Error::Status)?;
    }
    let handle = crate::unix::NARROW_HANDLE.to_le_bytes();
    calls.patch(export("__wine_unixlib_handle")?, &handle).map_err(Error::Status)?;
    let ctrl = ntdll.export("__wine_ctrl_routine")?.unwrap_or_default();
    Ok((export("RtlUserThreadStart")?, ctrl))
}

fn system_folder(ntdll: &Path) -> Result<std::path::PathBuf, Error> {
    let path = std::fs::canonicalize(ntdll).map_err(|e| Error::File(ntdll.to_path_buf(), e))?;
    Ok(path.parent().ok_or(Error::Unsupported("base.folder"))?.to_path_buf())
}

/// 在 `c`（C: 盘的根）下面建好 `folders`（反斜杠分段的）
fn make_folders(c: &Path, folders: &[String]) -> Result<(), Error> {
    for folder in folders {
        let path = folder.split('\\').fold(c.to_path_buf(), |at, part| at.join(part));
        std::fs::create_dir_all(&path).map_err(|e| Error::File(path, e))?;
    }
    Ok(())
}

/// ntdll.dll 自己找 dll 时要的盘（ADR 0164）。
/// - 环境给了盘符的（[`crate::dosdevices`]，ADR 0320）照它的。没有的，Z: 对 Mac 的 `/`：
///   程序路径、当前文件夹不在 C 盘里的都写成 `Z:\…`（[`windows_name`]，和 Wine 一样）。
/// - C: 对底座自己的文件夹（[`base_folder`] 里的 `drive_c`，里面先建好 `windows`），
///   `C:\windows\system32` 是里面真的、能写的文件夹，ntdll.dll 所在文件夹里的看着就在里面（[`files::Drives::lay`]，ADR 0406）：Wine 的 ntdll 照「程序所在文件夹、当前文件夹、
///   `C:\windows\system32`、`C:\windows\system`、`C:\windows`」找 kernel32.dll 这些（文档「Dynamic-link library search order」）。
/// - `C:\windows\Fonts` 里摆好指着 Mac 字体文件的链接（[`crate::fonts::place_links`]）。安装程序能往里放字体；
///   链接那头是 Mac 的文件，只读。
/// - `C:\windows\winsxs` 只读地挂运行时 dll 带的程序集清单摆成的文件夹（[`crate::side_by_side`]，`print` 是运行时的指纹）。
/// - `C:\windows\resources\themes\Aero\Aero.msstyles` 只读地挂 Wine 的 light 样式：程序照 `GetCurrentThemeName` 答的路径去找
///   （tools/nt-answers/theme/api.c 的 `theme file there`），登记项在 [`base_nt::system_keys`]。
/// - 运行时带着 Mono、Gecko 的，挂在借来的 dll 找它们的地方（[`crate::bundled`]），答有哪几样；
///   有 Mono 的，`C:\windows\Microsoft.NET` 下面两个系统文件夹也摆上（真的文件夹，[`crate::dotnet`]）。
fn set_drives(drives: &files::Drives, system: &Path, print: Option<&str>) -> Result<Bundled, Error> {
    let base = base_folder()?;
    let c = base.join("drive_c");
    if place_drives(drives, &base, system)? {
        base_nt::wow::set_here();
    }
    // 起始环境里提到的文件夹（TEMP、用户文件夹这些，ADR 0215）先建好
    make_folders(&c, &base_nt::start::default_folders())?;
    let fonts = c.join("windows").join("Fonts");
    crate::calls::stage::stamp("查程序集");
    if let Some(winsxs) = print.and_then(|print| crate::side_by_side::folder(system, print, &base, crate::verbose())) {
        drives.mount_read_only(b'C', r"windows\winsxs", winsxs);
    }
    crate::calls::stage::stamp("挂附件");
    let style = system.join("light.msstyles");
    if style.is_file() {
        let _ = std::fs::create_dir_all(c.join(r"windows/resources/themes/Aero"));
        drives.mount_read_only(b'C', r"windows\resources\themes\Aero\Aero.msstyles", style);
    }
    crate::nls::keep_language_in(base.join("language.stamp"));
    // 运行时的数据文件夹在 dll 文件夹往上三层（和 NLS 表一样，[`crate::nls::folder_next_to`]）
    let mut bundled = Bundled::default();
    if let Some(root) = system.ancestors().nth(3) {
        let data = root.join("share").join("wine");
        crate::fonts::bring_from(data.join("fonts"));
        bundled = crate::bundled::mount(drives, &c, &data);
        // ICU 的数据，两种位数的 icu.dll 都到这里拿，真 Windows 也摆在这里（tools/nt-answers/icunames.c）
        let icu = root.join("share").join("icu");
        if icu.is_dir() {
            // 上一层是真的文件夹，列得出来，同 [`crate::bundled::mount`]
            let _ = std::fs::create_dir_all(c.join("windows").join("Globalization").join("ICU"));
            drives.mount_read_only(b'C', r"windows\Globalization\ICU", icu);
        }
    }
    crate::calls::stage::stamp("摆框架");
    // 有 Mono 的，把装软件时要找的 `C:\windows\Microsoft.NET\Framework{,64}` 也摆上
    if let Some(print) = print {
        let narrow = crate::runtime_registry::narrow_folder(system);
        let from = bundled.mono.as_ref().map(|mono| crate::dotnet::From { mono, wide: system, narrow: &narrow, print });
        crate::dotnet::place(from.as_ref(), &base, &c, crate::verbose());
    }
    crate::calls::stage::stamp("摆字体");
    crate::fonts::place_links(&fonts, &base.join("fonts.stamp"));
    drives.guard_links(b'C', r"windows\Fonts", fonts);
    Ok(bundled)
}

/// [`set_drives`] 里和找路径有关的：有哪些盘、上面挂着哪两个 dll 文件夹。答有没有 32 位的那个
fn place_drives(drives: &files::Drives, base: &Path, system: &Path) -> Result<bool, Error> {
    let c = base.join("drive_c");
    // chromium/objtype.c 的 OT/file、secmap.c 的 SM/file：新环境的 win.ini 是可读的普通文件。
    // 文档「GetProfileStringW」：老程序把设置放在这里。只在初建目录时给空文件，不覆盖用户设置，也不重建删掉的文件。
    let windows = c.join("windows");
    if !windows.is_dir() {
        std::fs::create_dir_all(&windows).map_err(|e| Error::File(c.clone(), e))?;
        let ini = windows.join("win.ini");
        if let Err(e) = std::fs::File::create_new(&ini) {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(Error::File(ini, e));
            }
        }
    }
    // 旧环境里没有这些，头一次看见没有时补齐；程序自己删掉的别的几个不再建（只看 Temp 一个，每次开程序只多问一回）
    // 后来加的（系统程序住的夹子，[`base_nt::start::placed_files`]）另看一个
    if !windows.join("Temp").is_dir() || !c.join("Program Files").join("Internet Explorer").is_dir() {
        make_folders(&c, &base_nt::start::first_folders())?;
    }
    match crate::dosdevices::folder_in(base) {
        Some(links) => drives.give(c.clone(), links),
        None => {
            drives.set(b'Z', "/".into());
            drives.set(b'C', c);
        }
    }
    // ADR 0406：system32 是真的、能写的文件夹，运行时的 dll 看着就在里面。换成了链接的不碰，照旧只读地挂
    let lay = |name: &str, ours: &Path| -> Result<(), Error> {
        let (own, under) = (windows.join(name), format!(r"windows\{name}"));
        if own.is_symlink() || own.exists() && !own.is_dir() {
            drives.mount_read_only(b'C', &under, ours.to_path_buf());
            return Ok(());
        }
        // 里面平常就有的几个夹子，头一次建好
        let etc = own.join("drivers").join("etc");
        if !etc.is_dir() || name == "system32" && !etc.join("protocol").exists() {
            make_folders(&own, &base_nt::start::system_folders())?;
            if name == "system32" {
                for (file, text) in base_nt::start::NETWORK_FILES {
                    // 有了的是程序或者用户改过的，不动
                    if let Ok(mut new) = std::fs::File::create_new(etc.join(file)) {
                        let _ = std::io::Write::write_all(&mut new, text.replace('\n', "\r\n").as_bytes());
                    }
                }
            }
        }
        drives.lay(b'C', &under, own, ours.to_path_buf());
        Ok(())
    };
    lay("system32", system)?;
    // 真 Windows 上直接放在 `C:\Windows` 里的几个系统程序（progman.c 的 `there`）：有的程序照全路径开它们
    for name in ["explorer", "notepad", "regedit", "hh", "winhlp32", "write"] {
        let file = system.join(format!("{name}.exe"));
        if file.is_file() {
            drives.mount_read_only(b'C', &format!(r"windows\{name}.exe"), file);
        }
    }
    // 32 位的 dll（文档「File System Redirector」）。32 位程序说的 system32 由借来的 wow64.dll 改成它
    let narrow = crate::runtime_registry::narrow_folder(system);
    let there = narrow.is_dir();
    for (ours, under, files) in [(system, "system32", "Program Files"), (&narrow, "syswow64", "Program Files (x86)")] {
        for (folder, names) in base_nt::start::placed_files(under, files) {
            for name in names {
                let file = ours.join(name);
                if file.is_file() {
                    drives.mount_read_only(b'C', &format!(r"{folder}\{name}"), file);
                }
            }
        }
    }
    crate::bundled::mount_web_view(drives, base, [("x64", system), ("x86", &narrow)]);
    if there {
        lay("syswow64", &narrow)?;
    }
    Ok(there)
}

/// 从 Mac 开头一个程序时，它的路径和 Windows 路径怎么换（ADR 0320）：盘和 [`set_drives`] 给程序的是同一套
pub struct Places(files::Drives);

impl Places {
    pub fn of(ntdll: &Path) -> Result<Places, Error> {
        let drives = files::Drives::default();
        place_drives(&drives, &base_folder()?, &system_folder(ntdll)?)?;
        Ok(Places(drives))
    }

    /// 要开的程序在 Mac 的哪里。`C:\…` 这样的照这个环境的盘找，别的是 Mac 的路径；
    /// 光一个名字、当前文件夹里没有的，到 `C:\windows\system32` 里找，`.exe` 可以不写（和在「运行」里打一样）
    pub fn program(&self, name: &str) -> std::io::Result<std::path::PathBuf> {
        let dos = |path: &str| {
            let wide = path.encode_utf16().collect::<Vec<_>>();
            files::unix_file_name(&self.0, &wide, files::FILE_OPEN).1
        };
        let mac = match name.as_bytes() {
            [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic() => dos(name),
            _ if name.contains('/') || Path::new(name).exists() => None,
            _ => [name.to_string(), format!("{name}.exe")]
                .iter()
                .find_map(|name| dos(&format!(r"C:\windows\system32\{name}"))),
        };
        std::fs::canonicalize(mac.as_deref().unwrap_or(Path::new(name)))
    }

    /// Mac 上的 `path`（canonicalize 过的）叫什么。没有盘符够得着的、名字里有 Windows 不许用的字的是 None
    pub fn name(&self, path: &Path) -> Option<String> {
        let whole = windows_name(path)?;
        if self.0.are_given() {
            return self.0.launch_path(path);
        }
        Some(whole)
    }

    /// 程序从哪个文件夹开始。Mac 这边的当前文件夹没有盘符的，从 C: 的根开始：程序够不着它，说了也没用
    pub fn directory(&self, path: &Path) -> Option<String> {
        self.name(path).or_else(|| self.0.are_given().then(|| r"C:\".to_string()))
    }
}

/// 别的底座开的子进程：那边交过来的东西。不是子进程的都是空的
#[derive(Default)]
pub struct FromParent {
    /// ADR 0399：这份打开在自己登记后就关掉。
    pub(crate) arrival: Option<std::fs::File>,
    pub inherited: Vec<Inherited>,
    pub view: Option<[OwnedFd; 2]>,
    pub fds: Vec<OwnedFd>,
    /// 在哪个窗口站的哪个桌面上
    pub desktop: String,
    /// 用哪个令牌；没有的照这台机器的用户
    pub token: Option<base_nt::token::Token>,
    /// 启动参数里控制台那一格，父进程填的（[`base_nt::console::at_start`]）
    pub console: Option<u64>,
}

/// 是不是开起来就要是管理员的（[`base_nt::installer`]）。程序里没有清单的看旁边的 `<程序>.manifest`
fn wants_administrator(exe: &Path, narrow: bool) -> bool {
    const RT_VERSION: u16 = 16;
    const RT_MANIFEST: u16 = 24;
    let Some(file) = std::fs::File::open(exe).ok().and_then(|f| crate::runtime_registry::Mapped::new(&f)) else {
        return false;
    };
    let Ok(image) = Image::parse(file.bytes()) else { return false };
    let mut manifests = image.numbered_resources(RT_MANIFEST).unwrap_or_default();
    // 版本资源只有 32 位的老安装包要看
    let versions = if narrow { image.numbered_resources(RT_VERSION).unwrap_or_default() } else { Vec::new() };
    let name = exe.file_name().unwrap_or_default().to_string_lossy();
    let beside = std::fs::read(exe.with_file_name(format!("{name}.manifest"))).unwrap_or_default();
    manifests.push(&beside);
    base_nt::installer::wants_administrator(&name, &manifests, &versions, narrow)
}

/// 和 [`run`] 一样执行 `exe`，但走 ntdll.dll 自己的启动流程（ADR 0162）：只放 exe 和 ntdll.dll，往 ntdll.dll 里填 unix 调用的入口，
/// 再照 Wine 的 unix 侧从 `LdrInitializeThunk` 进去。exe 的导入、TLS、要装的 dll 都交给 ntdll.dll 的装载器。
pub fn run_in_ntdll(ntdll: &Path, exe: &Path, mut start: Start, parent: FromParent) -> Result<Infallible, Error> {
    crate::calls::stage::stamp("开始装程序");
    let ntdll_path = ntdll.to_path_buf();
    crate::shells::running(exe);
    // 从外面看得出它在（[`crate::peer::running`]），停住了也是。要在开门最花时间的几步以前：不然停环境的说都停了，它接着开起来
    if let Some(shared) = crate::shared::shared() {
        let registered = shared.here();
        if parent.arrival.is_some() {
            registered.map_err(|_| Error::Status(base_nt::Status::INSUFFICIENT_RESOURCES))?;
        }
        // 父进程还在的时候就占上「在场」，它留给我们的全局原子才不会被当成没人要的
        crate::shared::atoms::tables();
    }
    drop(parent.arrival);
    crate::reboot::started_with(ntdll);
    let before = crate::reboot::seen(exe);
    let head = load::Head::read(exe).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            crate::reboot::it_vanished();
        }
        Error::File(exe.to_path_buf(), e)
    })?;
    let image = head.image()?;
    if image.characteristics & FILE_DLL != 0 {
        return Err(Error::Unsupported("base.dll"));
    }
    // 32 位程序：从这里起底座照 WOW64 的样子摆（[`base_nt::wow`]）
    // 不挑处理器的 .NET 程序文件头写的也是 32 位，开成 64 位的（[`base_pe::Clr`]）
    let clr = head.clr(exe);
    let narrow = image.machine == base_pe::MACHINE_I386 && !clr.is_some_and(|clr| clr.starts_wide());
    if narrow {
        base_nt::wow::turn_on(image.large_address_aware());
    }
    let mut calls = Calls::<Mac, Current>::new(Current, MacPages::new()?);
    if let Some(shared) = crate::shared::already_open() {
        calls.watch_event_mask(shared.event_mask());
    }
    crate::progman::keep_token(&calls.token);
    if let Some(token) = parent.token {
        calls.token = Arc::new(token);
    }
    // 提权只在这里：清单里要管理员的、老的安装包。换不成（被人收窄了、装进应用容器）就照原来的身份开
    if wants_administrator(exe, narrow) {
        calls.token.become_full();
    }
    let calls = Arc::new(calls);
    // 先都算平常的程序，后台的自己说（[`crate::services`]）
    if let Some(shared) = crate::shared::shared() {
        shared.count_me_in();
    }
    if let Ok(folder) = base_folder() {
        calls.set_services(folder, ntdll_path.clone());
    }
    // 两个 BaseNamedObjects 里的事件、互斥体、信号量几个进程共用（ADR 0288）
    if let Some(shelf) = crate::shared::named() {
        calls.share_names(shelf);
    }
    calls.start_on_desktop(&parent.desktop);
    // Mac 窗口里的键盘鼠标由输入线程交给它（ADR 0272）；进程里只有这一个
    let weak = Arc::downgrade(&calls);
    let _ = CLOCK_TARGET.set(weak.clone());
    crate::mac_input::set_sink(move |input| {
        if let Some(calls) = weak.upgrade() {
            calls.mac_input(input);
        }
    });
    calls.set_image(start.image);
    connect_sockets(&calls);
    connect_web(&calls);
    crate::calls::clipboard::start(&calls);
    crate::calls::file_drop::start(&calls);
    crate::calls::dock::start(&calls);
    crate::calls::stage::start(&calls);
    let inherited_keys = place_inherited(&calls, parent.inherited, parent.fds)?;
    let console_view = parent.view.is_some();
    if let Some([input, output]) = parent.view {
        let insert = |fd, rights| {
            let file =
                files::wrap(fd, true).map_err(Error::Memory)?.with_mode(base_nt::file::FILE_SYNCHRONOUS_IO_NONALERT);
            Ok::<_, Error>(calls.handles.insert(Object::File(Arc::new(file)), base_nt::file::file_access(rights)))
        };
        start.input = insert(input, 0x80000000)?;
        start.output = insert(output, 0x40000000)?;
    }
    let console = base_nt::console::at_start(image.subsystem, parent.console);
    reserve_standard(&calls, &start, console);
    calls.watch_faults();
    let system = system_folder(ntdll)?;
    // 运行时的指纹：注册表的种子、winsxs 都按它认缓存，只查一次
    crate::calls::stage::stamp("开始查指纹");
    let runtime = crate::runtime_registry::fingerprint(&system);
    crate::calls::stage::stamp("开始摆盘");
    let bundled = set_drives(&calls.drives, &system, runtime.as_deref())?;
    crate::calls::stage::stamp("取机器信息");
    // 没有 Mono 时借来的 mscoree 只往调试输出里写一句，程序拿着 255 就退了。在这里拦下：底座说的话 App 看得到，
    // 开它的程序也马上知道没开成，不用等它自己退
    if image.is_managed() && bundled.mono.is_none() {
        return Err(Error::Missing(crate::texts::say!("base.mono")));
    }
    for letter in calls.drives.letters() {
        calls.names.add_drive(letter);
    }
    // 运行时 dll 自己带的注册脚本（COM 类、时区这些，ADR 0262）：每个环境跑一次存成种子，接在注册表上
    let user = calls.token.user().to_string();
    let folder = base_folder()?;
    if !crate::child::is_child() {
        files::remains::sweep(&folder);
        crate::pipes::sweep_names(&folder);
    }
    let cache = folder.join("runtime-registry.seed");
    let computer = computer_name_in(&folder).map_err(|e| Error::File(folder.join("computer-name"), e))?;
    calls.set_host_name(&computer);
    // 系统自带的登记项（[`base_nt::system_keys`]），照这台机器、这个环境填好
    let guid = machine_guid_in(&folder).map_err(|e| Error::File(folder.join("machine-guid"), e))?;
    let (machine, vendor, (processor, mhz)) =
        (crate::calls::machine(), crate::calls::vendor(), crate::calls::processor());
    let facts = base_nt::system_keys::Facts {
        machine: &machine,
        vendor: &vendor,
        processor: &processor,
        mhz,
        computer: &computer,
        guid: &guid,
        mono: bundled.mono.is_some(),
        gecko: bundled.gecko.as_deref(),
        powershell: bundled.powershell,
    };
    let print = base_nt::system_keys::print(&facts);
    let keys = || base_nt::system_keys::steps(&facts);
    let own = crate::runtime_registry::Own {
        user: &user,
        print,
        keys: &keys,
        shared: base_nt::system_keys::shared_print(&facts),
        different: &|| base_nt::system_keys::own_steps(&facts),
    };
    crate::calls::stage::stamp("开始取种子");
    // 目录和种子一起，一个环境建一次。程序删掉的不替它再建。
    let place = |extra: &[String]| {
        crate::calls::stage::stamp("建登记目录");
        let c = folder.join("drive_c");
        make_folders(&c, extra)?;
        make_folders(&c, &base_nt::system_keys::folders(&keys()))
    };
    let (seed, built) =
        crate::runtime_registry::seed_and_place(&system, runtime.as_deref(), &own, &cache, crate::verbose(), place)?;
    crate::calls::stage::stamp("取到种子");
    crate::calls::stage::stamp("接上注册表");
    // 种子里的键都说是种子建好时写的：每个进程答的一样
    let made = std::fs::metadata(&cache).and_then(|m| m.modified()).map_or(0, base_nt::info::system_time);
    calls.registry.attach_seed(Arc::clone(&seed), made);
    // 登记时开的子进程有它自己的注册表，不存（也带着那个环境变量，所以不会再开一个去登记）
    if crate::runtime_registry::is_registering() && !crate::child::is_child() {
        let calls = Arc::downgrade(&calls);
        let seed = move || calls.upgrade().map(|calls| calls.registry.to_seed()).unwrap_or_default();
        crate::runtime_registry::save_when_done(seed);
    }
    let own_keys = |registry: &Registry| {
        registry.create_fonts_key(made);
        registry.create_font_replacements_key(&user, made);
    };
    own_keys(&calls.registry);
    // 程序写的几个进程共用、留到下一次（ADR 0318）；登记时的不要，存进种子
    if !crate::runtime_registry::is_registering() {
        let plain = || {
            let registry = Registry::new(&user);
            registry.attach_seed(Arc::clone(&seed), made);
            own_keys(&registry);
            registry
        };
        let weak = Arc::downgrade(&calls);
        let heard = move || weak.upgrade().inspect(|calls| calls.registry.fresh()).is_some();
        // 环境里一个程序都没有了再开的头一个：上回说好重启以后再换的文件现在换（ADR 0321），换过了、有登录时该跑的，从头再来
        let first = |registry: &Registry, day: crate::hive::Day| {
            crate::reboot::begin_day(registry, &calls.drives, &folder, &user, day)
        };
        let insist = crate::reboot::is_to_be_first();
        match crate::hive::attach(&calls.registry, &folder, plain, heard, insist, first) {
            Ok(next) => crate::reboot::look_again(next, &folder, exe, before),
            Err(error) => {
                crate::reboot::give_up();
                // ADR 0318、0391，regshare.c 的 child_writes：没有共用账本就不能让程序
                // 在种子上写成功，退出后别的进程读到的却还是旧值。
                return Err(Error::Registry(error));
            }
        }
    }
    place_keys(&calls, inherited_keys);
    if !crate::runtime_registry::is_registering() {
        crate::cocoa::macfeel::prepare(&calls.registry, &user, made);
    }
    // keainie-wine 的 add_modifier_keys 写在 HKCU，账本接上以后才看得到。
    crate::mac_input::command::configure(&calls.registry, &user, console_view);
    if let Some(count) = built {
        if count.failed != 0 {
            diagnostic!("{}", crate::texts::say!("base.registry.scripts", crate::nls::format::count(count.failed)));
        }
        // 苹果公开的 <malloc/malloc.h>：建种子的树和打包缓冲已经放掉，趁还没装程序，
        // 请分配器归还空页。命中种子的平常启动不扫堆。
        unsafe extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
        }
        // 安全：空指针表示所有区，0 表示尽量归还。只影响已经空出的内存。
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    }
    // 照 Wine 的 unix 侧：找不到就说一句，接着跑（ntdll.dll 初始化语言时会出错）
    match crate::nls::folder_next_to(ntdll) {
        Some(folder) => calls.set_nls_folder(folder),
        None => diagnostic!("{}", crate::texts::say!("base.nls")),
    }
    crate::zone::prepare();
    crate::calls::stage::stamp("开始映射");
    // 系统启动时放进 \KnownDlls 的 ntdll.dll（ADR 0184）：真 Windows 上程序打得开（NtOpenSection/known_dll 这些）
    let opened = std::fs::File::open(ntdll).map_err(|e| Error::File(ntdll.to_path_buf(), e))?;
    calls.keep_known_image("ntdll.dll", opened).map_err(Error::Status)?;
    let ntdll = load::place(&calls, ntdll, |_| Err(Error::Unsupported("base.imports")))?;
    // 32 位程序里 64 位那边的东西不受 exe 的头管；32 位那边的由 wow64.dll 自己限在低处
    // 不挑处理器的 .NET 程序头上没写也用得到高处（tools/nt-answers/anycpu.c 的 `run_exe_anycpu`）
    let any_width = !narrow && clr.is_some_and(|clr| clr.starts_wide());
    let large = narrow || any_width || image.large_address_aware();
    calls.space.follow_exe(narrow || image.high_entropy(), large);
    if let Some(highest) = base_nt::wow::highest() {
        calls.space.end_at(highest);
    }
    crate::calls::stage::stamp("开始映射主程序");
    let module = load::map(&calls, exe, any_width)?;
    // 只有中间代码的入口由 ntdll.dll 换成 mscoree.dll 的（ECMA-335 II.25.2.3.1 说的那个入口只有老系统用），编译器可以不写
    let il_only = clr.is_some_and(|clr| clr.il_only());
    let entry = match module.entry() {
        None if il_only => module.base(),
        entry => entry.ok_or(Error::Unsupported("base.no_entry"))?,
    };
    if crate::verbose() {
        eprintln!("底座[{}]：ntdll.dll 在 {:#x}，exe 在 {:#x}", std::process::id(), ntdll.base(), module.base());
    }
    let export =
        |name: &str| ntdll.export(name)?.ok_or_else(|| Error::Missing(crate::texts::say!("base.export64", name)));
    let (init, thread_start) = (export("LdrInitializeThunk")?, export("RtlUserThreadStart")?);
    // Wine 的 unix 侧在 load_ntdll_functions 里填的两个（ADR 0162 第 2 条）
    let unix = crate::entry::unix_call_dispatcher().to_le_bytes();
    calls.patch(export("__wine_unix_call_dispatcher")?, &unix).map_err(Error::Status)?;
    calls.patch(export("__wine_unixlib_handle")?, &crate::unix::HANDLE.to_le_bytes()).map_err(Error::Status)?;
    let (narrow_start, ctrl) = if narrow {
        place_narrow_ntdll(&calls, &system, export("LdrSystemDllInitBlock")?)?
    } else {
        (0, ntdll.export("__wine_ctrl_routine")?.unwrap_or_default())
    };

    let first = !crate::child::is_child();
    // 文档「Creation of a Console」。只有真要另开时才问 Mac 的标准输出是不是终端。
    let allocate = base_nt::console::needs_window(console, parent.console, start.output as u64, first && files::logged())
        && !crate::conpty::attached()
        // 安全：isatty 不改变描述符。
        && unsafe { libc::isatty(1) } != 1;
    crate::calls::first_show::remember(start.startup);
    // 不另开窗口、也没接着谁的：看不见的控制台先放一张条子，用到才建
    let quiet = if allocate {
        None
    } else {
        crate::conpty::quiet::promise(console, || {
            let (calls, memory) = (Arc::downgrade(&calls), Arc::downgrade(&calls));
            crate::conpty::quiet::Seed {
                start: start.startup.clone(),
                pages: Box::new(move || calls.upgrade()?.oem_pages()),
                above: first.then(base_nt::process::parent_id),
                abandon: Arc::new(move || {
                    if let Some(calls) = memory.upgrade() {
                        calls.space.abandon();
                    }
                }),
            }
        })
    };
    if allocate {
        for h in [&mut start.input, &mut start.output, &mut start.error] {
            if first || *h as u64 == base_nt::console::ITS_CONSOLE {
                *h = 0
            }
        }
    } else {
        standard_handles(&calls, &mut start, first.then_some(image.subsystem), console)?;
    }
    let (numbers, checked) = system_calls(&ntdll_path, ntdll.system_calls()?)?;
    calls.set_wine_checked(checked);
    let mut process = Process::in_table(Arc::clone(&calls).by_number(numbers), Arc::clone(&calls) as _)?;
    let unix_calls = Arc::clone(&calls);
    process.set_unix_calls(move |handle, code, args| unix_calls.unix_call(handle, code, args));
    calls.serve_mac_side();
    calls.set_runtime_folder(&system);
    crate::opengl::prepare(&system);
    crate::vulkan::prepare(&system, narrow, &calls);
    // 程序自己的代码出错时交给它的异常从这里进（ADR 0175）
    process.set_exception_dispatcher(export("KiUserExceptionDispatcher")?);
    // 回答窗口调用时开的用户态回调从这里进（ADR 0229）
    process.set_callback_dispatcher(export("KiUserCallbackDispatcher")?);
    // 排给线程的调用从这里进
    process.set_apc_dispatcher(export("KiUserApcDispatcher")?);
    process.set_end_thread(export("NtTerminateThread")?);
    let leaving = Arc::clone(&calls);
    process.set_leaving(move || leaving.thread_leaves());
    process.set_narrow_start(narrow_start);
    calls.set_peb(process.peb() as u64);
    // 新老程序（ADR 0285）：系统度量、窗口框、SystemParametersInfo 跟着变
    base_nt::metrics::set_subsystem_version(image.subsystem_version.0);
    place_gdi(&calls, process.peb() as u64)?;
    let environment = crate::configured::environment(start.environment, first, narrow, || {
        let registry = kept_environment(&calls.registry, &user, start.environment, bundled.powershell);
        (registry, std::env::var(crate::configured::CONFIGURED).ok())
    });
    let start = Start { environment: &environment, ..start };
    process.set_start(&start, module.base() as *const u8, (image.stack_reserve, image.stack_commit))?;
    calls.start_console(console, allocate, quiet).map_err(Error::Status)?;

    // 照 Wine 的 unix 侧：表放不了，说一句，接着跑（找 api-ms-win-* 的 dll 时才会出错）
    match crate::api_sets::place(&calls, &system.join("apisetschema.dll")) {
        Ok(table) => {
            let peb = process.peb() as u64;
            calls
                .patch(peb + base_nt::start::PEB_API_SET_MAP as u64, &table.to_le_bytes())
                .and_then(|()| patch_narrow_peb(&calls, peb, base_nt::wow::PEB_API_SET_MAP, table))
                .map_err(Error::Status)?
        }
        Err(e) => diagnostic!("底座：没放 API 集合表：{e}"),
    }

    // 别的线程也要用，跟进程一样长（进程结束时整个 Mac 进程退出）
    let process: &'static Process = Box::leak(Box::new(process));
    calls.set_spawn(Box::new(move |new| crate::thread::spawn(process, init, thread_start, new)));
    calls.set_elsewhere(Box::new(crate::peer::Peers::with_owner(Arc::downgrade(&calls))));
    calls.set_window_ranges(Box::new(crate::shared::claim_windows));
    calls.on_first_window(Box::new(|| _ = crate::shared::shared().inspect(|shared| shared.windowed())));
    if let Some(shared) = crate::shared::shared() {
        calls.share_events(shared);
        calls.share_desk(shared.desk(), Box::new(crate::shared::Neighbours(shared)));
    }
    base_nt::thread::ids_from(crate::shared::thread_ids);
    base_nt::thread::tell_elsewhere(crate::peer::threads::tell);
    // 子进程用同一个 ntdll.dll（ADR 0211）
    let owner = Arc::downgrade(&calls);
    calls.set_process_spawn(Box::new(move |exe, mut launch, mut inheritable, into| {
        let calls = owner.upgrade().ok_or(Status::UNSUCCESSFUL)?;
        let extra = crate::conpty::prepare(&calls.handles, &mut launch, &mut inheritable)?;
        if launch.pseudo > 1 {
            launch.oem = calls.oem_page();
        }
        // `inheritable` 拿着这些对象和它们的名字，一直到子进程装好、自己也接过去了
        let (mut fds, shelf) = (Vec::new(), crate::shared::named().map(|shelf| shelf as _));
        for (handle, Lent { opened, flags, .. }) in &inheritable {
            let (what, fd) = match crate::peer::pack(&opened.object, shelf) {
                Ok(packed) => packed,
                // 这一种还交不过去：子进程里没有这个句柄，照旧开
                Err(status) => {
                    if crate::verbose() {
                        eprintln!("底座：句柄 {handle:#x} 这种对象还不能让子进程继承（{:08X}）", status.0);
                    }
                    continue;
                }
            };
            let (handle, access, protect) = (*handle as u64, opened.access, flags.protect);
            launch.handles.push(Inherited { handle, access, protect, what });
            fds.extend(fd);
        }
        let fds: Vec<BorrowedFd> = fds.iter().map(|fd| fd.as_fd()).chain(extra.iter().map(AsFd::as_fd)).collect();
        let view;
        let program = if launch.pseudo == crate::conpty::VIEW {
            crate::calls::stage::stamp("准备开窗口进程");
            view = ntdll_path.with_file_name("keainie-console.exe");
            &view
        } else {
            &exe
        };
        let created = crate::child::create(&ntdll_path, program, &launch, &fds)?;
        let process = Arc::new(MacProcess::Child(created.process));
        // 主线程还挂着，程序的代码一句都没跑：进不了作业的，当没开过
        if let Err(status) = crate::jobs::place_new(&process, &into) {
            let _ = process::Process::end(&*process, status.0);
            return Err(status);
        }
        Ok((process, created.thread))
    }));

    let subsystem = image.subsystem;
    // ADR 0237：交接后不回来。放掉读头、查导出用的三份副本，程序里的映像由内存表持有（ADR 0139）。
    drop(image);
    drop((head, module, ntdll));
    // Windows 的主线程另开一条 Mac 线程跑，Mac 的主线程留给 Mac 的框架（ADR 0237）
    crate::main_thread::hand_off(move || {
        let thread = Thread::new(process)?;
        let main = Arc::new(base_nt::thread::Thread::new(entry));
        main.register();
        calls.idle().start(subsystem, main.id());
        thread.set_ids(base_nt::process::this_id().into(), main.id());
        thread.lay_narrow(entry, process.peb() as u64);
        main.set_teb(thread.teb() as u64);
        main.started();
        let _main = main.enter();
        main.set_host(crate::times::this_mac_thread());
        // 父进程是低优先级的，一开始就不是普通的
        crate::thread::settle_priority(&main);
        crate::suspend::here(&main);
        // 挂着开的，开它的进程这就来取、换寄存器了：以前都摆好（和 `thread::spawn` 一样）
        let first = thread.first_context(thread_start, entry, process.peb() as u64);
        main.begin_with(first.0);
        // 别的进程从现在起能往这里放句柄。开不了：说一句，接着跑，只是别的进程打不开它
        if let Err(e) = base_folder().map_err(|e| e.to_string()).and_then(|folder| {
            let owner = Arc::downgrade(&calls);
            crate::peer::serve(&folder, owner).map_err(|e| e.to_string())
        }) {
            diagnostic!("底座：别的进程往这个进程放不了句柄：{e}");
        }
        crate::reboot::may_stay().map_err(Error::Status)?;
        // 是别的底座开的子进程：说装好了，等那边放行再跑（ADR 0211）
        crate::debug::main_waits(true);
        let token = crate::child::ready_and_wait(crate::child::Ready {
            id: base_nt::process::this_id(),
            thread: main.id() as u32,
            start: entry,
            teb: main.teb(),
            peb: process.peb() as u64,
        });
        crate::debug::main_waits(false);
        if let Some(token) = token {
            main.impersonate(Some(Arc::new(token))).map_err(Error::Status)?;
        }
        if ctrl != 0 {
            crate::conpty::handler(Control { process, init, thread_start, ctrl }).map_err(Error::Memory)?;
        }
        crate::calls::stage::stamp("进入装载器");
        thread.start_in_ntdll(init, &first)
    })
}

// 文档「HandlerRoutine」。没接控制台时只存四个字，AllocConsole 时才开通知线程。
pub(crate) struct Control {
    process: &'static Process,
    init: u64,
    thread_start: u64,
    ctrl: u64,
}

// conwin/windows-2025-more 的 --details：默认处理也返回（补丁 0213）。
// 只有处理线程返回或超时才代它退出。显式 ExitProcess 的码原样交给 finish。
impl Control {
    pub(crate) fn notify(&self, argument: u64, window: bool) {
        let Self { process, init, thread_start, ctrl } = *self;
        // 文档「HandlerRoutine」：系统为通知另开线程。Wine ntdll/loader.c 的入口会自己退出。
        let object = Arc::new(base_nt::thread::Thread::suspended(ctrl, 1));
        object.register();
        let new = crate::calls::NewThread {
            object: object.clone(),
            entry: ctrl,
            argument,
            reserve: 0,
            commit: 0,
            teb_flags: 0,
        };
        if crate::thread::spawn(process, init, thread_start, new).is_ok() {
            object.started();
            object.resume();
            if argument == 2 {
                // 文档「HandlerRoutine」：CTRL_CLOSE_EVENT 的处理函数返回或超过
                // 默认的 5 秒期限后结束本进程。
                let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while object.about().over.is_none() && std::time::Instant::now() < until {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                exit_now(if window { crate::child::STOPPED_EXIT } else { 0 });
            }
        } else if argument == 2 && window {
            exit_now(crate::child::STOPPED_EXIT);
        }
    }
}

#[cfg(test)]
mod hidden;

#[cfg(test)]
mod tests {
    #[test]
    fn initial_profile_is_only_created_once() -> std::io::Result<()> {
        let root = std::env::temp_dir().join(format!("kn-profile-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let ini = root.join("drive_c/windows/win.ini");
        let place = || super::place_drives(&super::files::Drives::default(), &root, &root.join("system32"));
        assert!(place().is_ok());
        assert!(std::fs::read(&ini)?.is_empty());
        // C:\Windows 下面本来就在的那几个；以后自己删掉的不再冒出来，Temp 没了才补
        let all = base_nt::start::first_folders();
        let folders = || all.iter().filter(|n| root.join("drive_c").join(n.replace('\\', "/")).is_dir()).count();
        assert_eq!(folders(), all.len());
        std::fs::remove_dir(ini.with_file_name("Web"))?;
        assert!(place().is_ok());
        assert_eq!(folders(), all.len() - 1);
        std::fs::remove_dir(ini.with_file_name("Temp"))?;
        assert!(place().is_ok());
        assert_eq!(folders(), all.len());
        std::fs::write(&ini, b"[local]")?;
        assert!(place().is_ok());
        assert_eq!(std::fs::read(&ini)?, b"[local]");
        std::fs::remove_file(&ini)?;
        assert!(place().is_ok());
        assert!(!ini.exists());
        std::fs::remove_dir_all(root)
    }

    // ADR 0075：旧盘符还给原来的路径用。用户另外把软件自身那层给了一个盘符时才用它启动。
    #[test]
    fn b145_nested_program_drive() -> std::io::Result<()> {
        let root = std::env::temp_dir().join(format!("kn-bin-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let soft = root.join("tool");
        let bin = soft.join("bin/64bit");
        let links = root.join("dosdevices");
        std::fs::create_dir_all(&bin)?;
        std::fs::create_dir_all(&links)?;
        let root = root.canonicalize()?;
        let bin = bin.canonicalize()?;
        let exe = bin.join("tool.exe");
        let places = super::Places(super::files::Drives::default());
        places.0.give(root.join("drive_c"), links);
        places.0.set(b'Y', bin.clone());
        assert_eq!(places.name(&exe).as_deref(), Some(r"Y:\tool.exe"));
        places.0.set(b'S', soft.canonicalize()?);
        assert_eq!(places.name(&exe).as_deref(), Some(r"S:\bin\64bit\tool.exe"));
        assert_eq!(places.directory(&bin).as_deref(), Some(r"S:\bin\64bit"));
        assert_eq!(places.0.windows_path(&exe).as_deref(), Some(r"Y:\tool.exe"));
        places.0.set(b'Y', soft.join("bin").canonicalize()?);
        assert_eq!(places.name(&exe).as_deref(), Some(r"S:\bin\64bit\tool.exe"));
        assert_eq!(places.directory(&bin).as_deref(), Some(r"S:\bin\64bit"));
        assert_eq!(places.0.windows_path(&exe).as_deref(), Some(r"Y:\64bit\tool.exe"));
        assert_eq!(places.name(&root.join("private/a.exe")), None);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn powershell_at_start_and_after_an_installer_edits_path() {
        use base_nt::registrar::{Data, Root, Step, Tree};
        let user = "S-1-5-21-1";
        let registry = super::Registry::new(user);
        let initial = [r"PATH=C:\Windows".into()];
        let kept = |start: &[String], mounted| super::kept_environment(&registry, user, start, mounted);
        assert!(kept(&initial, false).is_none());
        let added = kept(&initial, true).unwrap();
        assert_eq!(added, [r"PATH=C:\Windows;C:\Program Files\PowerShell\7\"]);
        assert!(base_nt::wow::environment(&added).contains(&added[0]));
        let same = [r"PATH=C:\program files\PowerShell\7;D:\bin".into()];
        assert_eq!(kept(&same, true).unwrap(), same);

        let mut tree = Tree::new(user);
        let path =
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment".split('\\').map(String::from).collect();
        tree.register(&[Step::Value {
            root: Root::LocalMachine,
            path,
            name: "Path".into(),
            data: Data::Text(r"D:\custom".into()),
        }]);
        assert!(registry.attach_seed(std::sync::Arc::new(tree.to_bytes()), 0));
        assert_eq!(kept(&initial, true).unwrap(), [r"PATH=D:\custom"]);
    }

    /// 底座自己的东西（电脑名、C: 盘）放在 Keainie 的根目录下面，不放系统会定期清的临时文件夹（ADR 0215「后来」，顾问审 f36997b）
    #[test]
    fn base_folder_is_kept_under_keainie_home() {
        use std::ffi::OsString;
        use std::path::PathBuf;
        let vars = |pairs: &'static [(&str, &str)]| {
            move |name: &str| pairs.iter().find(|(n, _)| *n == name).map(|(_, v)| OsString::from(v))
        };
        assert_eq!(
            super::base_folder_from(vars(&[("KEAINIE_HOME", "/k"), ("HOME", "/h")])),
            Some(PathBuf::from("/k/base"))
        );
        assert_eq!(super::base_folder_from(vars(&[("HOME", "/h")])), Some(PathBuf::from("/h/.keainie/base")));
        assert_eq!(
            super::base_folder_from(vars(&[("KEAINIE_HOME", ""), ("HOME", "/h")])),
            Some(PathBuf::from("/h/.keainie/base"))
        );
        assert_eq!(super::base_folder_from(vars(&[("HOME", "")])), None);
        // 直接指着环境的文件夹（ADR 0320）
        assert_eq!(
            super::base_folder_from(vars(&[
                ("KEAINIE_BASE_HOME", "/e/prefix"),
                ("KEAINIE_HOME", "/k"),
                ("HOME", "/h")
            ])),
            Some(PathBuf::from("/e/prefix"))
        );
        assert_eq!(super::base_folder_from(vars(&[("KEAINIE_BASE_HOME", "prefix"), ("HOME", "/h")])), None);
        assert_eq!(
            super::base_folder_from(vars(&[("KEAINIE_BASE_HOME", ""), ("HOME", "/h")])),
            Some(PathBuf::from("/h/.keainie/base"))
        );
        if std::env::var_os("KEAINIE_HOME").is_none() {
            let real = super::base_folder().unwrap();
            assert!(!real.starts_with(std::env::temp_dir()), "{} 在临时文件夹里", real.display());
        }
    }

    /// 家是经链接到的（`~/.keainie` 链接到外接盘）也照用：给出来的路径一路没有链接，还没建的那节也在
    #[test]
    fn base_folder_is_reached_without_links() -> std::io::Result<()> {
        use std::os::unix::fs::{symlink, OpenOptionsExt};
        let root = crate::temp_dir().join(format!("kn-linked-home-{}", std::process::id()));
        std::fs::create_dir_all(root.join("disk/.keainie"))?;
        symlink(root.join("disk/.keainie"), root.join("link"))?;
        for name in ["KEAINIE_HOME", "KEAINIE_BASE_HOME"] {
            let folder = super::base_folder_from(|asked| (asked == name).then(|| root.join("link").into())).unwrap();
            let wanted = if name == "KEAINIE_HOME" { "disk/.keainie/base" } else { "disk/.keainie" };
            assert_eq!(folder, root.join(wanted));
            std::fs::create_dir_all(&folder)?;
            let mut options = std::fs::File::options();
            options.write(true).create(true).truncate(true).custom_flags(libc::O_NOFOLLOW_ANY);
            options.open(folder.join("ledger"))?;
        }
        std::fs::remove_dir_all(root)
    }

    /// 三种写法都到同一个盘符目录，里面的盘符是链接，指着设备的名字（题 Window/drives_*）
    #[test]
    fn drive_letters_are_links_in_the_global_directory() {
        use base_nt::handles::{Handles, Opened};
        use base_nt::link::SYMBOLIC_LINK_QUERY;
        use base_nt::names::{Kind, Name, Names, OBJ_CASE_INSENSITIVE};
        use base_nt::{Object, Status};
        let names = Names::<super::Mac>::default();
        names.add_drive(b'c');
        names.add_drive(b'Z');
        names.add_drive(b'C');
        // 有的盘变了：不在的撤掉，别的名字不动
        names.set_drives(b"CQ");
        names.set_drives(b"CZ");
        let handles = Handles::default();
        for path in ["\\DosDevices", "\\??", "\\GLOBAL??", "\\??\\Global"] {
            let name = Name::absolute(path, OBJ_CASE_INSENSITIVE);
            let handle = names.open(&handles, &name, Kind::Directory, 1).unwrap_or_else(|e| panic!("{path}：{e:?}"));
            let Opened { object: Object::Directory(directory), .. } = handles.get(handle).unwrap() else { panic!() };
            let listed = names.list(&directory);
            let letters: Vec<String> = listed
                .iter()
                .map(|one| String::from_utf16_lossy(&one.name))
                .filter(|name| name.ends_with(':'))
                .collect();
            assert_eq!(letters, ["C:", "Z:"], "{path}");
            assert!(listed.iter().all(|one| one.kind == "SymbolicLink"));
            let drive = Name::absolute(&format!("{path}\\c:"), OBJ_CASE_INSENSITIVE);
            let handle = names.open(&handles, &drive, Kind::Link, SYMBOLIC_LINK_QUERY).unwrap();
            let Opened { object: Object::Link(link), .. } = handles.get(handle).unwrap() else { panic!() };
            assert_eq!(String::from_utf16_lossy(link.target()), "\\Device\\HarddiskVolume3");
        }
        let missing = Name::absolute("\\??\\D:", OBJ_CASE_INSENSITIVE);
        let status = names.open(&handles, &missing, Kind::Link, SYMBOLIC_LINK_QUERY).err();
        assert_eq!(status, Some(Status::OBJECT_NAME_NOT_FOUND));
        // `\??` 是目录不是链接；盘里头的归文件系统，不是名字树里的（Window/drives_link_question、_c_slash）
        for path in ["\\??", "\\??\\C:\\"] {
            let name = Name::absolute(path, OBJ_CASE_INSENSITIVE);
            let status = names.open(&handles, &name, Kind::Link, SYMBOLIC_LINK_QUERY).err();
            assert_eq!(status, Some(Status::OBJECT_TYPE_MISMATCH), "{path}");
        }
        // GLOBALROOT 指着空的，跟过去是根（Window/drives_link_globalroot）
        let root = Name::absolute("\\??\\GLOBALROOT\\KnownDlls", OBJ_CASE_INSENSITIVE);
        assert!(names.open(&handles, &root, Kind::Directory, 1).is_ok());
    }

    /// 电脑名第一次生成、存下来，以后读回同一个；文件坏了就重新生成（ADR 0215「后来」）
    #[test]
    fn computer_name_is_made_once_and_kept() {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let folder = std::env::temp_dir().join(format!("keainie-base-test-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = super::computer_name_in(&folder).unwrap();
        assert!(base_nt::start::valid_computer_name(&first), "{first}");
        assert_eq!(super::computer_name_in(&folder).unwrap(), first);
        std::fs::write(folder.join("computer-name"), "not a name\n").unwrap();
        let again = super::computer_name_in(&folder).unwrap();
        assert!(base_nt::start::valid_computer_name(&again), "{again}");
        assert_eq!(super::computer_name_in(&folder).unwrap(), again);
        // 机器号也是这样，两样各存各的
        let guid = super::machine_guid_in(&folder).unwrap();
        assert!(base_nt::system_keys::valid_machine_guid(&guid), "{guid}");
        assert_eq!(super::machine_guid_in(&folder).unwrap(), guid);
        assert_eq!(super::computer_name_in(&folder).unwrap(), again);
    }
}
