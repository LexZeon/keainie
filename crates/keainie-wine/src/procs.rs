//! 找环境里正在运行的 Wine 进程（macOS 的进程表，不启动 Wine）。
//!
//! 用途：有的程序会启动一个同名的新进程接手，自己以非零退出码结束（Steam 更新后重启，退出码 42）。
//! `keainie run` 在程序非零退出时看看有没有这样的接手进程，有就等它结束，不报失败（B32，ADR 0034）。
//!
//! 每个 Wine 进程的 unix 环境里有 `WINEPREFIX`（由 keainie 设好、一路继承），argv[0] 是 Windows 程序路径。
//! 用 `sysctl(KERN_PROCARGS2)` 读：同一用户的进程允许读，只是几次系统调用。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// 从程序路径（unix 或 Windows 形式）取不带 `.exe` 的小写文件名，用来比较是不是同一个程序。
pub fn exe_stem(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path).to_ascii_lowercase();
    name.strip_suffix(".exe").map(str::to_string).unwrap_or(name)
}

/// 解析 `KERN_PROCARGS2` 的结果：`argc`（i32），可执行文件路径，若干 `\0`，`argc` 个参数，然后是环境变量。
/// Wine 会就地改写 argv（去掉加载器那一项、把 argv[0] 换成 Windows 路径），参数后面会多出空串，
/// 所以环境变量取后面所有非空的串（末尾 macOS 自己加的几项也在里面，不影响按名字找）。
pub fn parse_procargs(data: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
    let argc = i32::from_ne_bytes(data.get(..4)?.try_into().ok()?);
    if argc < 0 {
        return None;
    }
    let rest = &data[4..];
    let exec_end = rest.iter().position(|b| *b == 0)?;
    let mut i = exec_end;
    while rest.get(i) == Some(&0) {
        i += 1;
    }
    let mut strings = rest[i..].split(|b| *b == 0);
    let argv: Vec<String> =
        strings.by_ref().take(argc as usize).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
    if argv.len() != argc as usize {
        return None;
    }
    let mut env = Vec::new();
    for s in strings.filter(|s| !s.is_empty()) {
        // 无法无损比较的前缀不能用于认领进程。
        if s.starts_with(b"WINEPREFIX=") && std::str::from_utf8(s).is_err() {
            return None;
        }
        env.push(String::from_utf8_lossy(s).into_owned());
    }
    Some((argv, env))
}

/// `KERN_PROCARGS2` 结果里的可执行文件路径（参数和环境变量前面那一项）。
pub fn exec_path(data: &[u8]) -> Option<String> {
    let rest = data.get(4..)?;
    let end = rest.iter().position(|b| *b == 0)?;
    (end != 0).then(|| String::from_utf8_lossy(&rest[..end]).into_owned())
}

/// 可执行文件在 `dir` 下面的进程的 pid（比如某个运行时里的 wine、wineserver）。
pub fn running_from(dir: &Path) -> Vec<u32> {
    // 内核给出映像的实际位置；管理根可以是用户指向外接盘的链接。
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
    matching_images(&dir, sys::all_pids(), sys::image_path)
}

fn matching_images(
    dir: &Path,
    ids: impl IntoIterator<Item = u32>,
    mut image: impl FnMut(u32) -> Option<PathBuf>,
) -> Vec<u32> {
    ids.into_iter().filter(|pid| image(*pid).is_some_and(|p| p.starts_with(dir))).collect()
}

#[cfg(any(target_os = "macos", test))]
fn image_result(buf: &[u8], reported: i32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let len = usize::try_from(reported).ok()?;
    let bytes = buf.get(..len)?;
    let path = bytes.strip_suffix(&[0]).or_else(|| (buf.get(len) == Some(&0)).then_some(bytes))?;
    if !path.starts_with(b"/") || path.contains(&0) {
        return None;
    }
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(path)))
}

fn has_prefix(env: &[String], prefix: &Path) -> bool {
    let mut values = env.iter().filter_map(|entry| entry.strip_prefix("WINEPREFIX="));
    prefix.is_absolute() && values.next().is_some_and(|p| Path::new(p) == prefix) && values.next().is_none()
}

/// 这个进程是不是这个环境里、这个程序的一个实例。
pub fn is_instance(argv: &[String], env: &[String], prefix: &Path, stem: &str) -> bool {
    has_prefix(env, prefix) && argv.first().is_some_and(|a0| exe_stem(a0) == stem)
}

/// 环境里正在运行的、程序名（不分大小写、不管 `.exe`）和 `program` 一样的 Wine 进程的 pid。
pub fn instances(prefix: &Path, program: &str) -> Vec<u32> {
    let stem = exe_stem(program);
    sys::all_pids()
        .into_iter()
        .filter(|pid| {
            sys::procargs(*pid)
                .and_then(|d| parse_procargs(&d))
                .is_some_and(|(argv, env)| is_instance(&argv, &env, prefix, &stem))
        })
        .collect()
}

/// 在 `since` 以后才开始的那些实例（ADR 0159）：程序非零退出时，接手的进程一定是这次启动以后才开的。
/// 以前启动前先扫一遍所有进程，记下已经开着的，要 7 毫秒左右；现在启动前什么都不用做，只在非零退出时看开始的时间。
/// 开始的时间和 `since` 用的是同一个钟（墙上时间）：这期间时钟往回拨了，接手的进程可能认不出来，和以前一样报退出码。
pub fn instances_since(prefix: &Path, program: &str, since: std::time::SystemTime) -> Vec<u32> {
    instances(prefix, program).into_iter().filter(|pid| started_since(*pid, since)).collect()
}

/// 这个进程是 `since` 以后才开始的。已经没了的不算
pub(crate) fn started_since(pid: u32, since: std::time::SystemTime) -> bool {
    sys::start_time(pid).is_some_and(|t| t >= since)
}

/// `KERN_PROC_PID` 给的 kinfo_proc 开头就是开始的时间（公开头文件 sys/sysctl.h、sys/proc.h：
/// kp_proc 的 p_un 里 64 位下两个指针和 timeval 一样大，timeval 是 8 字节的秒、4 字节的微秒）。
#[cfg(any(target_os = "macos", test))]
fn start_time_from(kinfo: &[u8]) -> Option<std::time::SystemTime> {
    let seconds = u64::try_from(i64::from_ne_bytes(kinfo.get(..8)?.try_into().ok()?)).ok()?;
    let micros = u32::try_from(i32::from_ne_bytes(kinfo.get(8..12)?.try_into().ok()?)).ok()?;
    (seconds > 0 && micros < 1_000_000).then(|| {
        std::time::UNIX_EPOCH
            + std::time::Duration::from_secs(seconds)
            + std::time::Duration::from_micros(micros.into())
    })
}

/// 这个进程是不是这个环境的 wineserver。
pub fn is_server(exec: &str, env: &[String], prefix: &Path) -> bool {
    Path::new(exec).file_name().is_some_and(|n| n == "wineserver") && has_prefix(env, prefix)
}

/// 这个环境的 wineserver 的 pid（没有在运行就是 None）。
pub fn server_pid(prefix: &Path) -> Option<u32> {
    sys::all_pids().into_iter().find(|pid| {
        sys::procargs(*pid).is_some_and(|d| {
            let exec = exec_path(&d).unwrap_or_default();
            parse_procargs(&d).is_some_and(|(_, env)| is_server(&exec, &env, prefix))
        })
    })
}

/// 这个环境里的所有 Wine 进程（unix 环境里 `WINEPREFIX` 是这个前缀的），不含 keainie 自己。
pub fn in_prefix(prefix: &Path) -> Vec<u32> {
    let me = std::process::id();
    sys::all_pids()
        .into_iter()
        .filter(|pid| *pid != me)
        .filter(|pid| {
            sys::procargs(*pid).and_then(|d| parse_procargs(&d)).is_some_and(|(_, env)| has_prefix(&env, prefix))
        })
        .collect()
}

// 子程序可能继承 WINEPREFIX。看守只处理仍在指定环境里的 Wine 加载器和服务端。
fn guarded_wine_process(data: &[u8], prefix: &Path) -> bool {
    exec_path(data).is_some_and(|exec| wine_image(&exec))
        && parse_procargs(data).is_some_and(|(_, env)| has_prefix(&env, prefix))
}

/// 环境里一个 Wine 进程是什么（ADR 0210）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// 这个环境的 wineserver。
    Server,
    /// Wine 自带的服务（services.exe 和它起的服务进程）。
    Service,
    /// 别的：用户的程序、安装程序、桌面进程、程序自己装的服务，还有认不出来的。
    Program,
}

/// Wine 自带、以服务身份运行的程序。Wine 里 services.exe 和服务进程（叫 StartServiceCtrlDispatcher 的）会把自己标成系统进程，
/// 没有别的进程时 wineserver 就开始倒计时退出（Wine 源码 server/process.c、programs/services/rpc.c、dlls/sechost/service.c，
/// LGPL，只当对接的依据）。只认 Wine 自带的这些：程序自己装的服务算 [`Role::Program`]，认不出来只会多等，不会误停。
const WINE_SERVICES: [&str; 10] = [
    "services.exe",
    "winedevice.exe",
    "plugplay.exe",
    "svchost.exe",
    "rpcss.exe",
    "spoolsv.exe",
    "winmgmt.exe",
    "wuauserv.exe",
    "termsv.exe",
    "presentationfontcache.exe",
];

/// 按可执行文件和 argv（Wine 把 argv[0] 换成了 Windows 路径）认这个 Wine 进程。
pub fn role(exec: &str, argv: &[String]) -> Role {
    if Path::new(exec).file_name().is_some_and(|n| n == "wineserver") {
        return Role::Server;
    }
    let line = argv.join(" ").to_ascii_lowercase();
    let Some(rest) = line.strip_prefix(r"c:\windows\system32\").or_else(|| line.strip_prefix(r"c:\windows\syswow64\"))
    else {
        return Role::Program;
    };
    let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
    // msiexec 平时是装程序的（算程序），只带一个 /V（或 -V）、别的什么都不做时才是 Windows Installer 服务。
    // Wine 的 programs/msiexec 认整个选项、不分大小写，有安装工作时先装（Codex T-221，ADR 0212）
    let only_service = matches!(args.split_whitespace().collect::<Vec<_>>()[..], ["/v" | "-v"]);
    let service = WINE_SERVICES.contains(&name) || (name == "msiexec.exe" && only_service);
    if service {
        Role::Service
    } else {
        Role::Program
    }
}

/// 一个环境的会话现在怎样（ADR 0210）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    /// 这个环境的 wineserver 没在运行（和以前 `wineserver -w` 立即返回一样，别的进程不管）。
    Gone,
    /// wineserver 在，只剩 Wine 自带的服务：没有程序要用它，是留着等下次启动的。
    Idle,
    /// wineserver 在，还有程序（或认不出来的进程）。
    Busy,
    /// 说不准（ADR 0212）：有 Wine 进程读不到它在哪个环境、是什么，或者进程表都没读到。不当空着，也不当没了
    Unsure,
}

/// 由环境里各个 Wine 进程的身份得出会话状态。
pub fn session_of(roles: impl IntoIterator<Item = Role>) -> Session {
    let (mut server, mut program) = (false, false);
    for r in roles {
        server |= r == Role::Server;
        program |= r == Role::Program;
    }
    match (server, program) {
        (false, _) => Session::Gone,
        (true, false) => Session::Idle,
        (true, true) => Session::Busy,
    }
}

/// 扫描时看到的一个进程（ADR 0212）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sighting {
    /// 这个环境里的 Wine 进程，是什么
    Is(Role),
    /// 不是这个环境的 Wine 进程
    Other,
    /// 是 Wine 的，但读不到它在哪个环境、是什么（刚开始、正要退出、读的时候变了）
    Unsure,
}

fn wine_image(path: &str) -> bool {
    let name = Path::new(path).file_name().and_then(|s| s.to_str());
    matches!(name, Some("wine" | "wine64" | "wine-preloader" | "wine64-preloader" | "wineserver"))
}

/// 一个进程：`data` 是 `KERN_PROCARGS2` 读到的（读不到是 None），`image` 是它的映像路径（只在读不到时要）。
/// 只看 Wine 的加载器和服务端（和看守认的一样），别的 unix 进程不算。
pub fn sighting(data: Option<&[u8]>, image: Option<&Path>, prefix: &Path) -> Sighting {
    let exec = data.and_then(exec_path).or_else(|| image.map(|p| p.to_string_lossy().into_owned()));
    match exec {
        Some(exec) if wine_image(&exec) => match data.and_then(parse_procargs) {
            Some((argv, env)) if has_prefix(&env, prefix) => Sighting::Is(role(&exec, &argv)),
            Some(_) => Sighting::Other,
            None => Sighting::Unsure,
        },
        _ => Sighting::Other,
    }
}

/// 由扫描看到的得出会话状态（`listed`：进程表读到了没有）。有说不准的进程时，只有「确实有程序在用」能确定，
/// 空着、没了都不能确定：读不到的那个可能就是程序，也可能就是服务端。
pub fn session_from(listed: bool, seen: impl IntoIterator<Item = Sighting>) -> Session {
    if !listed {
        return Session::Unsure;
    }
    let (mut roles, mut unsure) = (Vec::new(), false);
    for s in seen {
        match s {
            Sighting::Is(r) => roles.push(r),
            Sighting::Unsure => unsure = true,
            Sighting::Other => {}
        }
    }
    match session_of(roles) {
        Session::Busy => Session::Busy,
        _ if unsure => Session::Unsure,
        known => known,
    }
}

/// 这个环境现在的会话。
pub fn session(prefix: &Path) -> Session {
    let me = std::process::id();
    let pids = sys::all_pids();
    let listed = !pids.is_empty();
    session_from(
        listed,
        pids.into_iter().filter(|pid| *pid != me).map(|pid| {
            let data = sys::procargs(pid);
            let image = if data.is_none() { sys::image_path(pid) } else { None };
            sighting(data.as_deref(), image.as_deref(), prefix)
        }),
    )
}

/// 环境里开着的用户程序叫什么（exe 的文件名，不重复）。桌面、控制台窗口、`start` 这些 Wine 自己开的不算；
/// 它们在 `C:\windows` 里（`start` 在里面的 `command`），用户自己的程序也叫这几个名字的要算
pub fn programs(prefix: &Path) -> Vec<String> {
    let me = std::process::id();
    let mine = sys::all_pids().into_iter().filter(|pid| *pid != me);
    let mut names: Vec<String> = mine.filter_map(|pid| program_name(&sys::procargs(pid)?, prefix)).collect();
    names.sort();
    names.dedup();
    names
}

fn program_name(data: &[u8], prefix: &Path) -> Option<String> {
    const OWN: [&str; 3] = ["explorer.exe", "conhost.exe", "start.exe"];
    if sighting(Some(data), None, prefix) != Sighting::Is(Role::Program) {
        return None;
    }
    let (argv, _) = parse_procargs(data)?;
    let path = argv.first()?.to_ascii_lowercase().replace('/', r"\");
    let name = argv.first()?.rsplit(['\\', '/']).next()?.to_string();
    let own = path.starts_with(r"c:\windows\") && OWN.contains(&name.to_ascii_lowercase().as_str());
    (!name.is_empty() && !own).then_some(name)
}

/// 连续几次看到空着才停（ADR 0212）：交接时旧程序刚走、新的还没读到，只会空一下（Codex T-221）。每次之间等 0.1 秒，约 0.2 秒
pub const STEADY: usize = 3;

/// 等会话结束（为了能测试，扫描、停服务端、等一会都由调用方给）：连续 [`STEADY`] 次看到空着（只剩留着的服务端和 Wine 的服务）
/// 才停一次服务端；还有程序、说不准就只等，不动它。会话没了返回 true；`more` 说时间到了，最后再看一次，还没没就返回 false。
pub fn settle(mut scan: impl FnMut() -> Session, mut stop: impl FnMut(), mut more: impl FnMut() -> bool) -> bool {
    let (mut idle, mut stopped) = (0, false);
    loop {
        match scan() {
            Session::Gone => return true,
            Session::Idle => {
                idle += 1;
                if idle >= STEADY && !stopped {
                    stop();
                    stopped = true;
                }
            }
            Session::Busy | Session::Unsure => idle = 0,
        }
        if !more() {
            return scan() == Session::Gone;
        }
    }
}

/// 进程还在不在。
pub fn alive(pid: u32) -> bool {
    sys::alive(pid)
}

/// 用 SIGKILL 结束进程。
pub fn kill(pid: u32) {
    sys::kill9(pid);
}

/// 看守的循环（为了能测试，扫描、查活、等待都由调用方给）：程序还活着，而这个环境的 wineserver 起来以后又没了、
/// 连续 3 次都没有新的，就返回 true。程序结束或者 `done` 置位时返回 false。
pub fn guard_loop(
    child: u32,
    done: &AtomicBool,
    mut find_server: impl FnMut() -> Option<u32>,
    mut is_alive: impl FnMut(u32) -> bool,
    mut sleep: impl FnMut(),
) -> bool {
    let (mut server, mut misses) = (None, 0);
    loop {
        if done.load(Ordering::SeqCst) || !is_alive(child) {
            return false;
        }
        match server {
            Some(p) if is_alive(p) => misses = 0,
            _ => match find_server() {
                Some(p) => (server, misses) = (Some(p), 0),
                // 还没见过服务端（刚启动、或者读不到进程信息）时什么也不做
                None if server.is_some() => {
                    misses += 1;
                    if misses >= 3 {
                        return true;
                    }
                }
                None => {}
            },
        }
        sleep();
    }
}

/// wineserver 看守（ADR 0081）：wineserver 意外退出后，这个环境里的程序没法再运行，却可能卡着不退出。
/// 独占全屏的游戏这时会一直占着显示器：屏幕停在游戏切过去的低分辨率、被 Wine 接管。
/// 后台每 2 秒看一次；发现这种情况就结束这个环境里剩下的所有进程（macOS 随之把显示器还原），返回 true。
pub fn guard_server(prefix: PathBuf, child: u32, done: Arc<AtomicBool>) -> std::thread::JoinHandle<bool> {
    std::thread::spawn(move || {
        let dead = guard_loop(
            child,
            &done,
            || server_pid(&prefix),
            alive,
            || std::thread::sleep(std::time::Duration::from_secs(2)),
        );
        if dead && !done.load(Ordering::SeqCst) {
            for pid in in_prefix(&prefix) {
                if !done.load(Ordering::SeqCst) && sys::procargs(pid).is_some_and(|d| guarded_wine_process(&d, &prefix))
                {
                    kill(pid);
                }
            }
        }
        dead
    })
}

#[cfg(target_os = "macos")]
mod sys {
    use std::os::raw::{c_int, c_uint, c_void};

    extern "C" {
        // libproc（在 libSystem 里）
        fn proc_listallpids(buffer: *mut c_void, buffersize: c_int) -> c_int;
        fn proc_pidpath(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
        fn kill(pid: c_int, sig: c_int) -> c_int;
        fn __error() -> *mut c_int;
        fn sysctl(
            name: *mut c_int,
            namelen: c_uint,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *mut c_void,
            newlen: usize,
        ) -> c_int;
    }

    const CTL_KERN: c_int = 1;
    const KERN_PROC: c_int = 14;
    const KERN_PROC_PID: c_int = 1;
    const KERN_PROCARGS2: c_int = 49;

    /// 进程从什么时候开始（man 3 sysctl 的 KERN_PROC_PID）。进程已经没了，sysctl 成功但长度是 0
    pub fn start_time(pid: u32) -> Option<std::time::SystemTime> {
        let mut mib = [CTL_KERN, KERN_PROC, KERN_PROC_PID, c_int::try_from(pid).ok()?];
        // kinfo_proc 在 64 位下是 648 字节，留出余量
        let mut buf = [0u8; 1024];
        let mut size = buf.len();
        // SAFETY: buf 可写，size 是它的长度；mib 长度 4 和 namelen 一致。
        let ok =
            unsafe { sysctl(mib.as_mut_ptr(), 4, buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) } == 0;
        ok.then_some(()).and_then(|()| super::start_time_from(buf.get(..size)?))
    }

    pub fn all_pids() -> Vec<u32> {
        // 进程数会变，留出余量；不够就加倍再试。
        let mut cap = 4096usize;
        loop {
            let mut buf = vec![0 as c_int; cap];
            let bytes = (cap * std::mem::size_of::<c_int>()) as c_int;
            // SAFETY: buf 有 cap 个 c_int，传入的字节数和它一致；返回值是写入的 pid 个数。
            let n = unsafe { proc_listallpids(buf.as_mut_ptr().cast(), bytes) };
            if n < 0 {
                return Vec::new();
            }
            let n = n as usize;
            if n < cap {
                buf.truncate(n);
                return buf.into_iter().filter(|p| *p > 0).map(|p| p as u32).collect();
            }
            cap *= 2;
        }
    }

    const SIGKILL: c_int = 9;
    const EPERM: c_int = 1;

    pub fn alive(pid: u32) -> bool {
        // SAFETY: 信号 0 只检查进程在不在、能不能发信号，不发任何信号；errno 读的是本线程的。
        unsafe { kill(pid as c_int, 0) == 0 || *__error() == EPERM }
    }

    pub fn kill9(pid: u32) {
        if pid > 1 {
            // SAFETY: 只给 pid > 1 的进程发 SIGKILL（调用方只传这个环境里的 Wine 进程）。
            unsafe { kill(pid as c_int, SIGKILL) };
        }
    }

    /// 迁移运行时只需要映像路径。看不到或进程已经退出时返回 None。
    pub fn image_path(pid: u32) -> Option<std::path::PathBuf> {
        let pid = c_int::try_from(pid).ok()?;
        // macOS SDK 的 PROC_PIDPATHINFO_MAXSIZE 为 4 * MAXPATHLEN。
        let mut buf = [0u8; 4 * 1024];
        // SAFETY: buf 是可写缓冲区，大小与传给 libproc 的字节数一致。
        let n = unsafe { proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        super::image_result(&buf, n)
    }

    pub fn procargs(pid: u32) -> Option<Vec<u8>> {
        let mut mib = [CTL_KERN, KERN_PROCARGS2, pid as c_int];
        let mut size = 0usize;
        // SAFETY: 先只取大小（oldp 为空），再按这个大小分配缓冲区读；mib 长度 3 和 namelen 一致。
        unsafe {
            if sysctl(mib.as_mut_ptr(), 3, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) != 0 || size == 0 {
                return None;
            }
            let mut buf = vec![0u8; size];
            if sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) != 0 {
                return None;
            }
            buf.truncate(size);
            Some(buf)
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod sys {
    pub fn all_pids() -> Vec<u32> {
        Vec::new()
    }
    pub fn alive(_pid: u32) -> bool {
        false
    }
    pub fn kill9(_pid: u32) {}
    pub fn image_path(_pid: u32) -> Option<std::path::PathBuf> {
        None
    }
    pub fn start_time(_pid: u32) -> Option<std::time::SystemTime> {
        None
    }
    pub fn procargs(_pid: u32) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(line: &[&str]) -> Vec<String> {
        line.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn wine_services_are_known_by_their_windows_path() {
        let server = "/rt/bin/wineserver";
        let loader = "/rt/bin/wine-preloader";
        assert_eq!(role(server, &argv(&["/rt/bin/wineserver", "-p30"])), Role::Server);
        for line in [
            &[r"C:\windows\system32\services.exe"][..],
            &[r"C:\windows\system32\winedevice.exe"],
            &[r"C:\windows\system32\plugplay.exe"],
            &[r"C:\windows\system32\svchost.exe", "-k", "LocalServiceNetworkRestricted"],
            &[r"C:\WINDOWS\SysWOW64\RPCSS.EXE"],
            &[r"C:\windows\system32\msiexec.exe", "/V"],
            &[r"C:\windows\system32\services.exe", ""],
        ] {
            assert_eq!(role(loader, &argv(line)), Role::Service, "{line:?}");
        }
        for line in [
            &[r"C:\windows\system32\msiexec.exe", "/i", r"C:\setup.msi"][..],
            &[r"C:\windows\system32\notepad.exe"],
            &[r"C:\windows\system32\explorer.exe", "/desktop"],
            &[r"C:\windows\system32\services.exe.bak"],
            &[r"C:\windows\system32\sub\services.exe"],
            &[r"C:\Program Files\Game\services.exe"],
            &[r"D:\windows\system32\services.exe"],
            &["/rt/bin/wine", "game.exe"],
            &[],
        ] {
            assert_eq!(role(loader, &argv(line)), Role::Program, "{line:?}");
        }
    }

    #[test]
    fn session_is_idle_only_with_a_server_and_wine_services() {
        use Role::*;
        assert_eq!(session_of([]), Session::Gone);
        // 没有服务端：和以前 `wineserver -w` 一样当作结束了
        assert_eq!(session_of([Service, Program]), Session::Gone);
        assert_eq!(session_of([Server]), Session::Idle);
        assert_eq!(session_of([Service, Server, Service]), Session::Idle);
        assert_eq!(session_of([Server, Service, Program]), Session::Busy);
        assert_eq!(session_of([Program, Server]), Session::Busy);
    }

    #[test]
    fn settle_stops_an_idle_server_once_and_never_a_busy_one() {
        use Session::*;
        // 依次看到的会话、最多等几次；结果、停了几次
        let cases: [(&[Session], usize, bool, usize); 7] = [
            (&[Gone], 5, true, 0),
            (&[Idle, Idle, Gone], 5, true, 0),
            (&[Idle, Idle, Idle, Gone], 5, true, 1),
            (&[Busy, Busy, Idle, Idle, Idle, Gone], 9, true, 1),
            (&[Busy; 20], 5, false, 0),
            (&[Idle; 20], 5, false, 1),
            // 空闲时停过一次以后又来了程序：只等，不再停
            (&[Idle, Idle, Idle, Busy, Busy, Idle, Idle, Idle, Gone], 12, true, 1),
        ];
        for (seen, limit, gone, stops) in cases {
            let (mut at, mut stopped, mut waits) = (0, 0, 0);
            let result = settle(
                || {
                    let s = seen[at.min(seen.len() - 1)];
                    at += 1;
                    s
                },
                || stopped += 1,
                || {
                    waits += 1;
                    waits <= limit
                },
            );
            assert_eq!((result, stopped), (gone, stops), "{seen:?}");
        }
    }
    #[test]
    fn msiexec_is_a_service_only_when_it_has_nothing_else_to_do() {
        // Codex T-221：选项要整个是 /V（Wine 的 programs/msiexec 不分大小写、也认 -V），后面还有安装工作的算程序
        let loader = "/rt/bin/wine-preloader";
        let msiexec = r"C:\windows\system32\msiexec.exe";
        for (rest, expected) in [
            (&["/V"][..], Role::Service),
            (&["/v", ""], Role::Service),
            (&["-V"], Role::Service),
            (&["/Version", "/i", "sample.msi"], Role::Program),
            (&["/V", "/i", "sample.msi"], Role::Program),
            (&["/i", "sample.msi", "/V"], Role::Program),
            (&["/Vx"], Role::Program),
            (&[], Role::Program),
        ] {
            let line: Vec<&str> = std::iter::once(msiexec).chain(rest.iter().copied()).collect();
            assert_eq!(role(loader, &argv(&line)), expected, "{rest:?}");
        }
    }

    /// 照给的会话一个一个看，最多等 `limit` 次；返回结果和在第几次看以后停的
    fn settle_on(seen: &[Session], limit: usize) -> (bool, Vec<usize>) {
        let (at, mut stops, mut waits) = (Cell::new(0), Vec::new(), 0);
        let result = settle(
            || {
                let s = seen[at.get().min(seen.len() - 1)];
                at.set(at.get() + 1);
                s
            },
            || stops.push(at.get()),
            || {
                waits += 1;
                waits <= limit
            },
        );
        (result, stops)
    }

    #[test]
    fn settle_stops_only_after_steady_idleness() {
        use Session::*;
        // 交接时只空了一下：不停（Codex T-221）
        assert_eq!(settle_on(&[Busy, Idle, Busy, Gone], 9), (true, vec![]));
        assert_eq!(settle_on(&[Idle, Idle, Busy, Idle, Idle, Busy, Gone], 9), (true, vec![]));
        // 连续三次都空着才停，停一次
        assert_eq!(settle_on(&[Busy, Idle, Idle, Idle, Gone], 9), (true, vec![4]));
        assert_eq!(settle_on(&[Idle; 20], 9), (false, vec![3]));
        // 读不全的那次不算空着
        assert_eq!(settle_on(&[Idle, Idle, Unsure, Idle, Idle, Busy, Gone], 9), (true, vec![]));
        assert_eq!(settle_on(&[Unsure; 20], 9), (false, vec![]));
    }

    #[test]
    fn settle_looks_once_more_when_time_is_up() {
        use Session::*;
        // 等到时间了，最后再看一次：这时没了就算没了
        assert_eq!(settle_on(&[Busy, Busy, Gone], 1), (true, vec![]));
        assert_eq!(settle_on(&[Busy, Busy, Busy], 1), (false, vec![]));
    }

    #[test]
    fn what_a_scan_sees_in_one_process() {
        use std::path::Path;
        let prefix = Path::new("/envs/a/prefix");
        // KERN_PROCARGS2 的样子：argc、可执行文件、参数、环境变量
        let args = |exec: &str, argv: &[&str], env: &[&str]| {
            let mut d = (argv.len() as i32).to_ne_bytes().to_vec();
            d.extend_from_slice(exec.as_bytes());
            d.extend_from_slice(&[0, 0, 0]);
            for s in argv.iter().chain(env) {
                d.extend_from_slice(s.as_bytes());
                d.push(0);
            }
            d
        };
        let here = "WINEPREFIX=/envs/a/prefix";
        let game = args("/rt/bin/wine-preloader", &[r"C:\game\game.exe"], &[here]);
        let service = args("/rt/bin/wine-preloader", &[r"C:\windows\system32\services.exe"], &[here]);
        let server = args("/rt/bin/wineserver", &["/rt/bin/wineserver", "-p30"], &[here]);
        let elsewhere = args("/rt/bin/wine-preloader", &[r"C:\game\game.exe"], &["WINEPREFIX=/envs/b/prefix"]);
        let shell = args("/bin/zsh", &["-zsh"], &[here]);
        let wine = Some(Path::new("/rt/bin/wine-preloader"));
        assert_eq!(sighting(Some(&game), wine, prefix), Sighting::Is(Role::Program));
        assert_eq!(sighting(Some(&service), wine, prefix), Sighting::Is(Role::Service));
        assert_eq!(sighting(Some(&server), Some(Path::new("/rt/bin/wineserver")), prefix), Sighting::Is(Role::Server));
        assert_eq!(sighting(Some(&elsewhere), wine, prefix), Sighting::Other);
        assert_eq!(sighting(Some(&shell), Some(Path::new("/bin/zsh")), prefix), Sighting::Other);
        // 读不到参数、读到的对不上（说有 9 个参数，只有 2 个串）：是 Wine 的就不能确定
        assert_eq!(sighting(None, wine, prefix), Sighting::Unsure);
        let mut broken = game.clone();
        broken[..4].copy_from_slice(&9i32.to_ne_bytes());
        assert_eq!(sighting(Some(&broken), wine, prefix), Sighting::Unsure);
        assert_eq!(sighting(None, Some(Path::new("/usr/sbin/cfprefsd")), prefix), Sighting::Other);
        // 连映像都看不到（已经退出、不是这个用户的）：不算
        assert_eq!(sighting(None, None, prefix), Sighting::Other);
        // 说给用户听的名字：只有用户的程序有
        let desktop = args("/rt/bin/wine-preloader", &[r"C:\windows\system32\Explorer.exe", "/desktop"], &[here]);
        let names = [&game, &service, &server, &elsewhere, &shell, &desktop].map(|data| program_name(data, prefix));
        assert_eq!(names, [Some("game.exe".to_string()), None, None, None, None, None]);
        let name_of = |path: &str| program_name(&args("/rt/bin/wine-preloader", &[path], &[here]), prefix);
        for own in [r"C:\windows\explorer.exe", r"C:\windows\command\start.exe", r"C:/Windows/System32/conhost.exe"] {
            assert_eq!(name_of(own), None, "{own}");
        }
        for (path, name) in [(r"C:\game\Start.exe", "Start.exe"), (r"D:\windows\explorer.exe", "explorer.exe")] {
            assert_eq!(name_of(path).as_deref(), Some(name));
        }
    }

    #[test]
    fn a_session_with_unsure_processes_is_never_idle() {
        use Sighting::{Is, Other, Unsure};
        let idle = [Is(Role::Server), Is(Role::Service)];
        assert_eq!(session_from(true, idle), Session::Idle);
        assert_eq!(session_from(true, [idle[0], idle[1], Unsure]), Session::Unsure);
        assert_eq!(session_from(true, [Unsure]), Session::Unsure, "服务端可能就是读不到的那个");
        assert_eq!(session_from(true, [Unsure, Is(Role::Program)]), Session::Unsure, "同上");
        assert_eq!(session_from(true, [idle[0], Unsure, Is(Role::Program)]), Session::Busy);
        assert_eq!(session_from(true, [Is(Role::Program), Other]), Session::Gone);
        assert_eq!(session_from(true, [Other, Other]), Session::Gone);
        // 进程表都没读到
        assert_eq!(session_from(false, []), Session::Unsure);
    }

    use std::cell::{Cell, RefCell};

    /// 按「第几次看」给出 wineserver 和程序活没活着，跑看守的循环。
    fn run_guard(server_at: &[Option<u32>], child_alive_ticks: u32, done_at: Option<u32>) -> (bool, u32) {
        let tick = Cell::new(0u32);
        let found = RefCell::new(server_at.to_vec());
        let done = AtomicBool::new(false);
        let killed = guard_loop(
            7,
            &done,
            || {
                let i = tick.get() as usize;
                found.borrow().get(i).copied().flatten()
            },
            |pid| {
                let i = tick.get() as usize;
                if pid == 7 {
                    return tick.get() < child_alive_ticks;
                }
                // 服务端：这一轮的扫描结果里还是它，就算活着
                found.borrow().get(i).copied().flatten() == Some(pid)
            },
            || {
                tick.set(tick.get() + 1);
                if done_at == Some(tick.get()) {
                    done.store(true, Ordering::SeqCst);
                }
            },
        );
        (killed, tick.get())
    }

    #[test]
    fn guard_kills_only_after_the_server_died_under_a_live_program() {
        // 服务端起来以后死了，程序还活着：连续 3 次看不到才动手
        let (killed, ticks) = run_guard(&[None, Some(50), Some(50), None, None, None, None], 100, None);
        assert!(killed);
        assert_eq!(ticks, 5);
        // 程序先正常结束：服务端随后退出不算
        assert!(!run_guard(&[Some(50), Some(50), None, None, None, None], 2, None).0);
        // 主线程说结束了（child.wait 返回）
        assert!(!run_guard(&[Some(50), None, None, None, None, None], 100, Some(1)).0);
        // 一直没找到服务端（读不到进程信息）：不动手
        assert!(!run_guard(&[None; 8], 8, None).0);
        // 服务端换了一个（新的起来了）：接着看新的
        assert!(!run_guard(&[Some(50), None, Some(60), Some(60), Some(60), Some(60)], 6, None).0);
    }

    #[test]
    fn finds_the_server_of_one_prefix() {
        let env = |p: &str| vec![format!("WINEPREFIX={p}"), "HOME=/Users/a".to_string()];
        assert!(is_server("/rt/bin/wineserver", &env("/e/game/prefix"), Path::new("/e/game/prefix")));
        assert!(!is_server("/rt/bin/wineserver", &env("/e/steam/prefix"), Path::new("/e/game/prefix")));
        assert!(!is_server("/rt/bin/wine", &env("/e/game/prefix"), Path::new("/e/game/prefix")));
        assert!(!is_server("/rt/bin/wineserver", &env("/e/game/prefix2"), Path::new("/e/game/prefix")));
    }

    fn procargs(argv: &[&str], env: &[&str]) -> Vec<u8> {
        let mut d = (argv.len() as i32).to_ne_bytes().to_vec();
        d.extend_from_slice(b"/opt/wine/bin/wine\0\0\0\0");
        for s in argv.iter().chain(env) {
            d.extend_from_slice(s.as_bytes());
            d.push(0);
        }
        d.extend_from_slice(b"\0ptr_munge=\0");
        d
    }

    #[test]
    fn migration_uses_only_image_paths() {
        use std::os::unix::ffi::OsStrExt;
        let root = Path::new(std::ffi::OsStr::from_bytes(b"/runtime-\xff"));
        let ids = [12, 34, 56, 78];
        let matches = matching_images(root, ids, |pid| match pid {
            12 => Some(root.join("bin/wine")),
            34 => Some(PathBuf::from("/other/bin/wine")),
            56 => Some(PathBuf::from(std::ffi::OsStr::from_bytes(b"/runtime-\xff2/bin/wine"))),
            _ => None, // 已退出或没有查看权限
        });
        assert_eq!(matches, [12]);
        let raw = b"/test-\xff/bin/wine\0";
        assert_eq!(image_result(raw, (raw.len() - 1) as i32).unwrap().as_os_str().as_bytes(), &raw[..raw.len() - 1]);
        for len in [-1, 0, 4097] {
            assert!(image_result(raw, len).is_none());
        }
        assert_eq!(image_result(raw, raw.len() as i32), image_result(raw, (raw.len() - 1) as i32));
        assert!(image_result(b"/unterminated", 13).is_none());
        assert!(image_result(b"/inside\0extra\0", 13).is_none());
        assert!(image_result(b"x", 1).is_none());
    }

    #[test]
    fn stems_ignore_case_dirs_and_exe() {
        assert_eq!(exe_stem(r"C:\Program Files (x86)\Steam\steam.exe"), "steam");
        assert_eq!(exe_stem("/Users/x/.keainie/envs/s/prefix/drive_c/Program Files (x86)/Steam/Steam.exe"), "steam");
        assert_eq!(exe_stem("cmd"), "cmd");
        assert_eq!(exe_stem("Setup.EXE"), "setup");
    }

    #[test]
    fn an_empty_image_name_is_unavailable() {
        let record = [0u8; 5];
        assert_eq!(exec_path(&record), None);
    }

    #[test]
    fn executable_path_can_be_read_from_complete_arguments() {
        assert_eq!(exec_path(&procargs(&["a"], &[])).as_deref(), Some("/opt/wine/bin/wine"));
        assert_eq!(exec_path(b"\x01\0\0\0no-nul"), None);
        assert_eq!(exec_path(b"\x01"), None);
    }

    #[test]
    fn parses_and_matches_wine_process() {
        let prefix = Path::new("/Users/x/.keainie/envs/steam/prefix");
        let d = procargs(
            &[r"C:\Program Files (x86)\Steam\steam.exe", "-silent"],
            &["WINEDEBUG=-all", "WINEPREFIX=/Users/x/.keainie/envs/steam/prefix", "WINEMSYNC=1"],
        );
        let (argv, env) = parse_procargs(&d).unwrap();
        assert_eq!(argv.len(), 2);
        // 环境变量之后还有 macOS 自己加的几项（ptr_munge= 等），也会读进来
        assert!(
            env.starts_with(&["WINEDEBUG=-all".into(), "WINEPREFIX=/Users/x/.keainie/envs/steam/prefix".into()]),
            "{env:?}"
        );
        assert!(is_instance(&argv, &env, prefix, "steam"));
        // 别的环境、别的程序都不算
        assert!(!is_instance(&argv, &env, Path::new("/Users/x/.keainie/envs/other/prefix"), "steam"));
        assert!(!is_instance(&argv, &env, prefix, "steamwebhelper"));
        // 前缀只是另一个环境的开头也不算
        let d2 = procargs(&["steam.exe"], &["WINEPREFIX=/Users/x/.keainie/envs/steam/prefix2"]);
        let (a2, e2) = parse_procargs(&d2).unwrap();
        assert!(!is_instance(&a2, &e2, prefix, "steam"));
    }

    #[test]
    fn prefixes_are_whole_paths_even_with_spaces_and_trailing_slashes() {
        let prefix = Path::new("/apps/我的 & Games/kw");
        let argv = vec!["game.exe".into()];
        for (values, expected) in [
            (vec!["WINEPREFIX=/apps/我的 & Games/kw/"], true),
            (vec!["WINEPREFIX=/apps/我的 & Games/kw2"], false),
            (vec!["OTHER_WINEPREFIX=/apps/我的 & Games/kw"], false),
            (vec!["WINEPREFIX=/apps/我的 & Games/kw", "WINEPREFIX=/other"], false),
        ] {
            let (_, env) = parse_procargs(&procargs(&["game.exe"], &values)).unwrap();
            assert_eq!(is_instance(&argv, &env, prefix, "game"), expected);
            assert_eq!(is_server("/rt/bin/wineserver", &env, prefix), expected);
        }
    }

    #[test]
    fn a_native_helper_with_an_inherited_prefix_is_left_alone() {
        let prefix = Path::new("/test/kw");
        let mut data = procargs(&["game.exe"], &["WINEPREFIX=/test/kw/"]);
        assert!(guarded_wine_process(&data, prefix));
        assert!(!guarded_wine_process(&data, Path::new("/test/kw2")));
        let exec_end = 4 + b"/opt/wine/bin/wine".len();
        data[exec_end - 4..exec_end].copy_from_slice(b"tool");
        assert!(!guarded_wine_process(&data, prefix));
    }

    #[test]
    fn handles_wine_rewritten_argv() {
        // 实测（restart-probe 的子进程）：argc 是 4，但 Wine 改写后只剩 3 个参数，后面跟着空串，然后才是环境变量
        let d = procargs(
            &[r"Z:\Users\x\restart-probe-x86_64.exe", "child", "3", ""],
            &["", "WINEPREFIX=/p", "WINEDEBUG=-all"],
        );
        let (argv, env) = parse_procargs(&d).unwrap();
        assert_eq!(exe_stem(&argv[0]), "restart-probe-x86_64");
        assert!(env.contains(&"WINEPREFIX=/p".to_string()), "{env:?}");
        assert!(is_instance(&argv, &env, Path::new("/p"), "restart-probe-x86_64"));
    }

    #[test]
    fn rejects_truncated_procargs() {
        assert!(parse_procargs(&[1, 0]).is_none());
        let mut d = 5i32.to_ne_bytes().to_vec();
        d.extend_from_slice(b"/bin/x\0only-one\0");
        assert!(parse_procargs(&d).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "需要手动运行的 macOS 进程接口冒烟检查"]
    fn reads_own_process() {
        // 自己的进程一定读得到，argv[0] 是测试程序本身
        let pid = std::process::id();
        assert!(sys::all_pids().contains(&pid));
        let (argv, _env) = parse_procargs(&sys::procargs(pid).unwrap()).unwrap();
        assert!(!argv.is_empty());
    }

    #[test]
    fn start_time_comes_from_the_front_of_kinfo_proc() {
        let mut kinfo = vec![0u8; 648];
        kinfo[..8].copy_from_slice(&1_797_000_000i64.to_ne_bytes());
        kinfo[8..12].copy_from_slice(&250_000i32.to_ne_bytes());
        let at = start_time_from(&kinfo).unwrap();
        assert_eq!(at.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(), 1_797_000_000_250);
        // 2100 年：秒数超过 4 个字节，要整整读 8 个
        kinfo[..8].copy_from_slice(&4_102_444_800i64.to_ne_bytes());
        assert_eq!(
            start_time_from(&kinfo).unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
            4_102_444_800
        );
        assert_eq!(start_time_from(&kinfo[..4]), None, "太短");
        kinfo[8..12].copy_from_slice(&1_000_000i32.to_ne_bytes());
        assert_eq!(start_time_from(&kinfo), None, "微秒不对");
        assert_eq!(start_time_from(&[0u8; 648]), None, "没有开始时间");
    }

    /// 给下面的测试当冒充的 Wine 程序：什么都不做，待一会儿
    #[test]
    #[ignore = "只给 only_instances_started_after_launch_count 当子进程"]
    fn pretend_wine_program() {
        if std::env::var_os("KEAINIE_PRETEND_WINE").is_some() {
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
    }

    /// 真的开两个冒充 Wine 程序的进程（argv[0] 是 Windows 路径、带 WINEPREFIX），中间记一个时间：只有后开的那个算接手的（ADR 0159）
    #[cfg(target_os = "macos")]
    #[test]
    fn only_instances_started_after_launch_count() {
        use std::os::unix::process::CommandExt;
        let prefix = std::env::temp_dir().join(format!("keainie-since-{}", std::process::id()));
        // 系统自带的程序（/bin/sleep 这些）macOS 不给别的进程看环境变量，Wine 不是：用这个测试程序自己冒充
        let fake = || {
            std::process::Command::new(std::env::current_exe().unwrap())
                .arg0(r"C:\Program Files\Demo\Demo.exe")
                .args(["--exact", "procs::tests::pretend_wine_program", "--ignored", "--quiet"])
                .env("WINEPREFIX", &prefix)
                .env("KEAINIE_PRETEND_WINE", "1")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let mut old = fake();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let since = std::time::SystemTime::now();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let mut new = fake();
        let mut seen = Vec::new();
        for _ in 0..50 {
            seen = instances(&prefix, "demo.EXE");
            if seen.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let after = instances_since(&prefix, "demo.EXE", since);
        let _ = (old.kill(), new.kill(), old.wait(), new.wait());
        seen.sort();
        let mut both = vec![old.id(), new.id()];
        both.sort();
        assert_eq!(seen, both);
        assert_eq!(after, vec![new.id()]);
        assert!(sys::start_time(std::process::id()).is_some_and(|t| t < since));
    }
}
