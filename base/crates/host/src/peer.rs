// SPDX-License-Identifier: LGPL-2.1-or-later
//! 别的底座进程：往它的句柄表里放、从它的句柄表里拿（文档「DuplicateHandle」的 hSourceProcessHandle、hTargetProcessHandle），
//! 等它结束（`tools/nt-answers/chromium/xdup.c`，「XD/…」）。
//!
//! 每个 Windows 进程是一个 Mac 进程，各有各的句柄表。每个进程在底座文件夹的 [`FOLDER`]`/<Mac 的进程号>` 开一个本地套接字，
//! 一条线程等着，别的进程连上来说要什么（[`TAKE`] 这几种），一条连接一条线程、一问一答。只有这个用户进得了那个文件夹（0700）。
//!
//! 交过去的是对象怎么重新做出来（[`Carried`]，开子进程时继承的也是这样交，[`crate::child::Inherited`]）：
//! - 文件、管道、共享内存：fd 用 SCM_RIGHTS 交过去（`man 2 sendmsg`），是同一个打开的文件，当前位置、内容两边一样；
//! - 事件、信号量、互斥体：状态先搬到几个进程共用的表里（[`base_nt::Event::share`]），交过去的是第几项；
//! - 进程：Mac 的进程号，和一条已经连好、等它结束的连接（[`WATCH`]）；已经结束的是最后的样子（[`Ended`]）；
//! - 线程：在哪个进程、线程号，和一条等它结束的连接（[`threads`]）；
//! - 普通本地注册表键（只复制）：路径、打开时的视图，和一条等最后一份关闭的连接（dupkey.c、wowmark.c）。
//!
//! 别的种类（令牌、计时器、完成端口）还没做，答 [`Status::NOT_IMPLEMENTED`]。
//!
//! 死了的进程：连不上、连接断了就是没了。进程号会被系统再用，所以先看这边的句柄知不知道它已经结束，知道了就不去连。

use crate::carried::{About, Body, Carried, Ended, Fields, What};
use crate::pipes::{Came, Handed, Home, Vacancy};
use crate::run::{Mac, MacProcess};
use crate::sheet::Sheet;
use base_nt::duplicate::{Elsewhere, ReplyWait, PROCESS_ALL_ACCESS};
use base_nt::handles::{Handle, HandleFlags, Handles, Lent, NameHold, Opened, CURRENT_PROCESS};
use base_nt::info::Spent;
use base_nt::metrics::Rect;
use base_nt::pipe::Shape;
use base_nt::remote::{Outcome, Parcel};
use base_nt::session::Reason;
use base_nt::session::Standing;
use base_nt::shared::{Shared, SharedKind, Shelf};
use base_nt::tuning::Look;
use base_nt::view::View;
use base_nt::{Event, Mutant, Object, Semaphore, Status};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError, Weak};
use std::time::{Duration, Instant};

#[path = "threads.rs"]
pub(crate) mod threads;

/// 拿：句柄、关不关源句柄 → 权限、标志、[`Carried`]、fd。拿的那边接好了再回一个 [`TAKEN`]，这边才放手，放了手也回一个：
/// 那边的 DuplicateHandle 到这时才返回。不然这边这一份还没放，那边关掉、重新建了同名的文件，这边才轮到最后一个关，
/// 按名字删掉的是新文件（真 Windows Server 2025 上 DuplicateHandle 回来时那边已经不拿着了）
/// （先放的话，表里那一项、共享内存在没人拿着的那一下就没了）
const TAKE: u8 = 1;
const TAKEN: u8 = 2;
/// 放：权限、标志、[`Carried`]、fd → 新句柄
const PUT: u8 = 3;
/// 关：句柄
const CLOSE: u8 = 4;
/// 在它自己里面复制：句柄、权限、属性、选项 → 新句柄
const WITHIN: u8 = 5;
/// 等它结束：答它自己说的（[`Told::Running`]）；以后这条连接上只会再来一次 [`Told::Over`]，断开就是没了。
/// 正好在结束的，先来的可能就是后一种
const WATCH: u8 = 6;
/// 结束它：退出码。不答
const END: u8 = 7;
/// 在它里面跑一个调用（[`base_nt::remote`]）：名字、跟着来的共享内存（有的话：权限、[`Carried`]、fd）、参数 →
/// 状态、高 32 位、设了的错误码（没设是 0）、要写回的每一块
const RUN: u8 = 8;

/// 你进了我的第几个作业，我没了你要不要跟着结束。答完以后这条连接留着：来一个字节是改「跟着结束」，断开就是我没了，或者你不在里面了
const JOIN: u8 = 9;
/// 我开的子进程（Mac 进程号、说没说要出去）进不进你的第几个作业
const ADMIT: u8 = 10;
/// 你在不在作业里：答 1、0
const IN_A_JOB: u8 = 11;
/// 文档「QueryInformationJobObject」：作业号、类、长度 → 状态、名单是否放不下、内容。
const QUERY_JOB: u8 = 26;
/// 文档「Nested Jobs」：已经按整条链判断过，直接继承这一层。
const INHERIT_JOB: u8 = 27;
/// 调试这个进程：那边没了它跟不跟着结束、它以后开的子进程要不要也调试 → 状态。连接留着（[`crate::debug`]）
const DEBUG: u8 = 28;
/// 你的令牌现在什么样
const TOKEN: u8 = 15;
/// 往你的窗口上画以前要知道的：窗口、是不是整个窗口的 DC → [`View`]
const LOOK: u8 = 12;
/// 你那张画面里的一块像素：顶层窗口、哪一块、放在哪儿的 fd（[`Sheet`]）→ 放好了
const READ_PICTURE: u8 = 13;
/// 往你那张画面里写：顶层窗口、`r`、`r` 里的哪几块、像素在的 fd → 写好了，已经上屏
const WRITE_PICTURE: u8 = 14;
/// 你怎么跑（[`Look`]）、映像的路径。后面跟一个 1 的是问完就要用 SIGKILL 结束你：接着你的控制台的人先安顿好
const ABOUT: u8 = 16;
/// 等你的一条线程结束：线程号 → 它是什么样（[`base_nt::thread::About`]），没有这条线程不答；以后这条连接上只会再来一次退出码
const WATCH_THREAD: u8 = 17;
/// 你的顶层窗口在屏幕的一块里是什么样：顶层窗口、哪一块（屏幕坐标）、放在哪儿的 fd → 放好了（[`Owner::read_layer`]）
const READ_LAYER: u8 = 18;
/// afunix.c：客户即将从 connect 返回，请监听者记住刚排队的连接。只传占位文件的设备号、inode。
const LOCAL_CONNECTED: u8 = 19;
#[cfg(target_arch = "x86_64")]
const CONSOLE_LINE: u8 = 36;
// ADR 0352：连接的寿命就是交换链的寿命。画面另交 IOSurface 的发送权。
const FRAME_LINE: u8 = 37;
/// 有没有这个名字的管道：名字 → 样子、几个实例
const PIPE_LOOK: u8 = 30;
/// 按名字连它的管道：权限、我是哪个进程、名字 → 那一端（[`crate::pipes::Handed`]）、fd、有几条托它等着的连接，后面一条一个消息
/// 跟着来，拿全了由我去说等到了（[`crate::pipes::Came`]）
const PIPE_OPEN: u8 = 31;
/// 等它的管道有空的实例：最多等多久（微秒，不给是用建管道时说的那个）、名字 → 有没有、建管道时说的等多久（微秒，不知道的不给）。
/// 一次只等一小会儿（[`crate::pipes::Pipes::wait_here`]），要再等再问
const PIPE_WAIT: u8 = 32;
/// 建实例的那一端在我这里、实例在你那里，我要等人来连：哪个实例、等不等、名字 → 状态、连着的是哪个进程，PENDING 是等着。
/// 等到了在这条连接上再来一次；我不等了就断开
const PIPE_LISTEN: u8 = 33;
/// 同上，只问连着的是哪个进程：哪个实例、名字 → Windows 的进程号，没有是 0
const PIPE_CLIENT: u8 = 34;
/// 同上，我断开了它，以后归我了：哪个实例、名字 → 知道了
const PIPE_CUT: u8 = 35;

/// 进程单子里你那一条（[`Owner::listed`]）
const LISTED: u8 = 20;

/// 环境要停了（ADR 0320）：是不是硬停、为什么（[`Reason`]）。有看得见的窗口的 → 1，再去问程序；没有的什么也不做 → 0，等有窗口的都走了再收；
/// 刚开、窗口可能还没摆出来的 → 2，过一会儿再来问（[`Asks`]）。
/// 这条连接留着：都答应了等 [`GO`]，断开就是作罢。硬停的不等
const LEAVE: u8 = 21;
/// 问得怎么样了、在做什么 → [`Standing`]
const HOW_LEAVING: u8 = 22;
/// 接在 [`LEAVE`] 后面：大家都答应了，走吧。不答
const GO: u8 = 23;
/// 接在 [`LEAVE`] 后面：大家都答完了，答应以后又动过的再问一遍。不答
const ASK_AGAIN: u8 = 25;
/// 停环境的最后一步，收没有看得见的窗口的：是不是硬停 → 1，两条结束会话的消息照发，做完就走；
/// 有看得见的窗口、又不是硬停的 → 0，它得先问（[`LEAVE`]）。这条连接也留着，断开就是作罢
const FAREWELL: u8 = 24;

/// 一条消息最长多少：替程序发窗口消息的带着它的内容，再加一点别的
const MOST: usize = base_nt::remote::LARGEST_SENT as usize + (1 << 20);
/// 那边多久不答就不等了
const WITHIN_TIME: Duration = Duration::from_secs(20);
/// 问怎么跑的，等不了那么久：结束它以前也问，它要是停住了，不能让结束它的人跟着等
const ABOUT_WITHIN: Duration = Duration::from_secs(2);

/// 套接字放在哪个文件夹。消息的样子改了就换名字：两版底座同时开着时互相不认，不会读错
const FOLDER: &str = "p-14";

/// 进程 `mac` 的套接字放在哪。套接字的路径最长 103 个字节（`man 4 unix`），底座文件夹太深的放系统给这个用户的临时文件夹里，
/// 名字带上底座文件夹的散列，两个环境不会撞
fn socket_path(folder: &Path, mac: u32) -> PathBuf {
    let path = folder.join(FOLDER).join(mac.to_string());
    // man 4 unix：按最长的进程号算，列目录时的 0 和五位进程号不能落在不同目录。
    if folder.join(FOLDER).join("99999").as_os_str().len() <= 103 {
        return path;
    }
    use std::os::unix::ffi::OsStrExt;
    let hash = folder
        .as_os_str()
        .as_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    std::env::temp_dir().join(format!("keainie-{FOLDER}-{hash:016x}")).join(mac.to_string())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// ADR 0352、farchild 的 busy。和抓图一样，内部请求给 100 毫秒，不改 SendMessage 的等待语义。
// Apple setsockopt(2)：收发超时按每次调用算。排队、分段收发共用同一个截止时刻。
fn window_deadline() -> Instant {
    Instant::now() + Duration::from_millis(100)
}

fn remaining(until: Instant) -> io::Result<Duration> {
    until.checked_duration_since(Instant::now()).filter(|t| !t.is_zero()).ok_or(io::ErrorKind::TimedOut.into())
}

fn lock_until<T>(mutex: &Mutex<T>, until: Instant) -> Result<MutexGuard<'_, T>, Status> {
    loop {
        match mutex.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(TryLockError::Poisoned(e)) => return Ok(e.into_inner()),
            Err(TryLockError::WouldBlock) => {
                std::thread::sleep(remaining(until).map_err(|_| GONE)?.min(Duration::from_millis(1)));
            }
        }
    }
}

/// 写一条消息：长度、内容，有 fd 的跟着头一个字节一起交（SCM_RIGHTS）
pub(crate) fn send(to: &UnixStream, body: &[u8], fd: Option<BorrowedFd>) -> io::Result<()> {
    send_until(to, body, fd, None)
}

fn send_until(to: &UnixStream, body: &[u8], fd: Option<BorrowedFd>, until: Option<Instant>) -> io::Result<()> {
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(body);
    let mut sent = 0;
    if let Some(fd) = fd {
        let mut iov = libc::iovec { iov_base: frame.as_mut_ptr().cast(), iov_len: frame.len() };
        let mut control = Control::default();
        // 安全：几个结构都是自己的；CMSG_* 照头文件算位置，control 放得下一个 fd
        sent = unsafe {
            let mut message: libc::msghdr = std::mem::zeroed();
            message.msg_iov = &mut iov;
            message.msg_iovlen = 1;
            message.msg_control = control.0.as_mut_ptr().cast();
            message.msg_controllen = libc::CMSG_SPACE(4);
            let head = libc::CMSG_FIRSTHDR(&message);
            (*head).cmsg_level = libc::SOL_SOCKET;
            (*head).cmsg_type = libc::SCM_RIGHTS;
            (*head).cmsg_len = libc::CMSG_LEN(4);
            libc::CMSG_DATA(head).cast::<i32>().write_unaligned(fd.as_raw_fd());
            loop {
                if let Some(end) = until {
                    to.set_write_timeout(Some(remaining(end)?))?;
                }
                match libc::sendmsg(to.as_raw_fd(), &message, 0) {
                    n if n >= 0 => break n as usize,
                    _ if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => {}
                    _ => return Err(io::Error::last_os_error()),
                }
            }
        };
    }
    let mut to = to;
    let Some(end) = until else { return to.write_all(&frame[sent..]) };
    while sent < frame.len() {
        to.set_write_timeout(Some(remaining(end)?))?;
        match to.write(&frame[sent..]) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => sent += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// 放一个 fd 的控制消息的地方（cmsghdr 要 4 字节对齐，用 u64 的数组）
#[derive(Default)]
struct Control([u64; 8]);

/// 收的时候要放得下最多的：一条消息带得了 254 个 fd，再多 sendmsg 答 EINVAL（量的）。地方小了，放不下的那些
/// 系统照样开给这个进程，号码却看不到，关不掉
const MOST_FDS: usize = 254;
/// CMSG_SPACE(4 × 254)：12 个字节的头，后面一个 fd 4 个字节
struct Room([u32; 3 + MOST_FDS]);

/// 读一次，答读了几个字节。跟着来的 fd 都放进 `fds`：带多少是发的人说的（cmsghdr 的 cmsg_len），一个个都要收下，不要的才关得掉
fn take(from: &UnixStream, into: &mut [u8], fds: &mut Vec<OwnedFd>, until: Option<Instant>) -> io::Result<usize> {
    let mut iov = libc::iovec { iov_base: into.as_mut_ptr().cast(), iov_len: into.len() };
    let mut room = Room([0; 3 + MOST_FDS]);
    loop {
        if let Some(end) = until {
            from.set_read_timeout(Some(remaining(end)?))?;
        }
        // 安全：几个结构都是自己的；CMSG_* 照头文件在 room 里走，读的不超过 cmsg_len 说的；收到的 fd 是系统新开给这个进程的，马上包起来
        let (n, cut) = unsafe {
            let mut message: libc::msghdr = std::mem::zeroed();
            message.msg_iov = &mut iov;
            message.msg_iovlen = 1;
            message.msg_control = room.0.as_mut_ptr().cast();
            message.msg_controllen = std::mem::size_of_val(&room.0) as libc::socklen_t;
            let n = libc::recvmsg(from.as_raw_fd(), &mut message, 0);
            let mut head = if n >= 0 { libc::CMSG_FIRSTHDR(&message) } else { std::ptr::null_mut() };
            while !head.is_null() {
                if (*head).cmsg_level == libc::SOL_SOCKET && (*head).cmsg_type == libc::SCM_RIGHTS {
                    let raw = libc::CMSG_DATA(head).cast::<i32>();
                    for i in 0..((*head).cmsg_len.saturating_sub(libc::CMSG_LEN(0)) / 4) as usize {
                        let raw = raw.add(i).read_unaligned();
                        libc::fcntl(raw, libc::F_SETFD, libc::FD_CLOEXEC);
                        fds.push(OwnedFd::from_raw_fd(raw));
                    }
                }
                head = libc::CMSG_NXTHDR(&message, head);
            }
            (n, message.msg_flags & libc::MSG_CTRUNC != 0)
        };
        match n {
            _ if n >= 0 && cut => {
                return Err(io::Error::new(io::ErrorKind::InvalidData, crate::texts::say!("base.message.fds")));
            }
            n if n >= 0 => return Ok(n as usize),
            _ if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => {}
            _ => return Err(io::Error::last_os_error()),
        }
    }
}

/// 读一条消息。对方关了是 `Ok(None)`。底座自己发的（[`send`]）至多带一个 fd、跟着长度来；多了的、跟着内容来的是乱来，
/// 都关掉，答错误（叫的人就断开这条连接）
pub(crate) fn receive(from: &UnixStream) -> io::Result<Option<(Vec<u8>, Option<OwnedFd>)>> {
    receive_until(from, None)
}

fn receive_until(from: &UnixStream, until: Option<Instant>) -> io::Result<Option<(Vec<u8>, Option<OwnedFd>)>> {
    receive_frame(from, until, &mut false)
}

// ADR 0355：前台通知要区分没收到东西和已经取走一部分，后者不能从头重读。
fn receive_frame(
    from: &UnixStream,
    until: Option<Instant>,
    started: &mut bool,
) -> io::Result<Option<(Vec<u8>, Option<OwnedFd>)>> {
    let (mut head, mut got, mut fds) = ([0u8; 4], 0, Vec::new());
    while got < head.len() {
        match take(from, &mut head[got..], &mut fds, until)? {
            0 if got == 0 => return Ok(None),
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => {
                *started = true;
                got += n;
            }
        }
    }
    let length = u32::from_le_bytes(head) as usize;
    if length > MOST {
        return Err(io::Error::new(io::ErrorKind::InvalidData, crate::texts::say!("base.message.long")));
    }
    let (mut body, mut got, with_head) = (vec![0; length], 0, fds.len());
    while got < length {
        match take(from, &mut body[got..], &mut fds, until)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => got += n,
        }
    }
    if with_head > 1 || fds.len() > with_head {
        return Err(io::Error::new(io::ErrorKind::InvalidData, crate::texts::say!("base.message.fd")));
    }
    Ok(Some((body, fds.pop())))
}

/// 跟着对象交过去的 fd：对象自己的，或者专门为这一次连好的（[`What::Watched`]），交完就关
pub(crate) enum Along<'a> {
    Its(BorrowedFd<'a>),
    Fresh(OwnedFd),
}
impl AsFd for Along<'_> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        match self {
            Along::Its(fd) => *fd,
            Along::Fresh(fd) => fd.as_fd(),
        }
    }
}

/// 这个对象交过去是什么样，要带哪个 fd。还没做的种类答 [`Status::NOT_IMPLEMENTED`]
pub(crate) fn pack<'a>(
    object: &'a Object<Mac>,
    shelf: Option<&'static dyn Shelf>,
) -> Result<(Carried, Option<Along<'a>>), Status> {
    // 没有共用的表：没有别的进程看得到的地方放状态；表满了也一样
    let full = Status::INSUFFICIENT_RESOURCES;
    let shelf = || shelf.ok_or(full);
    let (what, fd) = match object {
        // 文档「DuplicateHandle」：本地键的两份句柄看同一把键。已经删除的不能按原名重开。
        Object::Key(open) => {
            if open.key().is_deleted() {
                return Err(Status::KEY_DELETED);
            }
            // dupkey.c 的 close_source、close_target。和线程一样用 Unix 套接字带着这次打开；
            // 接收方退出或放掉最后一份时，读端见到 EOF（man 2 read），这里才放手。
            let (mut here, there) = UnixStream::pair().map_err(|_| full)?;
            let held = Arc::clone(open);
            std::thread::Builder::new()
                .name("keainie-key".into())
                .spawn(move || {
                    while here.read(&mut [0]).is_err_and(|e| e.kind() == io::ErrorKind::Interrupted) {}
                    drop(held);
                })
                .map_err(|_| full)?;
            let key =
                Carried { what: What::Key(open.key().path(), open.view_flags(), open.tags()), security: Vec::new() };
            return Ok((key, Some(Along::Fresh(there.into()))));
        }
        Object::Event(event) => (What::Event(event.share(shelf()?).ok_or(full)?), None),
        Object::Semaphore(semaphore) => (What::Semaphore(semaphore.share(shelf()?).ok_or(full)?), None),
        Object::Mutant(mutant) => (What::Mutant(mutant.share(shelf()?).ok_or(full)?), None),
        Object::Dxgk(bundle) => (What::Dxgk(bundle.share(shelf()?).ok_or(full)?, std::process::id()), None),
        Object::File(file) => {
            let (fd, passed) = crate::files::to_inherit(file);
            (What::File(passed), Some(Along::Its(fd)))
        }
        // 映像的还没做：没见谁把它交给别的进程
        Object::Section(section) => {
            let shape = section.shape().ok_or(Status::NOT_IMPLEMENTED)?;
            (What::Section(shape, section.in_table()), Some(Along::Its(section.source().as_fd())))
        }
        Object::Process(process) => match &**process {
            MacProcess::This => (What::Process(std::process::id(), None), None),
            MacProcess::Child(child) => pack_other(child.mac(), || ended(process))?,
            MacProcess::Other(other) => pack_other(other.mac, || ended(process))?,
        },
        Object::Thread(thread) => {
            let (about, line) = threads::pack(thread)?;
            (What::Thread(about), line.map(|line| Along::Fresh(line.into())))
        }
        _ => return Err(Status::NOT_IMPLEMENTED),
    };
    Ok((Carried { what, security: object.handed_security() }, fd))
}

/// 结束了的，最后是什么样；还在跑的是 None
fn ended(process: &MacProcess) -> Option<Ended> {
    use base_nt::process::Process;
    let exit = process.exit_code()?;
    let image = process.image().unwrap_or_default();
    let spent = process.spent().unwrap_or_default();
    Some(Ended { exit, look: process.look(), spent, image, parent: process.parent() })
}

/// 别的进程交过去是什么样：没结束的先替那边连上去，那边接的时候它走没走都一样。它正在结束、连不上了的，等退出码到了交最后的样子
fn pack_other(mac: u32, ended: impl Fn() -> Option<Ended>) -> Result<(What, Option<Along<'static>>), Status> {
    let since = Instant::now();
    loop {
        if let Some(ended) = ended() {
            return Ok((What::Process(mac, Some(ended)), None));
        }
        match ask_to_watch(mac) {
            Ok((line, Told::Running(about))) => {
                return Ok((What::Watched(mac, about), Some(Along::Fresh(line.into()))));
            }
            Ok((_, Told::Over(ended))) => return Ok((What::Process(mac, Some(ended)), None)),
            Err(_) if since.elapsed() > Duration::from_secs(2) => return Err(GONE),
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// 照交过来的样子做一个对象。`access` 是那个句柄的权限。
///
/// 在共用的表里的，同时答它的「有句柄」：放进句柄表时带上，这个进程也算有句柄，那边关了、没了，按名字照样找得到
/// （tools/nt-answers/names.c 的 `inherited_*`、`given_*`、`grabbed`）。没名字的（[`Shelf::nameless`]）带着也不碍事
pub(crate) fn unpack(
    carried: Carried,
    fd: Option<OwnedFd>,
    shelf: Option<&'static dyn Shelf>,
    access: u32,
) -> Result<(Object<Mac>, Option<Arc<NameHold>>), Status> {
    unpack_in(carried, fd, shelf, access, None)
}

/// 子进程继承来的一把键：接上自己的注册表里那一把
pub(crate) fn unpack_key(
    carried: Carried,
    fd: Option<OwnedFd>,
    registry: &base_nt::registry::Registry,
) -> Result<Object<Mac>, Status> {
    Ok(unpack_in(carried, fd, None, 0, Some(registry))?.0)
}

/// dupkey.c：接收方从自己的注册表接上，沿用传来的权限，不把另一边的描述符写回共享键。
/// 路径只能认普通的现存键。还没做：传送中改名、删除重建。
fn unpack_in(
    carried: Carried,
    fd: Option<OwnedFd>,
    shelf: Option<&'static dyn Shelf>,
    access: u32,
    registry: Option<&base_nt::registry::Registry>,
) -> Result<(Object<Mac>, Option<Arc<NameHold>>), Status> {
    let name = std::cell::OnceCell::new();
    let adopt = |shared: Shared, kinds: &[SharedKind]| {
        let record = shelf.and_then(|shelf| shelf.adopt(shared.index, shared.serial));
        let record = record.filter(|record| kinds.contains(&record.kind)).ok_or(Status::INVALID_HANDLE)?;
        let _ = name.set(Arc::new(NameHold::shared(&record)));
        Ok(record)
    };
    let (fd, full) = (|| fd.ok_or(Status::INVALID_HANDLE), Status::INSUFFICIENT_RESOURCES);
    let object = match carried.what {
        What::Key(path, view, tags) => {
            use base_nt::registry::{OpenKey, OBJ_OPENLINK};
            let registry = registry.ok_or(Status::NOT_IMPLEMENTED)?;
            let key = registry.open(None, &path, OBJ_OPENLINK)?;
            return Ok((Object::Key(Arc::new(OpenKey::from_copy(key, view, tags)?.with_upstream(fd()?))), None));
        }
        What::Event(shared) => {
            Object::Event(Arc::new(Event::shared(&adopt(shared, &[SharedKind::Event, SharedKind::AutoEvent])?)))
        }
        What::Semaphore(shared) => {
            Object::Semaphore(Arc::new(Semaphore::shared(&adopt(shared, &[SharedKind::Semaphore])?)))
        }
        What::Mutant(shared) => Object::Mutant(Mutant::shared(&adopt(shared, &[SharedKind::Mutant])?)),
        What::Dxgk(shared, from) => {
            let record = adopt(shared, &[SharedKind::DxgkResource, SharedKind::DxgkSync])?;
            let bundle = base_nt::dxgk::Bundle::shared(&record).ok_or(Status::INVALID_HANDLE)?;
            // 趁交过来的那个进程还在，先把内存要到手：它可能交完就关、就退（shproc/maker gone, NT handle）
            crate::surfaces::bring(bundle.part(), Some(from));
            Object::Dxgk(Arc::new(bundle))
        }
        What::File(passed) => {
            let file = crate::files::wrap_inherited(fd()?, passed, access).map_err(|e| crate::files::status_of(&e))?;
            Object::File(Arc::new(file))
        }
        What::Section(shape, shared) => {
            let source = crate::pages::MacSource::handed_over(fd()?, shape.has_file())?;
            let record = shared.map(|shared| adopt(shared, &[SharedKind::Section])).transpose()?;
            Object::Section(Arc::new(base_nt::section::Section::handed_over(source, shape, record.as_ref())))
        }
        What::Process(mac, ended) => Object::Process(Arc::new(process(mac, ended).ok_or(Status::INVALID_CID)?)),
        What::Watched(mac, about) => {
            let line = UnixStream::from(fd()?);
            let process = match ours(mac) {
                Some(process) => process,
                None => MacProcess::Other(Other::find_or(mac, || Some((line, Told::Running(about)))).ok_or(full)?),
            };
            Object::Process(Arc::new(process))
        }
        What::Thread(about) => {
            let line = if about.over.is_none() { Some(UnixStream::from(fd()?)) } else { None };
            Object::Thread(threads::unpack(about, line)?)
        }
    };
    Ok((object.with_handed_security(&carried.security)?, name.into_inner()))
}

/// Mac 进程号是 `mac` 的那个 Windows 进程：自己、自己开的，或者连上去等它的。`ended` 是交过来的人知道的：它结束了、最后的样子。
/// 不是底座的进程、已经没了又不知道退出码的答 None
pub fn process(mac: u32, ended: Option<Ended>) -> Option<MacProcess> {
    ours(mac).or_else(|| match ended {
        Some(ended) => Some(MacProcess::Other(Other::ended(&mut lock(&OPEN), mac, ended))),
        None => Other::open(mac).map(MacProcess::Other),
    })
}

/// 是自己，或者自己开的
fn ours(mac: u32) -> Option<MacProcess> {
    if mac == std::process::id() {
        return Some(MacProcess::This);
    }
    crate::child::known(mac).map(MacProcess::Child)
}

/// 不是这个进程开的、自己也不是的另一个底座进程
#[derive(Debug)]
pub struct Other {
    mac: u32,
    peb: u64,
    /// 等它结束的那条连接（[`WATCH`]），另一份在等着的线程手里
    watched: Mutex<Option<Arc<UnixStream>>>,
    /// 问它事的那条连接
    line: Line,
    parent: u32,
    /// 映像的路径，那边启动时记下的
    image: String,
    exit: Mutex<Option<u32>>,
    /// 最后知道的怎么跑、一共用过多少
    look: Mutex<(Look, Spent)>,
    /// 最近问到的四个时间：结束以后问不到了，留着最后一次的
    times: Mutex<base_nt::process::Times>,
}

/// 句柄都关了，不等了：断开连接。等着的线程一直堵在读上，不断开它不走，那边也不知道没人等了
impl Drop for Other {
    fn drop(&mut self) {
        if let Some(line) = lock(&self.watched).take() {
            let _ = line.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// 还有人拿着的，结束了的也在
static OPEN: Mutex<Vec<Weak<Other>>> = Mutex::new(Vec::new());

impl Other {
    pub fn mac(&self) -> u32 {
        self.mac
    }
    /// 已经结束了的，也记进 `open`（[`OPEN`]）
    fn ended(open: &mut Vec<Weak<Other>>, mac: u32, ended: Ended) -> Arc<Other> {
        let Ended { exit, look, spent, image, parent } = ended;
        let (exit, look, times) = (Mutex::new(Some(exit)), Mutex::new((look, spent)), Mutex::default());
        let (watched, line) = (Mutex::default(), Line::default());
        let other = Arc::new(Other { mac, peb: 0, watched, line, parent, image, exit, look, times });
        open.push(Arc::downgrade(&other));
        other
    }
    /// 桌面和外壳（[`crate::progman`]）：没有真的进程，一直在跑
    fn system(mac: u32) -> Arc<Other> {
        // nofront.c 的 desktop 与 shell。两个对象各有自己的句柄和映像名，不连接同号的 Mac 进程。
        static DESKTOP: OnceLock<Arc<Other>> = OnceLock::new();
        static SHELL: OnceLock<Arc<Other>> = OnceLock::new();
        let (slot, image, parent) = if mac == crate::progman::DESKTOP_MAC {
            (&DESKTOP, crate::progman::DESKTOP_IMAGE, 0)
        } else {
            (&SHELL, crate::progman::IMAGE, crate::progman::PARENT)
        };
        let new = || {
            Arc::new(Other {
                mac,
                peb: 0,
                watched: Mutex::default(),
                line: Line::default(),
                parent,
                image: image.into(),
                exit: Mutex::default(),
                look: Mutex::default(),
                times: Mutex::new(crate::progman::times()),
            })
        };
        Arc::clone(slot.get_or_init(new))
    }
    fn open(mac: u32) -> Option<Arc<Other>> {
        if crate::progman::system(mac) {
            return Some(Other::system(mac));
        }
        Other::find_or(mac, || ask_to_watch(mac).ok())
    }
    /// 开着的里有就用它，没有才要一条等它结束的连接
    fn find_or(mac: u32, watch: impl FnOnce() -> Option<(UnixStream, Told)>) -> Option<Arc<Other>> {
        let mut open = lock(&OPEN);
        open.retain(|other| other.strong_count() > 0);
        let known = open.iter().filter_map(Weak::upgrade).find(|other| other.mac == mac && other.exit_code().is_none());
        if known.is_some() {
            return known;
        }
        let (line, About { peb, parent, look, image }) = match watch()? {
            (line, Told::Running(about)) => (Arc::new(line), about),
            (_, Told::Over(ended)) => return Some(Other::ended(&mut open, mac, ended)),
        };
        let times = base_nt::process::Times { created: crate::times::started(mac).unwrap_or(0), ..Default::default() };
        let (exit, look, times) = (Mutex::new(None), Mutex::new((look, Spent::default())), Mutex::new(times));
        let watched = Mutex::new(Some(Arc::clone(&line)));
        let other = Arc::new(Other { mac, peb, watched, line: Line::default(), parent, image, exit, look, times });
        let mine = Arc::downgrade(&other);
        let wait = move || {
            // 正常结束的交回退出码；被强行结束的只看得到断开，退出码记 1（那边给的是多少，这里问不到了）
            let told = receive(&line).ok().flatten().and_then(|(body, _)| Told::read(&body));
            let last =
                if let Some(Told::Over(ended)) = told { Some((ended.exit, (ended.look, ended.spent))) } else { None };
            let code = last.map_or(1, |(code, _)| code);
            if let Some(other) = mine.upgrade() {
                // 它没来得及收的窗口、交的前台，在看得到它结束以前弄好
                crate::front::process_gone(mac);
                other.times();
                lock(&other.times).exited = base_nt::info::system_time(std::time::SystemTime::now());
                {
                    // 锁着退出码再换：不让正问着的（[`Other::look`]）拿早先问到的盖掉最后的
                    let mut exit = lock(&other.exit);
                    if let Some((_, look)) = last {
                        *lock(&other.look) = look;
                    }
                    *exit = Some(code);
                }
                // 句柄还开着也不占着连接
                other.line.hang_up();
                lock(&other.watched).take();
                crate::jobs::settle();
                base_nt::wait::changed();
            }
        };
        std::thread::Builder::new().name("keainie-watch".into()).spawn(wait).ok()?;
        open.push(Arc::downgrade(&other));
        Some(other)
    }
    pub fn id(&self) -> u32 {
        base_nt::process::id_from_mac(self.mac)
    }
    pub fn peb(&self) -> u64 {
        self.peb
    }
    pub fn parent(&self) -> u32 {
        self.parent
    }
    pub fn exit_code(&self) -> Option<u32> {
        *lock(&self.exit)
    }
    pub fn image(&self) -> &str {
        &self.image
    }
    /// 现在怎么跑：在跑的问它自己，问不到的、结束了的是最后知道的
    pub fn look(&self) -> Look {
        if self.exit_code().is_none() && !crate::progman::system(self.mac) {
            if let Some((look, _, spent)) = ask_about(self.mac, false) {
                // 问的当口结束了的，那时交来的才是最后的
                let exit = lock(&self.exit);
                if exit.is_none() {
                    *lock(&self.look) = (look, spent);
                }
            }
        }
        lock(&self.look).0
    }
    /// 结束了的一共用过多少
    pub fn spent(&self) -> Option<Spent> {
        self.exit_code().map(|_| lock(&self.look).1)
    }
    /// 结束了以后换的（[`base_nt::process::Process::keep_look`]）
    pub fn keep_look(&self, look: Look) {
        lock(&self.look).0 = look;
    }
    pub fn times(&self) -> base_nt::process::Times {
        let there = self.exit_code().is_none() && !crate::progman::system(self.mac);
        let asked = if there { crate::times::cpu_of(self.mac) } else { None };
        let mut times = lock(&self.times);
        if let Some((kernel, user)) = asked {
            (times.kernel, times.user) = (kernel, user);
        }
        *times
    }
    /// 结束它：让它自己退出，退出码它自己交给等着的每一个
    pub fn end(&self, code: u32) -> Result<(), Status> {
        if self.exit_code().is_some() {
            return Err(Status::PROCESS_IS_TERMINATING);
        }
        if crate::progman::system(self.mac) {
            return Err(Status::ACCESS_DENIED);
        }
        let line = connect(self.mac).map_err(|_| Status::PROCESS_IS_TERMINATING)?;
        send(&line, &Body::default().byte(END).number(code).0, None).map_err(|_| Status::PROCESS_IS_TERMINATING)
    }
}

/// 等着的连接上（[`WATCH`]）来的话，头一个字节说是哪一种
const RUNNING: u8 = 0;
const OVER: u8 = 1;
#[derive(Debug, PartialEq, Eq)]
enum Told {
    Running(About),
    Over(Ended),
}
impl Told {
    fn body(&self) -> Body {
        match self {
            Told::Running(about) => Body::default().byte(RUNNING).about(about),
            Told::Over(ended) => Body::default().byte(OVER).ended(ended),
        }
    }
    fn read(body: &[u8]) -> Option<Told> {
        let mut told = Fields(body);
        match told.byte()? {
            RUNNING => told.about().map(Told::Running),
            OVER => told.ended().map(Told::Over),
            _ => None,
        }
    }
}

/// 连上 `mac`，说要等它结束（[`WATCH`]）。答这条连接和它说的
fn ask_to_watch(mac: u32) -> io::Result<(UnixStream, Told)> {
    let line = connect(mac)?;
    send(&line, &Body::default().byte(WATCH).0, None)?;
    let told = receive(&line)?.and_then(|(body, _)| Told::read(&body)).ok_or(io::ErrorKind::UnexpectedEof)?;
    let _ = line.set_read_timeout(None);
    Ok((line, told))
}

/// 问 `mac` 怎么跑、映像的路径、到现在用过多少。连不上、没答的（不是底座的进程，已经没了）是 `None`。
/// `last` 是马上要结束它（[`ABOUT`]）
pub(crate) fn ask_about(mac: u32, last: bool) -> Option<(Look, String, Spent)> {
    let line = connect(mac).ok()?;
    line.set_read_timeout(Some(ABOUT_WITHIN)).ok()?;
    send(&line, &[ABOUT, last.into()], None).ok()?;
    let (body, _) = receive(&line).ok()??;
    let mut answer = Fields(&body);
    Some((answer.look()?, answer.string()?, answer.spent()?))
}

/// 进程号是 `mac` 的进程的映像：结束了、句柄还开着的也答得出（chromium/secname3.c 的 `ended_all`、secname5.c 的 `sibling_over`）
pub(crate) fn image_of(mac: u32) -> Option<String> {
    if crate::progman::system(mac) {
        return Some(Other::system(mac).image.clone());
    }
    if let Some(child) = crate::child::known(mac) {
        return Some(child.image().to_string());
    }
    let kept = || {
        // 后开的在后面：系统把进程号再用了，找到的是新的那个
        let open = lock(&OPEN);
        let other = open.iter().rev().filter_map(Weak::upgrade).find(|other| other.mac == mac);
        other.map(|other| other.image.clone())
    };
    ask_about(mac, false).map(|(_, image, _)| image).or_else(kept)
}

/// 等着这个进程结束的连接（[`WATCH`]）：一格放 fd 加一，0 是空的；满了再接一块。退出时在信号处理里也要看，所以不用锁；
/// 接上的块一直留着，那时只读几个原子变量，不申请、不释放内存
struct Watchers {
    slots: [AtomicI32; 128],
    more: AtomicPtr<Watchers>,
}
static WATCHERS: Watchers = Watchers::new();
/// 这个进程在结束了（[`leave`]、[`report_exit`]）：刚开的子进程不再放行；以后 [`WATCHERS`] 里的 fd 都不关。那时可能刚读到号码，这边一关、号码给了别的文件，
/// 退出码就写进别的文件里去了。先置它再看格子，关的先清格子再看它，两边都用 SeqCst，总有一边看得到另一边
static LEAVING: AtomicBool = AtomicBool::new(false);

impl Watchers {
    const fn new() -> Watchers {
        Watchers { slots: [const { AtomicI32::new(0) }; 128], more: AtomicPtr::new(std::ptr::null_mut()) }
    }
    fn next(&self) -> Option<&'static Watchers> {
        // 安全：接上的块不释放
        unsafe { self.more.load(Ordering::Acquire).as_ref() }
    }
    /// 记下一个，答它在哪一格
    fn add(&'static self, fd: i32) -> &'static AtomicI32 {
        let free = |slot: &&AtomicI32| slot.compare_exchange(0, fd + 1, Ordering::SeqCst, Ordering::Relaxed).is_ok();
        let mut block = self;
        loop {
            if let Some(slot) = block.slots.iter().find(free) {
                return slot;
            }
            block = block.next().unwrap_or_else(|| {
                let fresh = Box::into_raw(Box::new(Watchers::new()));
                let was = block.more.compare_exchange(std::ptr::null_mut(), fresh, Ordering::AcqRel, Ordering::Acquire);
                // 安全：接上了的不释放；别的线程先接了一块的，自己这块没人见过，收回来
                unsafe {
                    match was {
                        Ok(_) => &*fresh,
                        Err(theirs) => {
                            drop(Box::from_raw(fresh));
                            &*theirs
                        }
                    }
                }
            });
        }
    }
}

/// 退出码加一（64 位，放得下），0 是还没结束。先置它再看格子；等着的先进格子再看它，总有一边看得到另一边，退出码不会漏
static EXIT: AtomicU64 = AtomicU64::new(0);

/// 结束了的样子里不会变的后一半（映像的路径、谁开的它），开始听时拼好：信号处理里不能申请内存
static REST: OnceLock<Vec<u8>> = OnceLock::new();

/// 往等着的连接上说结束了，和 [`send`] 送 [`Told::Over`] 一字不差。信号处理里也能调：前一半在栈上拼，后一半是 [`REST`]
fn say_over(fd: RawFd, code: u32) {
    let rest = REST.get().map_or(&[][..], Vec::as_slice);
    let words = crate::child::last_words(code, base_nt::tuning::PROCESS.look(), crate::usage::spent());
    let mut head = [0u8; 5 + crate::child::LAST];
    head[..4].copy_from_slice(&((1 + words.len() + rest.len()) as u32).to_le_bytes());
    head[4] = OVER;
    head[5..].copy_from_slice(&words);
    let part = |bytes: &[u8]| libc::iovec { iov_base: bytes.as_ptr().cast_mut().cast(), iov_len: bytes.len() };
    let parts = [part(&head), part(rest)];
    // 安全：两段都是还在的内存，writev 只读它们；写不进去（那边没了）不管
    unsafe { libc::writev(fd, parts.as_ptr(), parts.len() as i32) };
}

/// 这个进程的套接字文件，退出时删掉
static OWN_PATH: OnceLock<std::ffi::CString> = OnceLock::new();

/// 这个进程开始结束了：在交回退出码以前说
pub(crate) fn leave() {
    LEAVING.store(true, Ordering::SeqCst);
}
pub(crate) fn leaving() -> bool {
    LEAVING.load(Ordering::SeqCst)
}

/// 这个进程要结束了：退出码、最后怎么跑交给等着的，套接字文件删掉。信号处理里也能调
pub fn report_exit(code: u32) {
    EXIT.store(u64::from(code) + 1, Ordering::SeqCst);
    LEAVING.store(true, Ordering::SeqCst);
    let mut block = Some(&WATCHERS);
    while let Some(watchers) = block {
        for watcher in &watchers.slots {
            let fd = watcher.load(Ordering::SeqCst) - 1;
            if fd >= 0 {
                // 安全：看到它还在格子里，就没人会关（[`LEAVING`]）；写不进去（那边没了）不管
                say_over(fd, code);
            }
        }
        block = watchers.next();
    }
    if let Some(path) = OWN_PATH.get() {
        // 安全：路径以 0 结尾，一直在
        unsafe { libc::unlink(path.as_ptr()) };
    }
}

/// 答一个要等的：先记下再答它是什么样，答完到记下中间就结束的话退出码会漏。
/// 记到那边断开（句柄都关了、它自己没了），或者这个进程结束
fn watch(line: UnixStream, about: About) {
    let slot = WATCHERS.add(line.as_raw_fd());
    let sent = match EXIT.load(Ordering::SeqCst) {
        0 => send(&line, &Told::Running(about).body().0, None).is_ok(),
        code => {
            say_over(line.as_raw_fd(), (code - 1) as u32);
            true
        }
    };
    // 那边不会再说话，读得回来就是断开了
    while sent && (&line).read(&mut [0]).is_err_and(|e| e.kind() == io::ErrorKind::Interrupted) {}
    slot.store(0, Ordering::SeqCst);
    if LEAVING.load(Ordering::SeqCst) {
        std::mem::forget(line);
    }
}

/// 句柄表的主人：别的进程要的都在它上面做
pub trait Owner: Send + Sync {
    fn registry(&self) -> Option<&base_nt::registry::Registry> {
        None
    }
    fn handles(&self) -> &Handles<Object<Mac>>;
    fn close(&self, handle: Handle) -> Status;
    fn peb(&self) -> u64;
    /// 进程单子里这个进程那一条
    fn listed(&self) -> base_nt::process::Listed;
    /// 这个进程的令牌（[`base_nt::token::Token::encode`]）
    fn token(&self) -> Vec<u8>;
    fn pipes(&self) -> &crate::pipes::Pipes;
    /// 装着的映像：从哪起、NT 路径
    fn images(&self) -> Vec<(u64, Vec<u16>)> {
        Vec::new()
    }
    /// 映像的路径，启动时记下的
    fn image(&self) -> String;
    /// 有看得见的顶层窗口，环境要停时得先问
    fn asks_before_leaving(&self) -> bool;
    /// 没有窗口，可是刚开、窗口可能还没摆出来
    fn is_opening(&self) -> bool;
    fn ask_again(&self);
    /// 环境要停了：开一条线程去问程序，答这个叫停的是几号。都答应了等 [`Owner::go_ahead`]，叫停的都走了（[`Owner::call_off`]）就当没停过。
    /// `hard`：没响应的、不答应的都不管，问完就结束。`last`：收没有看得见的窗口的，两条消息照发，做完就走；一个窗口也没有的、
    /// `hard` 又问过的马上走。还没走的，[`Owner::standing`] 答它怎么样
    fn leave(self: Arc<Self>, hard: bool, last: bool, reason: Reason) -> u64;
    fn go_ahead(&self, caller: u64);
    fn call_off(&self, caller: u64);
    /// 问得怎么样了、在做什么
    fn standing(&self) -> Standing;
    /// 别的进程要在这里跑的一个调用
    fn run(&self, name: &str, parcel: Parcel, section: Option<Opened<Object<Mac>>>) -> Outcome;
    /// 窗口的 DC 从别的进程看是什么样；不是这个进程的、没了的答 None
    fn look(&self, window: u32, whole: bool) -> Option<View>;
    fn frames(&self, _hwnd: u32, _line: UnixStream) {}
    /// 顶层窗口画面里的 `r`，一行行放进 `out`
    fn read_picture(&self, top: u32, r: Rect, out: &mut [u32]);
    /// 顶层窗口在屏幕上 `area` 那块里的样子（[`Elsewhere::read_layer`]）
    fn read_layer(&self, top: u32, area: Rect, out: &mut [u32]);
    /// `pixels` 是 `r` 那块，写进画面里的 `parts`，上屏
    fn write_picture(&self, top: u32, r: Rect, parts: &[Rect], pixels: &[u32]);
}

/// 一次最多几个像素：画面最大也就几块屏幕，多出来的当乱的
const MOST_PIXELS: i64 = 1 << 28;

/// 消息里的一个矩形
fn rect_in(from: &mut Fields) -> Option<Rect> {
    let mut side = || from.number().map(|n| n as i32);
    Some(Rect { left: side()?, top: side()?, right: side()?, bottom: side()? })
}

fn with_rect(body: Body, r: &Rect) -> Body {
    [r.left, r.top, r.right, r.bottom].iter().fold(body, |body, &side| body.number(side as u32))
}

/// 一个矩形有几个像素；反的、大得不像话的答 None
fn pixels_of(r: &Rect) -> Option<usize> {
    let (w, h) = (i64::from(r.right) - i64::from(r.left), i64::from(r.bottom) - i64::from(r.top));
    let count = w.checked_mul(h).filter(|&count| w > 0 && h > 0 && count <= MOST_PIXELS)?;
    usize::try_from(count).ok()
}

/// 开始听（见本模块的说明）。要在告诉父进程「装好了」以前：它一放行就可能往这边放句柄
pub fn serve(folder: &Path, owner: Weak<impl Owner + 'static>) -> io::Result<()> {
    let path = socket_path(folder, std::process::id());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        // man 2 open、fchmod：改的是打开的目录，不跟最后一段的链接。
        use std::os::unix::fs::OpenOptionsExt;
        let dir =
            std::fs::File::options().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(parent)?;
        if dir.metadata()?.uid() != unsafe { libc::geteuid() } {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        dir.set_permissions(std::fs::Permissions::from_mode(0o700))?;
        sweep(parent);
        // ADR 0321：上一版的进程仍可能在跑。只收旧目录里能确认原主不在的套接字。
        if let Some(root) = parent.parent() {
            let old = root.join(parent.file_name().unwrap_or_default().to_string_lossy().replacen(FOLDER, "p-12", 1));
            if old.symlink_metadata().is_ok_and(|m| m.is_dir() && m.uid() == unsafe { libc::geteuid() }) {
                sweep(&old);
            }
        }
    }
    if let Some(owner) = owner.upgrade() {
        let rest = Body::default().piece(owner.image().as_bytes()).number(base_nt::process::parent_id());
        let _ = REST.set(rest.0);
    }
    // 同一个进程号的旧进程被强行结束时，来不及删掉
    if own_socket(&path) {
        let _ = std::fs::remove_file(&path);
    }
    let listener = UnixListener::bind(&path)?;
    use std::os::unix::ffi::OsStringExt;
    let _ = OWN_PATH.set(std::ffi::CString::new(path.into_os_string().into_vec())?);
    let accept = move || {
        for line in listener.incoming() {
            let Ok(line) = line else { continue };
            let owner = owner.clone();
            let _ = std::thread::Builder::new().name("keainie-peer".into()).spawn(move || answer_all(line, &owner));
        }
    };
    std::thread::Builder::new().name("keainie-peers".into()).spawn(accept)?;
    Ok(())
}

/// 这个环境里还在的底座进程（Mac 进程号），自己在头一个
pub(crate) fn everyone() -> Vec<u32> {
    use std::os::unix::ffi::OsStrExt;
    let me = std::process::id();
    let folder = OWN_PATH.get().and_then(|path| Path::new(std::ffi::OsStr::from_bytes(path.as_bytes())).parent());
    let others = folder.and_then(|folder| std::fs::read_dir(folder).ok()).into_iter().flatten().flatten();
    let number = |entry: std::fs::DirEntry| entry.file_name().to_str()?.parse::<u32>().ok();
    // 安全：信号 0 只问在不在
    let alive = |mac: &u32| *mac != me && *mac != 0 && unsafe { libc::kill(*mac as libc::pid_t, 0) } == 0;
    std::iter::once(me).chain(others.filter_map(number).filter(alive)).collect()
}

/// 家在 `folder` 的底座进程，从外面看（`keainie-base --list` 这几个，[`crate::cli`]）：连得上叫这个进程号的套接字、那头就是它；
/// 或者连不上，可是它锁着自己的那个字节（[`crate::shared::Present`]）。连不上的有两种：停住了的接不了连接，排满 128 个以后
/// Mac 答 ECONNREFUSED，和没有人一样（2026-12-25 macOS 27.2 量的）；正在开门的还没有套接字，头一回开要从头登记，有一两秒。
/// 进程号被系统拿去给了别的程序的，两样都没有
pub(crate) fn running(folder: &Path) -> Vec<Running> {
    let present = Arc::new(crate::shared::Present::at(folder));
    let mut all: std::collections::BTreeSet<u32> = present.everyone().into_iter().collect();
    let sockets = socket_path(folder, 0).parent().and_then(|sockets| std::fs::read_dir(sockets).ok());
    all.extend(
        sockets.into_iter().flatten().flatten().filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok()),
    );
    let one = |mac: u32| {
        let line = UnixStream::connect(socket_path(folder, mac));
        let starting = line.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
        let running = Running { mac, starting, line: line.ok(), present: Arc::clone(&present) };
        running.is_there().then_some(running)
    };
    all.into_iter().filter_map(one).collect()
}

/// 一个还在的底座进程，和连着它的连接。连不上的（见 [`running`]）没有连接：问不了，只等得了、强行结束得了
pub(crate) struct Running {
    pub mac: u32,
    /// 正在开门：程序的代码一句还没跑，没有要问用户的
    pub starting: bool,
    line: Option<UnixStream>,
    present: Arc<crate::shared::Present>,
}

/// 一起问：都问出去再收，停住了的有几个都一共只等 [`ABOUT_WITHIN`]。没答上来的 None
fn ask_together(all: &[&Running], what: &[u8]) -> Vec<Option<Vec<u8>>> {
    let asked: Vec<_> = all.iter().map(|one| one.line.as_ref().filter(|line| send(line, what, None).is_ok())).collect();
    let until = Instant::now() + ABOUT_WITHIN;
    let answer = |line: Option<&UnixStream>| {
        let line = line?;
        // 到点了的也看一眼：前面那个等到了点，后面的早就答了
        let left = until.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
        line.set_read_timeout(Some(left)).ok()?;
        receive(line).ok()?.map(|(body, _)| body)
    };
    asked.into_iter().map(answer).collect()
}

/// 映像的 Windows 路径。停住了、正在走的答不上来
pub(crate) fn images(all: &[&Running]) -> Vec<Option<String>> {
    let image = |body: Vec<u8>| {
        let mut answer = Fields(&body);
        answer.look()?;
        answer.string()
    };
    ask_together(all, &[ABOUT]).into_iter().map(|body| body.and_then(image)).collect()
}

/// 请它走，它答的头一句（[`LEAVE`]）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Asks {
    /// 没有窗口，没有什么要问的
    No,
    /// 去问程序了
    Yes,
    /// 刚开，窗口可能还没摆出来
    NotYet,
}

/// 说环境要停了（[`LEAVE`]）。没答上来的 None
pub(crate) fn ask_to_leave(all: &[&Running], hard: bool, reason: Reason) -> Vec<Option<Asks>> {
    let asking = |body: Vec<u8>| {
        [Asks::No, Asks::Yes, Asks::NotYet].into_iter().find(|&asks| Some(&(asks as u8)) == body.first())
    };
    ask_together(all, &[LEAVE, hard.into(), reason as u8]).into_iter().map(|body| body.and_then(asking)).collect()
}

/// 收没有看得见的窗口的（[`FAREWELL`]）。答它是不是照做了，false 是它得先问；没答上来的 None
pub(crate) fn say_farewell(all: &[&Running], hard: bool, reason: Reason) -> Vec<Option<bool>> {
    let going = |body: Vec<u8>| body.first().map(|&going| going != 0);
    ask_together(all, &[FAREWELL, hard.into(), reason as u8]).into_iter().map(|body| body.and_then(going)).collect()
}

/// 同一个环境里的进程 `mac` 现在怎么样了，见 [`how_they_leave`]。不是底座的进程 None
pub(crate) fn standing(mac: u32) -> Option<Standing> {
    Standing::decode(&ask_pipe(mac, Body::default().byte(HOW_LEAVING)).ok()?)
}

/// 现在怎么样了（[`HOW_LEAVING`]），没请过的也答得出。没答上来的 None
pub(crate) fn how_they_leave(all: &[&Running]) -> Vec<Option<Standing>> {
    let how = |body: Vec<u8>| Standing::decode(&body);
    ask_together(all, &[HOW_LEAVING]).into_iter().map(|body| body.and_then(how)).collect()
}

impl Running {
    /// ADR 0356 的离线题只看临时表里的锁，不接进程间通道。
    #[cfg(test)]
    pub(crate) fn from_table(folder: &Path, mac: u32) -> Running {
        Running { mac, starting: false, line: None, present: Arc::new(crate::shared::Present::at(folder)) }
    }

    /// 那头是哪个 Mac 进程（`man 4 unix` 的 LOCAL_PEERPID）；没连着、已经走了的 None
    fn peer(&self) -> Option<u32> {
        let line = self.line.as_ref()?;
        let mut mac: libc::pid_t = 0;
        let mut size = size_of::<libc::pid_t>() as libc::socklen_t;
        // 安全：套接字是打开的，两个地方都是自己的内存、大小照着给
        let done = unsafe {
            let at = std::ptr::from_mut(&mut mac).cast();
            libc::getsockopt(line.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, at, &mut size)
        };
        (done == 0).then_some(mac).and_then(|mac| u32::try_from(mac).ok()).filter(|&mac| mac != 0)
    }

    /// 连着它的那条，留着：断开就是不停它了
    pub fn line(&self) -> Option<UnixStream> {
        self.line.as_ref()?.try_clone().ok()
    }

    /// 这个进程号现在是它：套接字那头是，或者它还锁着自己的字节
    pub fn is_there(&self) -> bool {
        self.peer() == Some(self.mac) || self.present.has(self.mac)
    }

    /// 开过顶层窗口（[`crate::shared::Present::windowed`]）；看不到它锁着的字节的不知道，当开过，要问它
    pub fn windowed(&self) -> bool {
        !self.present.has(self.mac) || self.present.windowed(self.mac)
    }

    /// ADR 0356：已经开始听、替开过窗口的程序做事，开门后才开的窗口也算。还在开门的照旧等它露面。
    pub fn helps_window(&self) -> bool {
        !self.starting && self.present.helps_window(self.mac)
    }

    /// 程序坞里它叫什么（从壳里开的，[`crate::shells`]）；不从壳里开的 None。停住了的也问得出
    pub fn shell(&self) -> Option<String> {
        use std::os::unix::ffi::OsStrExt;
        let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // 安全：缓冲区是自己的，长度照实说（libproc.h）
        let length = unsafe { libc::proc_pidpath(self.mac as i32, path.as_mut_ptr().cast(), path.len() as u32) };
        let path = Path::new(std::ffi::OsStr::from_bytes(path.get(..usize::try_from(length).ok()?)?));
        crate::shells::shell_name(path)
    }

    /// 在请它走的那条连接上说：答应以后又动过的话，再问一遍
    pub fn ask_again(&self) {
        if let Some(line) = &self.line {
            let _ = send(line, &[ASK_AGAIN], None);
        }
    }

    /// 在请它走的那条连接上说：走吧
    pub fn go(&self) {
        if let Some(line) = &self.line {
            let _ = send(line, &[GO], None);
        }
    }

    /// 等它结束，最多等到 `until`（None 一直等）。答结束了没有
    pub fn wait(&self, until: Option<Instant>) -> bool {
        let left = || until.map(|until| until.saturating_duration_since(Instant::now()));
        let Some(line) = &self.line else {
            // 连不上，没有东西会来叫醒这边，隔一会儿看一眼
            while self.is_there() {
                if left() == Some(Duration::ZERO) {
                    return false;
                }
                std::thread::sleep(left().unwrap_or(Duration::MAX).min(Duration::from_millis(50)));
            }
            return true;
        };
        let watching = || {
            send(line, &Body::default().byte(WATCH).0, None)?;
            loop {
                let left = left();
                if left == Some(Duration::ZERO) {
                    return Ok(false);
                }
                line.set_read_timeout(left)?;
                // 头一条是它的样子，再来的是结束了；断开也是
                match receive(line)?.and_then(|(body, _)| Told::read(&body)) {
                    Some(Told::Running(_)) => {}
                    _ => return Ok(true),
                }
            }
        };
        let over: io::Result<bool> = watching();
        over.unwrap_or_else(|e| !matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut))
    }
}

fn own_socket(path: &Path) -> bool {
    // man 2 lstat：检查本身，不跟链接。geteuid 只问自己。
    path.symlink_metadata().is_ok_and(|m| m.file_type().is_socket() && m.uid() == unsafe { libc::geteuid() })
}

/// 被强行结束的进程留下的套接字文件：进程号上已经没人了就删掉
fn sweep(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let Some(mac) = entry.file_name().to_str().and_then(|name| name.parse::<libc::pid_t>().ok()) else { continue };
        if mac <= 0 || entry.file_name() != std::ffi::OsStr::new(&mac.to_string()) {
            continue;
        }
        // 安全：信号 0 只问在不在
        let gone =
            unsafe { libc::kill(mac, 0) } == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        if gone && own_socket(&entry.path()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// 叫停的在这条连接上等着（[`LEAVE`]）：放手就是不等了
struct Asker<O: Owner>(Arc<O>, u64);

impl<O: Owner> Drop for Asker<O> {
    fn drop(&mut self) {
        self.0.call_off(self.1);
    }
}

/// 一条连接上的事，一件件做，做到那边断开
fn answer_all(line: UnixStream, owner: &Weak<impl Owner>) {
    let mut asker = None;
    while let Ok(Some((body, fd))) = receive(&line) {
        let Some(owner) = owner.upgrade() else { return };
        let mut from = Fields(&body);
        match from.byte() {
            Some(FRAME_LINE) => {
                if let Some(hwnd) = from.number().filter(|_| body.len() == 5 && fd.is_none()) {
                    owner.frames(hwnd, line);
                }
                return;
            }
            Some(WATCH) => {
                let about = About {
                    peb: owner.peb(),
                    parent: base_nt::process::parent_id(),
                    look: base_nt::tuning::PROCESS.look(),
                    image: owner.image(),
                };
                drop(owner);
                return watch(line, about);
            }
            Some(DEBUG) => return crate::debug::serve(&line, from, &*owner),
            Some(WATCH_THREAD) => {
                if let Some(id) = from.wide() {
                    threads::answer(line, id);
                }
                return;
            }
            #[cfg(target_arch = "x86_64")]
            Some(CONSOLE_LINE) => {
                // 文档「AttachConsole」。只在同一环境的进程之间交会话端，不交任意编号的句柄。
                let client = crate::conpty::quiet::line_to_share();
                let _ = send(&line, &[], client.as_ref().map(|s| std::os::fd::AsFd::as_fd(s.as_ref())));
                return;
            }
            Some(LOCAL_CONNECTED) => {
                if let (Some(dev), Some(ino)) = (from.wide(), from.wide()) {
                    crate::net::remember_clients((dev, ino));
                    let _ = send(&line, &[], None);
                }
                return;
            }
            Some(ABOUT) => {
                #[cfg(target_arch = "x86_64")]
                if from.byte() == Some(1) {
                    crate::conpty::quiet::leave();
                }
                let about = Body::default().look(base_nt::tuning::PROCESS.look()).piece(owner.image().as_bytes());
                let about = about.spent(crate::usage::spent());
                if send(&line, &about.0, None).is_err() {
                    return;
                }
            }
            Some(JOIN) => {
                let mut read = || Some((from.number()?, from.wide()?, from.byte()? != 0));
                if let Some((owner, job, together)) = read() {
                    let joined = crate::jobs::Membership::new(owner, job, together);
                    if send(&line, &Body::default().number(0).0, None).is_ok() {
                        stay(&line, &joined);
                    }
                    drop(joined);
                }
                return;
            }
            Some(PIPE_LISTEN) => {
                let mut read = || Some((from.home()?, from.byte()? != 0, from.text()?));
                let Some((home, no_wait, name)) = read() else { return };
                let line = Arc::new(line);
                let _waiting = owner.pipes().listen_for(&name, home, no_wait, &line);
                drop(owner);
                // 那边不会再说话，读得回来就是断开了：等到了、撤了、没了
                while (&*line).read(&mut [0]).is_err_and(|e| e.kind() == io::ErrorKind::Interrupted) {}
                return;
            }
            Some(END) => crate::run::exit_now(from.number().unwrap_or(1)),
            Some(LEAVE) => {
                let (hard, reason) = (from.byte() == Some(1), from.byte().and_then(Reason::from_byte));
                let asks = match owner.asks_before_leaving() {
                    true => Asks::Yes,
                    false if owner.is_opening() => Asks::NotYet,
                    false => Asks::No,
                };
                // 先答再问：停住了很久才醒过来的，叫停的那边早不等了，不能这时候再去问用户、自己走掉
                if send(&line, &[asks as u8], None).is_err() {
                    return;
                }
                if asks == Asks::Yes {
                    let caller = Arc::clone(&owner).leave(hard, false, reason.unwrap_or(Reason::LogOut));
                    asker = Some(Asker(owner, caller));
                }
            }
            Some(GO) => {
                if let Some(Asker(_, caller)) = asker {
                    owner.go_ahead(caller);
                }
            }
            Some(ASK_AGAIN) if asker.is_some() => owner.ask_again(),
            Some(FAREWELL) => {
                let (hard, reason) = (from.byte() == Some(1), from.byte().and_then(Reason::from_byte));
                let going = hard || !owner.asks_before_leaving();
                // 先答再走，同 [`LEAVE`]：那边已经不等的，不能这时候才走
                if send(&line, &[going.into()], None).is_err() {
                    return;
                }
                if going {
                    let caller = Arc::clone(&owner).leave(hard, true, reason.unwrap_or(Reason::LogOut));
                    asker = Some(Asker(owner, caller));
                }
            }
            Some(HOW_LEAVING) => {
                if send(&line, &owner.standing().encode(), None).is_err() {
                    return;
                }
            }
            Some(kind) => {
                if answer(&line, &*owner, kind, from, fd).is_err() {
                    return;
                }
            }
            None => return,
        }
    }
}

/// 在别人的作业里，直到那边断开。最后一次听到的是「跟着结束」的，建作业的没了就结束，退出码 0（JB/owner_killed）
fn stay(line: &UnixStream, joined: &crate::jobs::Membership) {
    while let Ok(Some((body, _))) = receive(line) {
        joined.set_together(body.first().is_some_and(|&b| b != 0));
    }
    if joined.together() {
        crate::run::exit_now(0);
    }
}

/// 说给 `mac` 听：它进了这个进程的第 `job` 个作业，这个进程没了它要不要跟着结束。答的那条连接留着（[`JOIN`]）
pub(crate) fn join(mac: u32, job: u64, together: bool) -> Result<UnixStream, Status> {
    let line = connect(mac).map_err(|_| Status::PROCESS_IS_TERMINATING)?;
    let body = Body::default().byte(JOIN).number(std::process::id()).wide(job).byte(together.into());
    let answer = send(&line, &body.0, None).and_then(|()| receive(&line));
    answer.ok().flatten().map(|_| line).ok_or(Status::PROCESS_IS_TERMINATING)
}

/// 在作业里的那个进程听着的连接：说一声建作业的没了要不要跟着结束
pub(crate) fn together(line: &UnixStream, on: bool) {
    // 那边已经没了的写不进去，不管
    let _ = send(line, &[on.into()], None);
}

/// 问建作业的进程 `owner`：刚开的 `mac` 进不进它的第 `job` 个作业。没问到（那边没了、没等到答）是 None
pub(crate) fn admit(owner: u32, job: u64, mac: u32, breakaway: bool, inherited: bool) -> Option<Result<(), Status>> {
    let line = connect(owner).ok()?;
    let body =
        Body::default().byte(if inherited { INHERIT_JOB } else { ADMIT }).wide(job).number(mac).byte(breakaway.into());
    let answer = send(&line, &body.0, None).and_then(|()| receive(&line));
    Some(match answer.ok().flatten().and_then(|(body, _)| Fields(&body).number())? {
        0 => Ok(()),
        status => Err(Status(status)),
    })
}

/// 问作业的主人。名单可能放不下，和内容一起带回。
pub(crate) fn query_job(owner: u32, job: u64, class: u32, length: u32) -> Result<(Vec<u8>, bool), Status> {
    let request = Body::default().byte(QUERY_JOB).wide(job).number(class).number(length);
    let (_, body, _) = ask_line(owner, &request).map_err(|_| Status::PROCESS_IS_TERMINATING)?;
    let mut from = Fields(&body);
    status_first(&mut from)?;
    let short = from.byte().ok_or(Status::UNSUCCESSFUL)? != 0;
    let bytes = from.piece().filter(|b| b.len() <= length as usize).ok_or(Status::UNSUCCESSFUL)?;
    Ok((bytes.to_vec(), short))
}

/// 问 `mac` 在不在作业里
pub(crate) fn in_a_job(mac: u32) -> Result<bool, Status> {
    let line = connect(mac).map_err(|_| Status::PROCESS_IS_TERMINATING)?;
    let answer = send(&line, &[IN_A_JOB], None).and_then(|()| receive(&line));
    let answer = answer.ok().flatten().ok_or(Status::PROCESS_IS_TERMINATING)?;
    let mut answer = Fields(&answer.0);
    Ok(answer.number() == Some(0) && answer.wide() == Some(1))
}

/// `mac` 的令牌现在什么样
pub(crate) fn token(mac: u32) -> Result<base_nt::token::Token, Status> {
    let line = connect(mac).map_err(|_| Status::PROCESS_IS_TERMINATING)?;
    let answer = send(&line, &[TOKEN], None).and_then(|()| receive(&line));
    let answer = answer.ok().flatten().ok_or(Status::PROCESS_IS_TERMINATING)?;
    let mut answer = Fields(&answer.0);
    let bytes = answer.number().filter(|&status| status == 0).and_then(|_| answer.piece());
    bytes.and_then(base_nt::token::Token::decode).ok_or(Status::UNSUCCESSFUL)
}

/// 答一件：4 字节的状态，成功的后面跟着答案
fn answer(line: &UnixStream, owner: &impl Owner, kind: u8, mut from: Fields, fd: Option<OwnedFd>) -> io::Result<()> {
    let garbled = || io::Error::from(io::ErrorKind::InvalidData);
    let reply = |done: Result<Handle, Status>| {
        let body = Body::default().number(done.err().unwrap_or(Status::SUCCESS).0).wide(done.unwrap_or(0) as u64);
        send(line, &body.0, None)
    };
    let shelf = crate::shared::named().map(|shelf| shelf as &'static dyn Shelf);
    match kind {
        TAKE => {
            let (handle, close) = (from.wide().ok_or_else(garbled)? as Handle, from.byte().ok_or_else(garbled)? != 0);
            let found = find(owner, handle);
            let packed = found.as_ref().map_err(|s| *s).and_then(|lent| pack(&lent.opened.object, shelf));
            // 拿不成也关（文档「DuplicateHandle」的 DUPLICATE_CLOSE_SOURCE：不管成不成都关）。`found` 还拿着对象和它的名字，等那边接好
            if close && found.is_ok() {
                owner.close(handle);
            }
            match (&found, packed) {
                (Ok(lent), Ok((carried, fd))) => {
                    let body = Body::default().number(0).number(lent.opened.access);
                    let body = body.flags(lent.flags).carried(&carried);
                    send(line, &body.0, fd.as_ref().map(AsFd::as_fd))?;
                    // 等那边接好了再关这边的一份，同 [`PIPE_OPEN`]：交过去的是等线程、进程结束的连接，还在路上就关，
                    // 那边有时一读就是断了，把好好的线程记成被强行结束、退出码 1（twenty/rthread2.c 十遍里错一遍）
                    let taken = receive(line)?.is_some_and(|(body, _)| body == [TAKEN]);
                    drop((carried, fd));
                    drop(found);
                    if !taken {
                        return Err(garbled());
                    }
                    send(line, &[TAKEN], None)
                }
                (_, packed) => reply(Err(packed.err().unwrap_or(Status::UNSUCCESSFUL))),
            }
        }
        PUT => {
            let mut read = || Some((from.number()?, from.flags()?, from.carried()?));
            let (access, flags, carried) = read().ok_or_else(garbled)?;
            reply(
                unpack_in(carried, fd, shelf, access, owner.registry())
                    .map(|(object, name)| owner.handles().insert_with(object, access, flags, name)),
            )
        }
        CLOSE => {
            let status = owner.close(from.wide().ok_or_else(garbled)? as Handle);
            reply(if status == Status::SUCCESS { Ok(0) } else { Err(status) })
        }
        WITHIN => {
            let mut read = || Some((from.wide()? as Handle, from.number()?, from.number()?, from.number()?));
            let (source, access, attributes, options) = read().ok_or_else(garbled)?;
            let me = CURRENT_PROCESS;
            let done =
                base_nt::duplicate::duplicate(owner.handles(), None, me, source, me, access, attributes, options);
            reply(done)
        }
        QUERY_JOB => {
            let job = from.wide().ok_or_else(garbled)?;
            let class = from.number().ok_or_else(garbled)?;
            let length = from.number().ok_or_else(garbled)?;
            match crate::jobs::query(std::process::id(), job, class, length) {
                Err(status) => reply(Err(status)),
                Ok((bytes, short)) => send(line, &Body::default().number(0).byte(short.into()).piece(&bytes).0, None),
            }
        }
        ADMIT | INHERIT_JOB => {
            let mut read = || Some((from.wide()?, from.number()?, from.byte()? != 0));
            let (job, mac, breakaway) = read().ok_or_else(garbled)?;
            reply(crate::jobs::admit(job, mac, breakaway, kind == INHERIT_JOB).map(|()| 0))
        }
        IN_A_JOB => reply(Ok(crate::jobs::here().into())),
        RUN => {
            let mut read = || {
                let name = from.piece()?;
                let name = String::from_utf8(name.to_vec()).ok()?;
                let section = match from.byte()? {
                    0 => None,
                    _ => Some((from.number()?, from.carried()?)),
                };
                Some((name, section, Parcel::decode(from.0)?))
            };
            let (name, section, parcel) = read().ok_or_else(garbled)?;
            let section = match section.map(|(access, carried)| (access, unpack(carried, fd, shelf, access))) {
                Some((_, Err(status))) => return reply(Err(status)),
                Some((access, Ok((object, _)))) => Some(Opened { object, access }),
                None => None,
            };
            let Outcome { status, high, error, answers } = owner.run(&name, parcel, section);
            let body = Body::default().number(0).number(status.0).number(high);
            let body = body.byte(error.is_some().into()).number(error.unwrap_or(0)).number(answers.len() as u32);
            let body = answers.iter().fold(body, |body, (at, bytes)| body.wide(*at).piece(bytes));
            send(line, &body.0, None)
        }
        LISTED => {
            let one = owner.listed();
            let name: Vec<u8> = one.name.iter().flat_map(|unit| unit.to_le_bytes()).collect();
            let body = Body::default().number(0).number(one.id).number(one.parent).piece(&name);
            let body = one.figures.to_words().iter().fold(body, |body, &word| body.wide(word));
            let threads = one.threads.iter().flat_map(|thread| thread.to_words());
            let body = threads.fold(body.number(one.threads.len() as u32), |body, word| body.wide(word));
            send(line, &body.0, None)
        }
        TOKEN => send(line, &Body::default().number(0).piece(&owner.token()).0, None),
        LOOK => {
            let (window, whole) = from.number().zip(from.byte()).ok_or_else(garbled)?;
            match owner.look(window, whole != 0) {
                None => reply(Err(Status::INVALID_HANDLE)),
                Some(view) => {
                    let mut body = Body::default().number(0);
                    body.0.extend_from_slice(&view.encode());
                    send(line, &body.0, None)
                }
            }
        }
        READ_PICTURE | READ_LAYER | WRITE_PICTURE => {
            let read = || {
                let (top, r) = (from.number()?, rect_in(&mut from)?);
                let count = pixels_of(&r)?;
                let parts = if kind == WRITE_PICTURE { rects_in(&mut from, &r) } else { Some(Vec::new()) };
                Some((top, r, parts?, Sheet::received(fd?, count).ok()?))
            };
            let (top, r, parts, mut sheet) = read().ok_or_else(garbled)?;
            match kind {
                READ_PICTURE => owner.read_picture(top, r, sheet.pixels()),
                READ_LAYER => owner.read_layer(top, r, sheet.pixels()),
                _ => owner.write_picture(top, r, &parts, sheet.pixels()),
            }
            reply(Ok(0))
        }
        PIPE_LOOK => {
            let name = from.text().ok_or_else(garbled)?;
            match owner.pipes().look(&name) {
                Some((shape, count)) => send(line, &Body::default().number(0).shape(&shape).number(count).0, None),
                None => reply(Err(Status::OBJECT_NAME_NOT_FOUND)),
            }
        }
        PIPE_OPEN => {
            let mut read = || Some((from.number()?, from.number()?, from.text()?));
            let (access, by, name) = read().ok_or_else(garbled)?;
            match owner.pipes().open_for(&name, access, by) {
                Ok((handed, fd, came)) => {
                    let body = Body::default().number(0).pipe_end(&handed).number(came.lines.len() as u32);
                    send(line, &body.0, Some(fd.as_fd()))?;
                    for one in &came.lines {
                        send(line, &[], Some(one.as_fd()))?;
                    }
                    // 等那边收到了再关这边的一份：还在路上就关，macOS 有时把它的读关掉，那边一读就是「对面关了」
                    // （单独一个 C 程序两万次里三千多次；收到了再关，四万次没有一次）
                    receive(line)?.filter(|(body, _)| body == &[TAKEN]).map(drop).ok_or_else(garbled)
                }
                Err(status) => reply(Err(status)),
            }
        }
        PIPE_CLIENT => {
            let (home, name) = from.home().zip(from.text()).ok_or_else(garbled)?;
            send(line, &Body::default().number(0).number(owner.pipes().client_for(&name, home)).0, None)
        }
        PIPE_CUT => {
            let (home, name) = from.home().zip(from.text()).ok_or_else(garbled)?;
            owner.pipes().cut_for(&name, home);
            reply(Ok(0))
        }
        PIPE_WAIT => {
            let mut read = || Some((from.maybe()?, from.text()?));
            let (time, name) = read().ok_or_else(garbled)?;
            match owner.pipes().wait_here(&name, time.map(Duration::from_micros)) {
                Some(Vacancy { free, default }) => {
                    let default = default.map(|default| default.as_micros() as u64);
                    send(line, &Body::default().number(0).byte(free.into()).maybe(default).0, None)
                }
                None => reply(Err(Status::OBJECT_NAME_NOT_FOUND)),
            }
        }
        _ => Err(garbled()),
    }
}

/// 剩下的都是矩形，一个个都要在 `within` 里
fn rects_in(from: &mut Fields, within: &Rect) -> Option<Vec<Rect>> {
    let mut parts = Vec::with_capacity(from.0.len() / 16);
    while !from.0.is_empty() {
        let part = rect_in(from)?;
        if pixels_of(&part).is_none() || base_nt::paint::intersect(&part, within) != part {
            return None;
        }
        parts.push(part);
    }
    Some(parts)
}

/// 问进程 `mac` 一件管道的事，用完就断：建、连管道不常有，用不着留着连接。没了的、答乱了的当没有这个名字
fn ask_pipe(mac: u32, body: Body) -> Result<Vec<u8>, Status> {
    ask_line(mac, &body).map(|(_, body, _)| body)
}

/// 同上，连接也交回去：还有话要说的
fn ask_line(mac: u32, body: &Body) -> Result<(UnixStream, Vec<u8>, Option<OwnedFd>), Status> {
    const NONE: Status = Status::OBJECT_NAME_NOT_FOUND;
    let line = connect(mac).map_err(|_| NONE)?;
    send(&line, &body.0, None).map_err(|_| NONE)?;
    let (body, fd) = receive(&line).ok().flatten().ok_or(NONE)?;
    Ok((line, body, fd))
}

/// 答案的状态；成功的话 `from` 后面是答案
fn status_first(from: &mut Fields) -> Result<(), Status> {
    match from.number() {
        Some(0) => Ok(()),
        Some(status) => Err(Status(status)),
        None => Err(Status::OBJECT_NAME_NOT_FOUND),
    }
}

/// 进程 `mac` 有没有叫 `name`（大写）的管道：样子、几个实例
pub(crate) fn pipe_look(mac: u32, name: &[u16]) -> Option<(Shape, u32)> {
    let body = ask_pipe(mac, Body::default().byte(PIPE_LOOK).text(name)).ok()?;
    let mut from = Fields(&body);
    status_first(&mut from).ok()?;
    Some((from.shape()?, from.number()?))
}

/// 连进程 `mac` 的管道 `name`（大写）
pub(crate) fn pipe_open(mac: u32, name: &[u16], access: u32) -> Result<(Handed, OwnedFd), Status> {
    let me = base_nt::process::id_from_mac(std::process::id());
    let ask = Body::default().byte(PIPE_OPEN).number(access).number(me).text(name);
    let (line, body, fd) = ask_line(mac, &ask)?;
    let mut from = Fields(&body);
    status_first(&mut from)?;
    // 没拿全的（那个进程正好没了）是没连上：不说收到，也不说等到了
    let whole = || {
        let (handed, fd) = from.pipe_end().zip(fd)?;
        let one = |_| Some(Arc::new(receive(&line).ok()??.1?.into()));
        Some((handed, fd, (0..from.number()?).map(one).collect::<Option<_>>()?))
    };
    let (handed, fd, lines) = whole().ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    drop(Came { lines, by: me });
    let _ = send(&line, &[TAKEN], None);
    Ok((handed, fd))
}

/// 去实例所在的进程等人来连（[`crate::pipes::Pipes::listen`]）：那边先答的，和以后说等到了的那条连接（[`crate::pipes::told`]）。
/// 那个进程没了的答 None
pub(crate) fn pipe_listen(home: Home, name: &[u16], no_wait: bool) -> Option<((Status, u32), UnixStream)> {
    let line = connect(home.mac).ok()?;
    let body = Body::default().byte(PIPE_LISTEN).home(&home).byte(no_wait.into()).text(name);
    send(&line, &body.0, None).ok()?;
    crate::pipes::told(&line).map(|said| (said, line))
}

/// 实例连着的是哪个进程（[`crate::pipes::Pipes::other`]）。没有人连着、问不到的答 0
pub(crate) fn pipe_client(home: Home, name: &[u16]) -> u32 {
    let asked = ask_pipe(home.mac, Body::default().byte(PIPE_CLIENT).home(&home).text(name));
    asked.map_or(0, |body| {
        let mut from = Fields(&body);
        status_first(&mut from).ok().and_then(|()| from.number()).unwrap_or(0)
    })
}

/// 断开了那边的实例，以后归这边了（[`crate::pipes::Pipes::cut_for`]）。那个进程没了的不用说
pub(crate) fn pipe_cut(home: Home, name: &[u16]) {
    let _ = ask_pipe(home.mac, Body::default().byte(PIPE_CUT).home(&home).text(name));
}

/// 进程 `mac` 的管道 `name`（大写）有没有空的实例，没有的在那边等一小会儿，见 [`crate::pipes::Pipes::wait_here`]
pub(crate) fn pipe_wait(mac: u32, name: &[u16], most: Option<Duration>) -> Option<Vacancy> {
    let micros = most.map(|most| most.as_micros().min(u64::MAX.into()) as u64);
    let body = ask_pipe(mac, Body::default().byte(PIPE_WAIT).maybe(micros).text(name)).ok()?;
    let mut from = Fields(&body);
    status_first(&mut from).ok()?;
    Some(Vacancy { free: from.byte()? != 0, default: from.maybe()?.map(Duration::from_micros) })
}

/// 别的进程要的句柄：-1 是这个进程自己（XD/their_pseudo_process）
fn find(owner: &impl Owner, handle: Handle) -> Result<Lent<Object<Mac>>, Status> {
    if handle == CURRENT_PROCESS {
        let object = Object::Process(Arc::new(MacProcess::This));
        let opened = Opened { object, access: PROCESS_ALL_ACCESS };
        return Ok(Lent { opened, flags: HandleFlags::default(), name: None });
    }
    owner.handles().lend(handle)
}

// afunix.c：只等确认，不带套接字的锁；旧底座、正在退出或停住的服务端仍走通常的 accept。
pub(crate) fn local_connected(mac: u32, id: (u64, u64)) -> io::Result<()> {
    let line = connect(mac)?;
    let limit = Some(Duration::from_millis(200));
    line.set_read_timeout(limit)?;
    line.set_write_timeout(limit)?;
    send(&line, &Body::default().byte(LOCAL_CONNECTED).wide(id.0).wide(id.1).0, None)?;
    receive(&line).map(|_| ())
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn console_line(id: u32) -> io::Result<UnixStream> {
    use base_nt::process::{mac_from_id, parent_id};
    let id = if id == u32::MAX { parent_id() } else { id };
    if id == 0 || id % 4 != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let line = connect(mac_from_id(id))?;
    send(&line, &[CONSOLE_LINE], None)?;
    let (_, Some(fd)) = receive(&line)?.ok_or(io::ErrorKind::NotConnected)? else {
        return Err(io::ErrorKind::NotConnected.into());
    };
    Ok(fd.into())
}

pub(crate) fn frame_line(mac: u32, hwnd: u32) -> Option<(UnixStream, [u8; 16])> {
    let line = connect(mac).ok()?;
    let until = Some(Instant::now() + Duration::from_secs(2));
    send_until(&line, &Body::default().byte(FRAME_LINE).number(hwnd).0, None, until).ok()?;
    let (key, _) = receive_until(&line, until).ok()??;
    Some((line, key.try_into().ok()?))
}

pub(crate) fn connect(mac: u32) -> io::Result<UnixStream> {
    let folder = crate::base_folder_from(|name| std::env::var_os(name)).ok_or(io::ErrorKind::NotFound)?;
    let line = UnixStream::connect(socket_path(&folder, mac))?;
    line.set_read_timeout(Some(WITHIN_TIME))?;
    line.set_write_timeout(Some(WITHIN_TIME))?;
    Ok(line)
}

/// 在 `mac` 里跑一个调用，自己开一条连接，最多等 `most`。答跑了没有：这个进程正在退出时用，哪把锁都不碰
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn run_soon(mac: u32, name: &str, parcel: &Parcel, most: std::time::Duration) -> bool {
    let mut body = Body::default().byte(RUN).piece(name.as_bytes()).byte(0);
    body.0.extend_from_slice(&parcel.encode());
    let until = Some(Instant::now() + most);
    let answer = connect(mac).and_then(|line| {
        send_until(&line, &body.0, None, until)?;
        receive_until(&line, until)
    });
    matches!(answer, Ok(Some((body, _))) if Fields(&body).number() == Some(0))
}

/// 问一个进程事的连接，用的时候锁着：一问一答不会串。头一回问才连。跟着记它的走：对象没了、那边结束了就断开，
/// 那边答的线程也跟着走，打过交道的进程再多也不留
#[derive(Debug, Default)]
pub(crate) struct Line(Mutex<Option<UnixStream>>);

impl Line {
    /// 问 `mac` 一件事，`then` 看答案（状态后面的部分）
    fn ask<T>(
        &self,
        mac: u32,
        body: &[u8],
        fd: Option<BorrowedFd>,
        until: Option<Instant>,
        then: impl FnOnce(&UnixStream, Fields, Option<OwnedFd>) -> Result<T, Status>,
    ) -> Result<T, Status> {
        // ADR 0355：普通短问答也把占线、写和分段读取算在原有二十秒内。
        let end = until.unwrap_or_else(|| Instant::now() + WITHIN_TIME);
        let mut line = lock_until(&self.0, end)?;
        if line.is_none() {
            *line = Some(connect(mac).map_err(|_| GONE)?);
        }
        let on = line.as_ref().ok_or(GONE)?;
        let answer = send_until(on, body, fd, Some(end)).and_then(|()| receive_until(on, Some(end)));
        let Ok(Some((body, fd))) = answer else {
            // 断了、乱了：这条不要了，下次重连
            *line = None;
            return Err(GONE);
        };
        let mut fields = Fields(&body);
        match fields.number() {
            Some(0) => then(on, fields, fd),
            Some(status) => Err(Status(status)),
            None => Err(Status::UNSUCCESSFUL),
        }
    }
    pub(crate) fn hang_up(&self) {
        lock(&self.0).take();
    }
    /// 没连着，或者那边已经断开了。正在问的不算
    fn idle_and_dead(&self) -> bool {
        let line = match self.0.try_lock() {
            Ok(line) => line,
            Err(TryLockError::Poisoned(line)) => line.into_inner(),
            Err(TryLockError::WouldBlock) => return false,
        };
        let Some(line) = &*line else { return true };
        let mut byte = 0u8;
        // 安全：看一眼有没有东西，不拿走、不等；byte 是自己的
        let seen =
            unsafe { libc::recv(line.as_raw_fd(), (&raw mut byte).cast(), 1, libc::MSG_PEEK | libc::MSG_DONTWAIT) };
        // 没人在问的时候那边不会说话：读得到东西的也是乱了
        seen >= 0
            || !matches!(io::Error::last_os_error().kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted)
    }
}

/// 只管告诉那边的连接（换前台、按键，[`Peers::tell`]），和还欠着几个没答。平常那边马上答；它停住了的，话留在套接字里，
/// 它接着跑时一句句照次序做，这边不跟着停住
#[derive(Default)]
struct Slip(Mutex<Option<(UnixStream, usize)>>);

impl Slip {
    /// 等那边答多久
    const WITHIN: Duration = Duration::from_millis(500);
    /// 欠到这么多句的不再送了：再多，套接字里放不下，写的人就停住了
    const MOST_OWED: usize = 200;
    const ROOM: i32 = 64 * 1024;

    /// 收下已经到了的答话，答最后一句。连接没有、断了的变成 None
    fn collect(held: &mut Option<(UnixStream, usize)>, end: Instant) {
        while let Some((line, owed)) = held {
            let mut byte = 0u8;
            // 安全：看一眼有没有东西，不拿走、不等；byte 是自己的
            let seen =
                unsafe { libc::recv(line.as_raw_fd(), (&raw mut byte).cast(), 1, libc::MSG_PEEK | libc::MSG_DONTWAIT) };
            let nothing = seen < 0
                && matches!(io::Error::last_os_error().kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted);
            if nothing {
                return;
            }
            // 没欠着却有东西来的是乱了
            if seen > 0 && *owed > 0 && matches!(receive_until(line, Some(end)), Ok(Some(_))) {
                *owed -= 1;
            } else {
                *held = None;
            }
        }
    }

    fn tell(&self, mac: u32, body: &[u8]) -> Result<Option<Outcome>, Status> {
        // ADR 0355：一个停住的前台进程不能让输入线程一直等写，也不能靠半包续期。
        let end = Instant::now() + Slip::WITHIN;
        let mut held = lock_until(&self.0, end)?;
        Slip::collect(&mut held, end);
        let (line, owed) = match &mut *held {
            Some((line, owed)) => (line, owed),
            none => {
                let line = connect(mac).map_err(|_| GONE)?;
                // 安全：只给自己的套接字放大写的地方，值是自己的。放不大的照原来那么大
                let room = Slip::ROOM;
                unsafe {
                    libc::setsockopt(line.as_raw_fd(), libc::SOL_SOCKET, libc::SO_SNDBUF, (&raw const room).cast(), 4)
                };
                let (line, owed) = none.insert((line, 0));
                (line, owed)
            }
        };
        if *owed >= Slip::MOST_OWED {
            return Ok(None);
        }
        if send_until(line, body, None, Some(end)).is_err() {
            *held = None;
            return Err(GONE);
        }
        *owed += 1;
        // 前面还有没答的：它还停着，不再等
        if *owed > 1 {
            return Ok(None);
        }
        let mut started = false;
        let answer = match receive_frame(line, Some(end), &mut started) {
            Ok(Some((answer, _))) => answer,
            Err(e) if !started && matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                return Ok(None);
            }
            _ => {
                *held = None;
                return Err(GONE);
            }
        };
        *owed = 0;
        let mut fields = Fields(&answer);
        status_first(&mut fields)?;
        outcome_in(fields).map(Some).ok_or(Status::UNSUCCESSFUL)
    }

    /// 没有连着的了。正在用的不算
    fn is_dead(&self) -> bool {
        let Ok(held) = self.0.try_lock() else { return false };
        let Some((line, _)) = &*held else { return true };
        // ADR 0355：还拿着所有进程共用的表，只看断没断，不替别人等半包。
        let mut byte = 0u8;
        // 安全：同 collect，只看一个字节，缓冲在本地。
        let seen =
            unsafe { libc::recv(line.as_raw_fd(), (&raw mut byte).cast(), 1, libc::MSG_PEEK | libc::MSG_DONTWAIT) };
        seen == 0
            || (seen < 0
                && !matches!(io::Error::last_os_error().kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted))
    }
}

/// 往别的进程的句柄表里放、从里面拿
#[derive(Default)]
pub struct Peers {
    /// 从别的进程取回键时找自己的注册表；句柄表的主人也拿着 Peers，不能互相留住。
    owner: Option<Weak<dyn Owner>>,
    /// 只知道 Mac 的进程号的（窗口的主人）和谁连着。有句柄的，连接跟着对象走（[`Line`]）
    lines: Mutex<HashMap<u32, Arc<Line>>>,
    /// 告诉它一声就走的，另外一条：它停住时别的问话不跟着乱
    slips: Mutex<HashMap<u32, Arc<Slip>>>,
    /// 截屏不排在普通问话、读写窗口 DC 的后面。
    capture: Mutex<Capture>,
    /// 读写别人的画面用的那块共享内存，一次一个人用
    sheet: Mutex<Option<Sheet>>,
}

/// 文档「BitBlt」、two/capture.c：抄屏幕看到的是各窗口的画面。这里的等待是底座内部的预算，
/// 一扇窗口来不及交就跳过；同一进程只许欠一张，不能每扇窗口、每帧都等一次。
#[derive(Default)]
struct Capture {
    lines: HashMap<u32, (UnixStream, bool)>,
    sheet: Option<Sheet>,
}

impl Capture {
    fn add(&mut self, mac: u32, line: UnixStream) -> io::Result<()> {
        let limit = Some(Duration::from_millis(100));
        line.set_read_timeout(limit)?;
        line.set_write_timeout(limit)?;
        self.lines.retain(|_, (line, _)| !Self::ready(line));
        self.lines.insert(mac, (line, false));
        Ok(())
    }

    fn ready(line: &UnixStream) -> bool {
        let mut poll = libc::pollfd { fd: line.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // 安全：只看自己的一条连接，不取走答话。
        unsafe { libc::poll(&mut poll, 1, 0) > 0 }
    }

    fn read(&mut self, mac: u32, top: u32, r: Rect, out: &mut Vec<u32>) -> Result<(), Status> {
        let count = pixels_of(&r).ok_or(Status::INVALID_PARAMETER)?;
        if !self.lines.contains_key(&mac) {
            self.add(mac, connect(mac).map_err(|_| GONE)?).map_err(|_| GONE)?;
        }
        let (line, owed) = self.lines.get_mut(&mac).ok_or(GONE)?;
        if *owed {
            if !Self::ready(line) {
                return Err(GONE);
            }
            // 迟到的可能只有半条，连同旧连接一起扔掉。
            self.lines.remove(&mac);
            return Err(GONE);
        }
        let sheet = Sheet::room(&mut self.sheet, count).map_err(|_| Status::NO_MEMORY)?;
        let body = with_rect(Body::default().byte(READ_LAYER).number(top), &r);
        // 发送半途失败时不会有完整的答话，不能把它当成欠着的一帧。
        let until = Some(window_deadline());
        if send_until(line, &body.0, Some(sheet.fd()), until).is_err() {
            self.sheet = None;
            self.lines.remove(&mac);
            return Err(GONE);
        }
        let answer = receive_until(line, until);
        match answer {
            Ok(Some((bytes, _))) => status_first(&mut Fields(&bytes))?,
            _ => {
                // 对方恢复后还会往收到的 fd 里写，下一扇窗口必须换一块。
                self.sheet = None;
                if matches!(answer, Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)) {
                    *owed = true;
                } else {
                    self.lines.remove(&mac);
                }
                return Err(GONE);
            }
        }
        out.clear();
        out.extend_from_slice(&sheet.pixels()[..count]);
        Ok(())
    }
}

/// 那边已经没了
const GONE: Status = Status::PROCESS_IS_TERMINATING;

impl Peers {
    pub fn with_owner(owner: Weak<impl Owner + 'static>) -> Self {
        Self { owner: Some(owner), ..Self::default() }
    }

    /// 问 `process` 一件事，`then` 看答案（状态后面的部分）。那边已经结束了的答 [`Status::PROCESS_IS_TERMINATING`]
    /// （XD/put_after_exit、take_after_exit）
    fn ask<T>(
        &self,
        process: &MacProcess,
        body: &[u8],
        fd: Option<BorrowedFd>,
        then: impl FnOnce(&UnixStream, Fields, Option<OwnedFd>) -> Result<T, Status>,
    ) -> Result<T, Status> {
        use base_nt::process::Process;
        let (mac, line) = match process {
            MacProcess::This => return Err(Status::UNSUCCESSFUL),
            MacProcess::Child(child) => (child.mac(), child.line()),
            MacProcess::Other(other) => (other.mac, &other.line),
        };
        if process.exit_code().is_some() {
            return Err(GONE);
        }
        line.ask(mac, body, fd, None, then)
    }

    /// 同 [`Peers::ask`]，进程给的是 Mac 的进程号。进程号会给别的进程再用：连着的那个没了就重连
    fn ask_mac<T>(
        &self,
        mac: u32,
        body: &[u8],
        fd: Option<BorrowedFd>,
        until: Option<Instant>,
        then: impl FnOnce(&UnixStream, Fields, Option<OwnedFd>) -> Result<T, Status>,
    ) -> Result<T, Status> {
        let line = {
            let mut lines = lock(&self.lines);
            if lines.get(&mac).is_none_or(|line| line.idle_and_dead()) {
                // 要新连一条了：顺手把没了的都去掉
                lines.retain(|_, line| !line.idle_and_dead());
            }
            Arc::clone(lines.entry(mac).or_default())
        };
        let done = line.ask(mac, body, fd, until, then);
        if done.is_err() && line.idle_and_dead() {
            let mut lines = lock(&self.lines);
            if lines.get(&mac).is_some_and(|now| Arc::ptr_eq(now, &line)) {
                lines.remove(&mac);
            }
        }
        done
    }

    /// 要 `process` 把顶层窗口 `top` 的 `r` 那块像素放进共享内存（`kind` 是 [`READ_PICTURE`] 或 [`READ_LAYER`]），抄进 `out`
    fn read_pixels(&self, kind: u8, process: u32, top: u32, r: Rect, out: &mut Vec<u32>) -> Result<(), Status> {
        let count = pixels_of(&r).ok_or(Status::INVALID_PARAMETER)?;
        let until = window_deadline();
        let mut slot = lock_until(&self.sheet, until)?;
        let sheet = Sheet::room(&mut slot, count).map_err(|_| Status::NO_MEMORY)?;
        let body = with_rect(Body::default().byte(kind).number(top), &r);
        // 和 Capture 一样，断线不代表对方用完了那块共享页。
        if let Err(e) = self.ask_mac(process, &body.0, Some(sheet.fd()), Some(until), |_, _, _| Ok(())) {
            *slot = None;
            return Err(e);
        }
        out.clear();
        out.extend_from_slice(&sheet.pixels()[..count]);
        Ok(())
    }
}

fn procedure_reply(line: &UnixStream, body: &[u8], until: Option<Instant>) -> Result<Vec<u8>, Status> {
    match send_until(line, body, None, until).and_then(|()| receive_until(line, until)) {
        Ok(Some((body, _))) => Ok(body),
        Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => Err(Status::TIMEOUT),
        _ => Err(GONE),
    }
}

/// 进程单子里的一条（[`LISTED`]）
fn listed_in(mut answer: Fields) -> Result<base_nt::process::Listed, Status> {
    let mut read = || {
        let (id, parent) = (answer.number()?, answer.number()?);
        let name = answer.piece()?.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
        let mut figures = [0; base_nt::process::Figures::WORDS];
        for word in &mut figures {
            *word = answer.wide()?;
        }
        let figures = base_nt::process::Figures::from_words(figures);
        let count = answer.number()?;
        let mut thread = || {
            let mut words = [0; 8];
            for word in &mut words {
                *word = answer.wide()?;
            }
            Some(base_nt::process::ListedThread::from_words(words))
        };
        let threads = (0..count).map(|_| thread()).collect::<Option<_>>()?;
        Some(base_nt::process::Listed { id, parent, name, threads, figures })
    };
    read().ok_or(Status::UNSUCCESSFUL)
}

/// 在别的进程里跑完一个调用的答案（[`RUN`]）
fn outcome_in(mut answer: Fields) -> Option<Outcome> {
    let (status, high) = (Status(answer.number()?), answer.number()?);
    let (set, error) = (answer.byte()? != 0, answer.number()?);
    let count = answer.number()?;
    let answers = (0..count).map(|_| Some((answer.wide()?, answer.piece()?.to_vec()))).collect::<Option<_>>()?;
    Some(Outcome { status, high, error: set.then_some(error), answers })
}

fn handle_in(mut answer: Fields) -> Result<Handle, Status> {
    answer.wide().map(|handle| handle as Handle).ok_or(Status::UNSUCCESSFUL)
}

impl Elsewhere<Mac> for Peers {
    fn take(&self, from: &MacProcess, source: Handle, close: bool) -> Result<Lent<Object<Mac>>, Status> {
        let shelf = crate::shared::named().map(|shelf| shelf as &'static dyn Shelf);
        let body = Body::default().byte(TAKE).wide(source as u64).byte(close.into());
        self.ask(from, &body.0, None, |line, mut answer, fd| {
            let mut read = || Some((answer.number()?, answer.flags()?, answer.carried()?));
            let taken = read().ok_or(Status::UNSUCCESSFUL).and_then(|(access, flags, carried)| {
                let (object, name) = if matches!(carried.what, What::Key(..)) {
                    let owner = self.owner.as_ref().and_then(Weak::upgrade).ok_or(Status::UNSUCCESSFUL)?;
                    unpack_in(carried, fd, shelf, access, owner.registry())?
                } else {
                    unpack(carried, fd, shelf, access)?
                };
                Ok(Lent { opened: Opened { object, access }, flags, name })
            });
            // 接好了（或者接不了）：那边可以放手了；等它真放了手
            let _ = send(line, &[TAKEN], None).and_then(|()| receive(line));
            taken
        })
    }

    fn put(&self, to: &MacProcess, object: Object<Mac>, access: u32, flags: HandleFlags) -> Result<Handle, Status> {
        let shelf = crate::shared::named().map(|shelf| shelf as &'static dyn Shelf);
        let (carried, fd) = pack(&object, shelf)?;
        let body = Body::default().byte(PUT).number(access).flags(flags).carried(&carried);
        self.ask(to, &body.0, fd.as_ref().map(AsFd::as_fd), |_, answer, _| handle_in(answer))
    }

    fn close(&self, from: &MacProcess, source: Handle) -> Result<(), Status> {
        let body = Body::default().byte(CLOSE).wide(source as u64);
        self.ask(from, &body.0, None, |_, _, _| Ok(()))
    }

    fn within(
        &self,
        process: &MacProcess,
        source: Handle,
        access: u32,
        attributes: u32,
        options: u32,
    ) -> Result<Handle, Status> {
        let body = Body::default().byte(WITHIN).wide(source as u64).number(access).number(attributes).number(options);
        self.ask(process, &body.0, None, |_, answer, _| handle_in(answer))
    }

    fn run(
        &self,
        process: &MacProcess,
        name: &str,
        parcel: &Parcel,
        section: Option<&Opened<Object<Mac>>>,
    ) -> Result<Outcome, Status> {
        let shelf = crate::shared::named().map(|shelf| shelf as &'static dyn Shelf);
        let body = Body::default().byte(RUN).piece(name.as_bytes());
        let (mut body, fd) = match section {
            None => (body.byte(0), None),
            Some(section) => {
                let (carried, fd) = pack(&section.object, shelf)?;
                (body.byte(1).number(section.access).carried(&carried), fd)
            }
        };
        body.0.extend_from_slice(&parcel.encode());
        let fd = fd.as_ref().map(AsFd::as_fd);
        self.ask(process, &body.0, fd, |_, answer, _| outcome_in(answer).ok_or(Status::UNSUCCESSFUL))
    }

    fn everyone(&self) -> Vec<base_nt::process::Listed> {
        // 头一个是自己。没了的、问不到的不列
        let others = everyone().into_iter().skip(1);
        others
            .filter_map(|mac| self.ask_mac(mac, &[LISTED], None, None, |_, answer, _| listed_in(answer)).ok())
            .collect()
    }

    fn window_owner(&self, window: u64) -> Option<u32> {
        crate::shared::shared()?.live_owner(base_nt::window::block_of(window)?)
    }

    fn with_windows(&self) -> Vec<u32> {
        crate::shared::shared().map(|shared| shared.range_owners()).unwrap_or_default()
    }

    // 同 OpenThread：线程号按批领取。对方仍要查队列表，领过号不表示线程还活着。
    fn queue_processes(&self, thread: u32) -> Vec<u32> {
        let Some(shared) = crate::shared::shared() else { return self.with_windows() };
        shared.thread_taker(thread.into()).filter(|&mac| mac != std::process::id()).into_iter().collect()
    }

    fn view(&self, process: u32, window: u32, whole: bool) -> Result<View, Status> {
        let body = Body::default().byte(LOOK).number(window).byte(whole.into());
        self.ask_mac(process, &body.0, None, Some(window_deadline()), |_, answer, _| {
            View::decode(answer.0).ok_or(Status::UNSUCCESSFUL)
        })
    }

    fn read_picture(&self, process: u32, top: u32, r: Rect, out: &mut Vec<u32>) -> Result<(), Status> {
        self.read_pixels(READ_PICTURE, process, top, r, out)
    }

    fn read_layer(&self, process: u32, top: u32, area: Rect, out: &mut Vec<u32>) -> Result<(), Status> {
        lock(&self.capture).read(process, top, area, out)
    }

    fn write_picture(&self, process: u32, top: u32, r: Rect, parts: &[Rect], pixels: &[u32]) -> Result<(), Status> {
        let count = pixels_of(&r).filter(|&count| count <= pixels.len()).ok_or(Status::INVALID_PARAMETER)?;
        let until = window_deadline();
        let mut slot = lock_until(&self.sheet, until)?;
        let sheet = Sheet::room(&mut slot, count).map_err(|_| Status::NO_MEMORY)?;
        sheet.pixels()[..count].copy_from_slice(&pixels[..count]);
        let body = with_rect(Body::default().byte(WRITE_PICTURE).number(top), &r);
        let body = parts.iter().fold(body, with_rect);
        let result = self.ask_mac(process, &body.0, Some(sheet.fd()), Some(until), |_, _, _| Ok(()));
        if result.is_err() {
            *slot = None;
        }
        result
    }

    fn tell(&self, process: u32, name: &str, parcel: &Parcel) -> Result<Option<Outcome>, Status> {
        let mut body = Body::default().byte(RUN).piece(name.as_bytes()).byte(0);
        body.0.extend_from_slice(&parcel.encode());
        let slip = {
            let mut slips = lock(&self.slips);
            if !slips.contains_key(&process) {
                // 多记一个了：顺手把没了的都去掉
                slips.retain(|_, slip| !slip.is_dead());
            }
            Arc::clone(slips.entry(process).or_default())
        };
        slip.tell(process, &body.0)
    }

    fn debug(&self, process: &MacProcess, port: &Arc<base_nt::debug::Debug>, inherit: bool) -> Result<(), Status> {
        use base_nt::process::Process as _;
        crate::debug::attach(crate::jobs::mac_of(process), process.id(), port, inherit, DEBUG)
    }

    fn run_in(&self, process: u32, name: &str, parcel: &Parcel, wait: ReplyWait) -> Result<Outcome, Status> {
        let mut body = Body::default().byte(RUN).piece(name.as_bytes()).byte(0);
        body.0.extend_from_slice(&parcel.encode());
        let ReplyWait::Procedure(until) = wait else {
            let until =
                Some(if name == crate::calls::BRANCH { window_deadline() } else { Instant::now() + WITHIN_TIME });
            return self
                .ask_mac(process, &body.0, None, until, |_, answer, _| outcome_in(answer).ok_or(Status::UNSUCCESSFUL));
        };
        // ADR 0355。等窗口过程用专线，超时丢整条连接，迟到的半包不会算成下次回答。
        let line = connect(process).map_err(|_| GONE)?;
        if until.is_none() {
            line.set_read_timeout(None).map_err(|_| GONE)?;
        }
        let body = procedure_reply(&line, &body.0, until)?;
        let mut fields = Fields(&body);
        match fields.number() {
            Some(0) => outcome_in(fields).ok_or(Status::UNSUCCESSFUL),
            Some(status) => Err(Status(status)),
            None => Err(Status::UNSUCCESSFUL),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::session::Leaving;
    // nofront.c：桌面窗口和外壳分属两个进程，按进程号拿到的映像名和句柄答的一样。
    #[test]
    fn b144_desktop_image() {
        let mac = crate::progman::DESKTOP_MAC;
        let desktop = Other::open(mac);
        assert!(
            desktop.is_some_and(|d| d.image().ends_with(r"\csrss.exe") && image_of(mac).as_deref() == Some(d.image()))
        );
        assert_ne!(mac, crate::progman::MAC);
        assert_ne!(crate::progman::DESKTOP_THREAD, crate::progman::THREAD);
    }

    // ADR 0352、BitBlt：那边拿了共享页还没用完就断线。下一次不能复用同一块。
    #[test]
    fn review_picture_cut() -> io::Result<()> {
        for write in [true, false] {
            let (ours, remote) = UnixStream::pair()?;
            let peers = Peers::default();
            lock(&peers.lines).insert(7, Arc::new(Line(Mutex::new(Some(ours)))));
            let other = std::thread::spawn(move || {
                let (_, fd) = receive(&remote).ok()??;
                let mut stream = &remote;
                stream.write_all(&[4, 0]).ok()?;
                fd
            });
            let mut pixels = vec![0; 1024];
            let result = if write {
                peers.write_picture(7, 1, TILE, &[TILE], &pixels)
            } else {
                peers.read_picture(7, 1, TILE, &mut pixels)
            };
            let fd = other.join().map_err(|_| io::ErrorKind::Other)?;
            assert!(fd.is_some() && result.is_err());
            assert!(lock(&peers.sheet).is_none());
        }
        Ok(())
    }

    #[test]
    fn hung_procedure_partial_notice() -> io::Result<()> {
        // ADR 0355：欠着整句的还能等，读掉了半个头就不能再沿用这条线。
        let (ours, mut remote) = UnixStream::pair()?;
        let slip = Slip(Mutex::new(Some((ours, 0))));
        let worker = std::thread::spawn(move || -> io::Result<()> {
            remote.set_read_timeout(Some(Duration::from_secs(2)))?;
            let _ = receive(&remote)?;
            remote.write_all(&[16, 0])?;
            let _ = receive(&remote)?;
            Ok(())
        });
        let reply = slip.tell(7, &[]);
        let dead = slip.is_dead();
        drop(slip);
        worker.join().map_err(|_| io::ErrorKind::Other)??;
        assert!(dead && reply == Err(GONE));
        Ok(())
    }

    // ADR 0355：调用人没有自己的消息队列时也必须能退出。各测读半包、写不下和已过期。
    #[test]
    fn hung_procedure_deadline() -> io::Result<()> {
        let (ours, mut remote) = UnixStream::pair()?;
        remote.write_all(&[16, 0])?;
        let start = Instant::now();
        assert_eq!(procedure_reply(&ours, &[], Some(window_deadline())), Err(Status::TIMEOUT));
        assert!(start.elapsed() < Duration::from_secs(2));
        let (ours, _remote) = UnixStream::pair()?;
        assert_eq!(procedure_reply(&ours, &[1], Some(Instant::now())), Err(Status::TIMEOUT));
        assert_eq!(procedure_reply(&ours, &vec![0; 2 * 1024 * 1024], Some(window_deadline())), Err(Status::TIMEOUT));
        Ok(())
    }

    // ADR 0352、farchild 的 busy：挪窗口时连接还在，答话分几次到，不能每个字节都重新计时。
    #[test]
    fn review_branch_wait() -> io::Result<()> {
        for slow in [true, false] {
            let (ours, mut remote) = UnixStream::pair()?;
            ours.set_read_timeout(Some(WITHIN_TIME))?;
            let peers = Peers::default();
            lock(&peers.lines).insert(7, Arc::new(Line(Mutex::new(Some(ours)))));
            let other = std::thread::spawn(move || {
                if !matches!(receive(&remote), Ok(Some(_))) {
                    return;
                }
                for byte in 16u32.to_le_bytes().into_iter().chain([0; 12]) {
                    std::thread::sleep(Duration::from_millis(50));
                    if slow && remote.write_all(&[byte]).is_err() {
                        break;
                    }
                }
            });
            let start = Instant::now();
            let reply = peers.run_in(7, crate::calls::BRANCH, &Parcel::default(), ReplyWait::Quick);
            let elapsed = start.elapsed();
            other.join().map_err(|_| io::ErrorKind::Other)?;
            eprintln!("分段={slow} 等了 {elapsed:?}");
            assert!(reply.is_err() && elapsed < Duration::from_millis(500));
        }
        Ok(())
    }

    // two/capture.c 的 BitBlt。用本地套接字模拟只收不答的窗口，不暂停别的进程。
    fn capture_pair() -> io::Result<(Peers, UnixStream)> {
        let (ours, theirs) = UnixStream::pair()?;
        let peers = Peers::default();
        lock(&peers.capture).add(7, ours)?;
        Ok((peers, theirs))
    }

    const TILE: Rect = Rect { left: 0, top: 0, right: 32, bottom: 32 };

    #[test]
    fn b144_stopped_owner() -> io::Result<()> {
        let (peers, stopped) = capture_pair()?;
        let mut out = vec![42];
        let start = Instant::now();
        assert!(peers.read_layer(7, 1, TILE, &mut out).is_err());
        eprintln!("停住一扇 {:?}", start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(1));
        for top in 2..20 {
            assert!(peers.read_layer(7, top, TILE, &mut out).is_err());
        }
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!(out, [42]);
        let (_, fd) = receive(&stopped)?.ok_or(io::ErrorKind::UnexpectedEof)?;
        let mut late = Sheet::received(fd.ok_or(io::ErrorKind::InvalidData)?, 1024)?;
        let mut capture = lock(&peers.capture);
        let next = Sheet::room(&mut capture.sheet, 1024)?;
        next.pixels()[0] = 7;
        late.pixels()[0] = 13;
        assert_eq!(next.pixels()[0], 7);
        send(&stopped, &[0; 12], None)?;
        assert!(capture.read(7, 20, TILE, &mut out).is_err());
        assert!(!capture.lines.contains_key(&7));
        Ok(())
    }

    #[test]
    #[ignore = "只量时间"]
    fn b144_capture_cost() -> io::Result<()> {
        let (peers, there) = capture_pair()?;
        let worker = std::thread::spawn(move || -> io::Result<()> {
            while let Some((_, Some(_fd))) = receive(&there)? {
                send(&there, &[0; 4], None)?;
            }
            Ok(())
        });
        let mut out = Vec::new();
        for _ in 0..7 {
            let start = Instant::now();
            for _ in 0..3000 {
                assert_eq!(peers.read_layer(7, 1, TILE, &mut out), Ok(()));
            }
            eprintln!("抄 3000 次 {:?}", start.elapsed());
        }
        drop(peers);
        assert!(matches!(worker.join(), Ok(Ok(()))));
        Ok(())
    }

    /// 问话的编号不许撞：撞了的，后面那一种再也问不到（2026-12-27「问控制台」和「列进程」都用了 20，小题 two/fore.c 掉了 6 行）。
    /// `OVER` 是答的那边的数
    #[test]
    fn every_question_has_its_own_number() {
        let mut seen = std::collections::BTreeMap::new();
        for line in include_str!("peer.rs").lines() {
            let Some((name, number)) = line.strip_prefix("const ").and_then(|rest| rest.split_once(": u8 = ")) else {
                continue;
            };
            if name != "OVER" {
                assert_eq!(seen.insert(number, name), None, "{name} 和别的问话撞了号 {number}");
            }
        }
        assert!(seen.len() > 20);
    }

    /// 有自己的底座文件夹、自己一个 Mac 进程的题：再跑一遍这个测试程序，只跑 `name` 这一道，那边照 `KEAINIE_PEER_TEST` 知道该做事。
    /// 答的是不是那边（那边做完就回，过没过看它的退出码）
    fn on_its_own(name: &str) -> bool {
        if std::env::var_os("KEAINIE_PEER_TEST").is_some() {
            // 安全：六十秒还没完的，系统来结束它（SIGALRM），算没过，不让整套测试一直等
            unsafe { libc::alarm(60) };
            if std::env::var("KEAINIE_PEER_TEST").as_deref() == Ok("other") {
                // [`another`] 开的：听着，直到叫它结束
                let _owner = listening();
                println!("\n好了");
                let _ = io::stdin().read(&mut [0]);
                report_exit(0x1234_5600);
                std::process::exit(0);
            }
            return true;
        }
        let home = std::env::temp_dir().join(format!("kn-peer-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let done = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("peer::tests::{name}"), "--nocapture", "--test-threads=1"])
            .env_remove("KEAINIE_BASE_HOME")
            .envs([("KEAINIE_HOME", home.as_os_str()), ("KEAINIE_PEER_TEST", "1".as_ref())])
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&home);
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        false
    }

    /// 另一个 Mac 进程，已经听着了。`name` 是正在跑的这一道。[`finish`] 叫它结束，退出码 12345600
    fn another(name: &str) -> std::process::Child {
        let mut process = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("peer::tests::{name}"), "--nocapture", "--test-threads=1"])
            .env("KEAINIE_PEER_TEST", "other")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = io::BufRead::lines(io::BufReader::new(process.stdout.as_mut().unwrap()));
        assert!(said.any(|line| line.unwrap() == "好了"));
        process
    }
    fn finish(mut process: std::process::Child) {
        drop(process.stdin.take());
        process.wait().unwrap();
    }

    /// 句柄表是空的一个主人
    #[derive(Default)]
    struct Nobody(
        Handles<Object<Mac>>,
        crate::pipes::Pipes,
        std::sync::Mutex<Vec<Leaving>>,
        std::sync::atomic::AtomicU32,
    );
    impl Owner for Nobody {
        // 要问的、问几回变一回样子：后面的先出来，最后一个留着；NotAsked 是窗口还没摆出来
        fn asks_before_leaving(&self) -> bool {
            self.2.lock().unwrap().last().is_some_and(|how| *how != Leaving::NotAsked)
        }
        fn is_opening(&self) -> bool {
            self.2.lock().unwrap().pop_if(|how| *how == Leaving::NotAsked).is_some()
        }

        fn ask_again(&self) {
            *self.2.lock().unwrap() = vec![Leaving::Agreed, Leaving::Asking];
        }
        // 最后收的时候还有要问用户的，就给收掉了：整个测试答没过
        fn leave(self: Arc<Self>, _: bool, last: bool, _: Reason) -> u64 {
            if last {
                crate::run::exit_now(self.asks_before_leaving().into());
            }
            7
        }
        fn go_ahead(&self, caller: u64) {
            assert_eq!(caller, 7);
            *self.2.lock().unwrap() = vec![Leaving::Refused];
        }
        fn call_off(&self, caller: u64) {
            assert_eq!(caller, 7);
            self.3.fetch_add(1, Ordering::SeqCst);
        }
        fn standing(&self) -> Standing {
            let mut states = self.2.lock().unwrap();
            let how = if states.len() > 1 { states.pop() } else { states.first().copied() };
            let how = how.unwrap_or(Leaving::NotAsked);
            Standing { how, works: false, draining: false, awaits: Default::default() }
        }
        fn handles(&self) -> &Handles<Object<Mac>> {
            &self.0
        }
        fn close(&self, handle: Handle) -> Status {
            self.0.close(handle)
        }
        fn peb(&self) -> u64 {
            0x1234_5678_9000
        }
        fn token(&self) -> Vec<u8> {
            Vec::new()
        }
        fn listed(&self) -> base_nt::process::Listed {
            base_nt::process::Listed::default()
        }
        fn pipes(&self) -> &crate::pipes::Pipes {
            &self.1
        }
        fn image(&self) -> String {
            "Z:\\雪.exe".into()
        }
        fn run(&self, name: &str, _: Parcel, _: Option<Opened<Object<Mac>>>) -> Outcome {
            println!("跑了 {name}");
            Status::NOT_IMPLEMENTED.into()
        }
        fn look(&self, _: u32, _: bool) -> Option<View> {
            None
        }
        fn read_picture(&self, _: u32, _: Rect, _: &mut [u32]) {}
        fn read_layer(&self, _: u32, _: Rect, _: &mut [u32]) {}
        fn write_picture(&self, _: u32, _: Rect, _: &[Rect], _: &[u32]) {}
    }
    /// 这个进程开始听
    fn listening() -> Arc<Nobody> {
        let owner = Arc::new(Nobody::default());
        serve(&crate::base_folder_from(|name| std::env::var_os(name)).unwrap(), Arc::downgrade(&owner)).unwrap();
        owner
    }

    // man 4 unix：目录探测、短进程号、长进程号都要落在同一个目录。
    #[test]
    fn socket_directory_does_not_depend_on_pid() {
        for size in 90..100 {
            let folder = PathBuf::from("a".repeat(size));
            assert_eq!(socket_path(&folder, 0).parent(), socket_path(&folder, 99998).parent());
        }
    }

    // man 4 unix：只认套接字。进程号一样的普通文件和符号链接都不碰。
    #[test]
    fn sweep_keeps_non_sockets() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!("peer-remains-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        std::fs::write(root.join("999999"), b"mine")?;
        std::os::unix::fs::symlink("999999", root.join("999998"))?;
        sweep(&root);
        let kept = root.join("999999").is_file() && root.join("999998").is_symlink();
        std::fs::remove_dir_all(root)?;
        assert!(kept);
        Ok(())
    }

    /// 从外面看（ADR 0320）：套接字那头有人的才算，只剩文件的不算
    #[test]
    fn only_sockets_with_someone_behind_them_are_running() {
        // ADR 0320：监听进程和套接字目录都要独占，不能动并行测试的 1 号文件。
        if !on_its_own("only_sockets_with_someone_behind_them_are_running") {
            return;
        }
        let _owner = listening();
        let folder = crate::base_folder_from(|name| std::env::var_os(name)).unwrap();
        let me = std::process::id();
        let left = socket_path(&folder, 1);
        let _ = std::fs::remove_file(&left);
        drop(UnixListener::bind(&left).unwrap());
        assert!(everyone().contains(&me));
        let all = running(&folder);
        assert!(left.exists() && all.iter().all(|one| one.mac != 1), "1 号进程不是底座");
        let mine = all.iter().find(|one| one.mac == me).expect("看不到自己");
        assert_eq!((mine.peer(), &images(&[mine])[..]), (Some(me), &[Some("Z:\\雪.exe".to_string())][..]));
        assert_eq!(ask_to_leave(&[mine], false, Reason::LogOut), [Some(Asks::No)]);
        assert!(!mine.wait(Some(Instant::now() + Duration::from_millis(20))));
        std::fs::remove_file(&left).unwrap();
        let _ = std::fs::remove_file(socket_path(&folder, me));
        if let Some(dir) = left.parent() {
            let _ = std::fs::remove_dir(dir);
        }
    }

    /// 停住了的接不了连接，排满了 Mac 答连不上，和没有人一样：看它锁着的字节，它还在。没锁着的不算，更不能去结束它
    #[test]
    fn a_process_with_a_full_queue_is_still_running() {
        let folder = std::env::temp_dir().join(format!("keainie-full-{}", std::process::id()));
        let mut other = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let path = socket_path(&folder, other.id());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let _listener = UnixListener::bind(&path).unwrap();
        let full: Vec<UnixStream> = std::iter::from_fn(|| UnixStream::connect(&path).ok()).take(5000).collect();
        assert!(full.len() < 5000, "排不满");
        assert!(running(&folder).is_empty(), "没有表");
        let table = crate::shared::Shared::open(&crate::shared::table_in(&folder)).unwrap();
        assert!(running(&folder).is_empty(), "进程号给了别人");
        table.here_as(other.id());
        let all = running(&folder);
        assert_eq!(all.iter().map(|one| one.mac).collect::<Vec<_>>(), [other.id()]);
        let one = &all[0];
        assert_eq!((images(&[one]), ask_to_leave(&[one], false, Reason::LogOut)), (vec![None], vec![None]));
        assert!(!one.wait(Some(Instant::now() + Duration::from_millis(20))));
        // 它走了，进程号给了别人：强行结束也碰不到。刚放开的锁，别的测试正在开的子进程还捎带着一会儿
        drop(table);
        let gone = Instant::now() + Duration::from_secs(10);
        while !running(&folder).is_empty() && Instant::now() < gone {
            std::thread::sleep(Duration::from_millis(5));
        }
        crate::leaving::end_together(&[one]);
        assert!(one.wait(None) && other.try_wait().unwrap().is_none());
        let table = crate::shared::Shared::open(&crate::shared::table_in(&folder)).unwrap();
        table.here_as(other.id());
        crate::leaving::end_together(&[one]);
        assert!(!other.wait().unwrap().success());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 正在开门的（锁着自己的字节，还没开始听）也看得到。停环境时等它露面再照常请；久了还不露面的不去问用户，强行结束它
    #[test]
    fn a_program_that_is_still_starting_is_not_missed() {
        use crate::leaving::{Asking, Ending};
        let folder = std::env::temp_dir().join(format!("keainie-starting-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut others: Vec<_> =
            (0..3).map(|_| std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap()).collect();
        let mut macs: Vec<u32> = others.iter().map(std::process::Child::id).collect();
        let tables: Vec<_> = macs
            .iter()
            .map(|&mac| {
                let table = crate::shared::Shared::open(&crate::shared::table_in(&folder)).unwrap();
                table.here_as(mac);
                table
            })
            .collect();
        macs.sort();
        let seen = |folder: &Path| running(folder).iter().map(|one| (one.mac, one.starting)).collect::<Vec<_>>();
        assert_eq!(seen(&folder), macs.iter().map(|&mac| (mac, true)).collect::<Vec<_>>());
        // 一个露了面：不算正在开门
        let path = socket_path(&folder, macs[1]);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let listener = UnixListener::bind(&path).unwrap();
        assert_eq!(seen(&folder), [(macs[0], true), (macs[1], false), (macs[2], true)]);
        drop((listener, std::fs::remove_file(&path)));
        // 自己开完门走了的（开不成的），别人不等；还在的等到了点，不算不理人
        let mut gone = others.remove(0);
        gone.kill().unwrap();
        gone.wait().unwrap();
        let mut tables = tables.into_iter();
        drop(tables.next());
        let since = Instant::now();
        assert!(Asking::new(&folder, None, None).ask().unwrap().is_empty(), "没有要问用户的");
        assert!(since.elapsed() >= Duration::from_secs(4), "它可能马上露面");
        assert!(others.iter_mut().all(|one| one.try_wait().unwrap().is_none()));
        let reaped = std::thread::spawn(move || others.iter_mut().for_each(|one| drop(one.wait())));
        let tables: Vec<_> = tables.collect();
        let last = std::thread::spawn({
            let folder = folder.clone();
            move || Asking::new(&folder, None, None).end()
        });
        reaped.join().unwrap();
        drop(tables);
        assert!(matches!(last.join().unwrap(), Ending::Over));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 锁跟着打开的文件走。开孩子时这个 fd 不带过去：不然自己没了，孩子还替它锁着，看上去一直在
    #[test]
    fn a_child_does_not_keep_its_parent_there() {
        let folder = std::env::temp_dir().join(format!("keainie-inherit-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let table = crate::shared::Shared::open(&crate::shared::table_in(&folder)).unwrap();
        let present = crate::shared::Present::at(&folder);
        table.here_as(7);
        assert!(present.has(7));
        let mut child = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
        drop(table);
        // 别的题同一刻在开进程的，开到一半那一下也有这个 fd，马上就放
        let let_go = soon(|| !present.has(7));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(let_go, "孩子替它锁着");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// 停环境（[`crate::leaving`]）：在问用户的一直等；说了不走的、不理人的说得出是谁，没有窗口的也先不动；叫停的自己不算在里面
    #[test]
    fn nobody_is_ended_while_someone_stays() {
        use crate::leaving::{Asking, Ending};
        if !on_its_own("nobody_is_ended_while_someone_stays") {
            return;
        }
        let owner = listening();
        let folder = crate::base_folder_from(|name| std::env::var_os(name)).unwrap();
        let me = std::process::id();
        let mut helper = another("nobody_is_ended_while_someone_stays");
        let ask = |folder: &Path, except, until| Asking::new(folder, except, until).ask().unwrap();
        let said = |left: Vec<(Running, Leaving)>| left.iter().map(|(one, how)| (one.mac, *how)).collect::<Vec<_>>();
        for why in [Leaving::Refused, Leaving::Silent] {
            *owner.2.lock().unwrap() = vec![why, Leaving::Asking, Leaving::Asking, Leaving::Asking];
            assert_eq!(said(ask(&folder, None, None)), [(me, why)]);
            assert_eq!(*owner.2.lock().unwrap(), [why], "它还在问的时候一直等");
            assert!(helper.try_wait().unwrap().is_none(), "它的帮手还在");
        }
        // 都答应了，谁都还没走；放手就作罢，说了走才走
        assert!(soon(|| owner.3.load(Ordering::SeqCst) == 2), "前两回的都放手了");
        *owner.2.lock().unwrap() = vec![Leaving::Agreed, Leaving::Asking];
        let mut asking = Asking::new(&folder, None, None);
        assert_eq!(said(asking.ask().unwrap()), []);
        assert_eq!(owner.3.load(Ordering::SeqCst), 2, "还等着");
        assert_eq!(said(asking.go().unwrap()), [(me, Leaving::Refused)], "说到了；这一个说了走又不走");
        drop(asking);
        assert!(soon(|| owner.3.load(Ordering::SeqCst) == 3));
        // 答应以后又动过的：别的程序还没答完时不催它，大家都答完了才请它再问一遍，等到它又答应
        *owner.2.lock().unwrap() = vec![Leaving::Moved];
        let mut asking = Asking::new(&folder, None, None);
        assert_eq!(said(asking.ask().unwrap()), []);
        assert_eq!(*owner.2.lock().unwrap(), [Leaving::Moved], "还没轮到再问");
        assert_eq!(said(asking.ask_again().unwrap()), []);
        assert_eq!(*owner.2.lock().unwrap(), [Leaving::Agreed], "再问过了");
        drop(asking);
        // 刚开、窗口还没摆出来的：等它摆出来再问，不当成没有窗口的帮手收掉
        *owner.2.lock().unwrap() = vec![Leaving::Refused, Leaving::NotAsked, Leaving::NotAsked];
        assert_eq!(said(Asking::new(&folder, None, None).ask().unwrap()), [(me, Leaving::Refused)]);
        // 剩下的都不理人：问叫停的人要不要接着等；有人又理人了也说一声，好把框收起来
        *owner.2.lock().unwrap() =
            vec![Leaving::Refused, Leaving::Asking, Leaving::Silent, Leaving::Silent, Leaving::Asking];
        let mut seen = Vec::new();
        let mut asking = Asking::new(&folder, None, None).when_stuck(|left, _| {
            seen.push(left.len());
            true
        });
        assert_eq!(said(asking.ask().unwrap()), [(me, Leaving::Refused)]);
        drop(asking);
        assert_eq!(seen, [0, 1, 1, 0]);
        // 硬停的到点为止
        *owner.2.lock().unwrap() = vec![Leaving::Asking];
        let since = Instant::now();
        let until = since + Duration::from_millis(400);
        assert_eq!(said(ask(&folder, None, Some(until))), [(me, Leaving::Asking)]);
        assert!(since.elapsed() >= Duration::from_millis(400) && since.elapsed() < Duration::from_secs(5));
        // 整个停住了的也是不理人，醒过来还好好的
        let mac = helper.id() as libc::pid_t;
        // 安全：只给自己开的进程发信号
        unsafe { libc::kill(mac, libc::SIGSTOP) };
        assert_eq!(said(ask(&folder, Some(me), None)), [(helper.id(), Leaving::Silent)]);
        // 安全：同上
        unsafe { libc::kill(mac, libc::SIGCONT) };
        assert_eq!(said(ask(&folder, Some(me), None)), []);
        assert!(helper.try_wait().unwrap().is_none(), "没有窗口的还没收");
        // 最后收的时候看到有窗口的，不收，从头问；硬停的不管
        *owner.2.lock().unwrap() = vec![Leaving::Agreed];
        assert!(matches!(Asking::new(&folder, Some(helper.id()), None).end(), Ending::AskAgain));
        assert!(matches!(Asking::new(&folder, Some(me), None).end(), Ending::Over));
        assert!(helper.wait().unwrap().success());
    }

    /// 停住了的有几个，一共只等一回
    #[test]
    fn several_that_do_not_answer_are_asked_together() {
        let pairs: Vec<_> = (0..5).map(|_| UnixStream::pair().unwrap()).collect();
        let present = Arc::new(crate::shared::Present::at(Path::new("/nonexistent")));
        let one = |line: &UnixStream| Running {
            mac: 1,
            starting: false,
            line: line.try_clone().ok(),
            present: Arc::clone(&present),
        };
        let all: Vec<Running> = pairs.iter().map(|(line, _)| one(line)).collect();
        // 最后一个答了：前面的等到了点，它的答案也收得到
        send(&pairs[4].1, &[1], None).unwrap();
        let since = Instant::now();
        assert_eq!(
            ask_to_leave(&all.iter().collect::<Vec<_>>(), false, Reason::LogOut),
            [None, None, None, None, Some(Asks::Yes)]
        );
        assert!(since.elapsed() < ABOUT_WITHIN * 2, "{:?}", since.elapsed());
    }

    /// 这个进程有几条线程、开着几个 fd
    fn threads_and_fds() -> (i32, usize) {
        // 安全：info 是自己的，长度照实说
        let threads = unsafe {
            let mut info: libc::proc_taskinfo = std::mem::zeroed();
            let size = std::mem::size_of_val(&info) as i32;
            let me = std::process::id() as i32;
            assert_eq!(libc::proc_pidinfo(me, libc::PROC_PIDTASKINFO, 0, (&raw mut info).cast(), size), size);
            info.pti_threadnum
        };
        (threads, std::fs::read_dir("/dev/fd").unwrap().count())
    }

    /// 等到 `settled`，最多五秒
    fn soon(settled: impl Fn() -> bool) -> bool {
        for _ in 0..500 {
            if settled() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// 打开一个不是自己开的进程、马上关掉，几百次：两边的线程、连接都不留（这里两边是同一个进程）
    #[test]
    fn opening_and_closing_a_process_leaves_nothing_behind() {
        if !on_its_own("opening_and_closing_a_process_leaves_nothing_behind") {
            return;
        }
        let _owner = listening();
        let me = std::process::id();
        drop(Other::open(me).unwrap());
        let few = |(threads, fds): (i32, usize)| threads <= 6 && fds <= 12;
        assert!(soon(|| few(threads_and_fds())), "开头 {:?}", threads_and_fds());
        for _ in 0..300 {
            assert_eq!(Other::open(me).unwrap().peb(), 0x1234_5678_9000);
        }
        assert!(soon(|| few(threads_and_fds())), "三百次以后 {:?}", threads_and_fds());
        // 空出来的格子接着用：不接新的一块
        assert!(WATCHERS.next().is_none());
    }

    /// 等着的再多，每一个都拿到真退出码；关了的不占地方（PL/exit_code_after_130）
    #[test]
    fn every_watcher_hears_the_exit_code() {
        if !on_its_own("every_watcher_hears_the_exit_code") {
            return;
        }
        let owner = listening();
        let me = std::process::id();
        let mut lines: Vec<UnixStream> = (0..300).map(|_| ask_to_watch(me).unwrap().0).collect();
        lines.drain(..150);
        let watched = || {
            let mut blocks = std::iter::successors(Some(&WATCHERS), |block| block.next());
            blocks.by_ref().flat_map(|block| &block.slots).filter(|slot| slot.load(Ordering::SeqCst) != 0).count()
        };
        assert!(soon(|| watched() == 150), "{}", watched());
        let other = Other::open(me).unwrap();
        assert!(soon(|| watched() == 151));
        let late = connect(me).unwrap();
        report_exit(0x1234_5600);
        // 退出码已经交过一遍了才来等的，也拿得到
        send(&late, &[WATCH], None).unwrap();
        for line in lines.iter().chain([&late]) {
            let (body, _) = receive(line).unwrap().unwrap();
            let Some(Told::Over(ended)) = Told::read(&body) else { panic!("{body:?}") };
            // 在信号处理里拼的，和 send 送的一字不差：映像、谁开的它也在
            assert_eq!((ended.exit, &*ended.image), (0x1234_5600, &*owner.image()));
            assert_eq!((ended.parent, ended.look), (base_nt::process::parent_id(), base_nt::tuning::PROCESS.look()));
            assert_eq!(Told::Over(ended).body().0, body);
        }
        assert!(soon(|| other.exit_code().is_some()));
        assert_eq!(other.exit_code(), Some(0x1234_5600));
    }

    /// 进程正在退出、格子已经走过一遍了，这时才来问它的一条线程的、才交出去的，拿到的都是进程的退出码
    /// （chromium/xthread.c 的 `given_while_exiting`：以前没人告诉，最后读成 1）
    #[test]
    fn a_thread_asked_about_while_leaving_tells_the_exit_code() {
        use base_nt::thread::Thread;
        if !on_its_own("a_thread_asked_about_while_leaving_tells_the_exit_code") {
            return;
        }
        let _owner = listening();
        let me = std::process::id();
        let thread = Arc::new(Thread::new(0));
        thread.register();
        let (here, there) = pair();
        threads::answer(here, thread.id());
        let (body, _) = receive(&there).unwrap().unwrap();
        assert_eq!(Fields(&body[1..]).thread(), Some(thread.about()), "还开着的先说它是什么样");
        assert_eq!(threads::last_words(&body), None);
        let early = connect(me).unwrap();
        report_exit(66);
        send(&early, &Body::default().byte(WATCH_THREAD).wide(thread.id()).0, None).unwrap();
        let heard = |line: &UnixStream| threads::last_words(&receive(line).unwrap().unwrap().0);
        assert_eq!(heard(&there), Some(66), "早就等着的");
        assert_eq!(heard(&early), Some(66), "退出码交过一遍了才来问的");
        let (about, Some(line)) = threads::pack(&thread).unwrap() else { panic!("带着连接") };
        assert_eq!((about.over, heard(&line)), (None, Some(66)), "这时才交出去的");
    }

    /// 交一个进程过去，那边接以前它就结束了：照样接得到，退出码也是真的（PL/inherit_ending、duplicate_ending）
    #[test]
    fn a_process_handed_over_keeps_its_exit_code() {
        const NAME: &str = "a_process_handed_over_keeps_its_exit_code";
        if !on_its_own(NAME) {
            return;
        }
        let process = another(NAME);
        let mac = process.id();
        let object = Object::Process(Arc::new(MacProcess::Other(Other::open(mac).unwrap())));
        let (carried, along) = pack(&object, None).unwrap();
        assert!(carried.has_fd() && matches!(carried.what, What::Watched(_, About { peb: 0x1234_5678_9000, .. })));
        let Some(Along::Fresh(fd)) = along else { panic!("要带着连接") };
        drop(object);
        finish(process);
        let (Object::Process(handed), None) = unpack(carried, Some(fd), None, PROCESS_ALL_ACCESS).unwrap() else {
            panic!("是进程")
        };
        let exit_code = || base_nt::process::Process::exit_code(&*handed);
        assert!(soon(|| exit_code().is_some()));
        assert_eq!(exit_code(), Some(0x1234_5600));
        assert_eq!(base_nt::process::Process::image(&*handed).as_deref(), Some("Z:\\雪.exe"));
        // 交的时候已经连不上、退出码还没到手的：等到了再交
        let asked = std::cell::Cell::new(0);
        let over = Ended {
            exit: 7,
            look: Look::NEW,
            spent: Spent { faults: 9, ..Spent::default() },
            image: "Z:\\a.exe".into(),
            parent: 8,
        };
        let later = || (asked.replace(asked.get() + 1) == 3).then(|| over.clone());
        assert!(matches!(pack_other(mac, later), Ok((What::Process(_, Some(ended)), None)) if ended == over));
    }

    /// 那边停住了（SIGSTOP）：告诉它一声的头一回等半秒，以后一点不等；它接着跑，话一句不少、次序不乱，以后又照常等它答；没了的说得出来
    #[test]
    fn telling_a_stopped_process_does_not_wait_for_it() {
        const NAME: &str = "telling_a_stopped_process_does_not_wait_for_it";
        if !on_its_own(NAME) {
            return;
        }
        let mut process = another(NAME);
        let (peers, mac) = (Peers::default(), process.id());
        let tell = |n: usize| peers.tell(mac, &format!("第 {n} 句"), &Parcel::default());
        // 安全：信号发给自己开的、还没收的子进程
        let signal = |signal: i32| assert_eq!(unsafe { libc::kill(mac as i32, signal) }, 0);
        assert_eq!(tell(0).unwrap().map(|told| told.status), Some(Status::NOT_IMPLEMENTED));
        signal(libc::SIGSTOP);
        let start = Instant::now();
        // 欠得太多的不送了，也不停住
        (1..=Slip::MOST_OWED + 50).for_each(|n| assert_eq!(tell(n), Ok(None)));
        assert!(start.elapsed() < Duration::from_secs(2), "用了 {:?}", start.elapsed());
        signal(libc::SIGCONT);
        let mut said = io::BufRead::lines(io::BufReader::new(process.stdout.as_mut().unwrap())).map(Result::unwrap);
        for n in 0..=Slip::MOST_OWED {
            assert_eq!(said.next(), Some(format!("跑了 第 {n} 句")));
        }
        assert!(soon(|| matches!(tell(9_999), Ok(Some(_)))), "又照常答了");
        assert_eq!(said.next().as_deref(), Some("跑了 第 9999 句"), "欠得太多的那五十句没送");
        drop(said);
        finish(process);
        assert_eq!(tell(1), Err(GONE));
        drop(peers.tell(std::process::id(), "", &Parcel::default()));
        assert!(!lock(&peers.slips).contains_key(&mac), "没了的不留着");
    }

    /// 问过事的进程不留连接：有句柄的跟着对象走，结束了就断；只知道进程号的，没了的在连新的时候去掉
    #[test]
    fn lines_to_processes_go_when_they_do() {
        const NAME: &str = "lines_to_processes_go_when_they_do";
        if !on_its_own(NAME) {
            return;
        }
        let peers = Peers::default();
        let fds = || threads_and_fds().1;
        let (process, start) = (another(NAME), fds());
        let ask = |to: &MacProcess| peers.ask(to, &[IN_A_JOB], None, |_, answer, _| handle_in(answer));
        // 等它结束的一条，问事的一条；对象没了都没了
        let other = MacProcess::Other(Other::open(process.id()).unwrap());
        assert_eq!((ask(&other), ask(&other), fds()), (Ok(0), Ok(0), start + 2));
        drop(other);
        assert!(soon(|| fds() == start), "{} 比 {start}", fds());
        // 句柄还开着，它结束了
        let other = MacProcess::Other(Other::open(process.id()).unwrap());
        assert_eq!(ask(&other), Ok(0));
        let held = fds();
        finish(process);
        assert!(soon(|| base_nt::process::Process::exit_code(&other).is_some()));
        // 问事的、等它结束的两条，还有开它时的两根管子
        assert!(soon(|| fds() == held - 4), "{} 比 {held}", fds());
        assert_eq!(ask(&other), Err(GONE));
        // 只知道进程号的
        let by_number = |mac: u32| peers.ask_mac(mac, &[IN_A_JOB], None, None, |_, answer, _| handle_in(answer));
        let count = || lock(&peers.lines).len();
        let old: Vec<_> = (0..3).map(|_| another(NAME)).collect();
        let macs: Vec<u32> = old.iter().map(std::process::Child::id).collect();
        assert!(macs.iter().all(|&mac| by_number(mac) == Ok(0) && by_number(mac) == Ok(0)));
        assert_eq!(count(), 3);
        old.into_iter().for_each(finish);
        let fresh = another(NAME);
        assert_eq!((by_number(fresh.id()), count()), (Ok(0), 1));
        // 没了的再问：不留一项
        assert_eq!((by_number(macs[0]), count()), (Err(GONE), 1));
        // 进程号给了别的进程（这里照样子做一条那边已经断开的）：重连，问得到
        let (dead, _) = UnixStream::pair().unwrap();
        *lock(&lock(&peers.lines)[&fresh.id()].0) = Some(dead);
        assert_eq!(by_number(fresh.id()), Ok(0));
        finish(fresh);
    }

    /// 进作业的那一下就知道要不要跟着结束：建作业的还没来得及再说什么就没了，也照办（PL/job_owner_exits）
    #[test]
    fn joining_already_says_whether_to_end_together() {
        if !on_its_own("joining_already_says_whether_to_end_together") {
            return;
        }
        let _owner = listening();
        let me = std::process::id();
        drop(join(me, 7, false).unwrap());
        assert!(soon(|| !crate::jobs::here()), "没说跟着结束的接着跑");
        let line = join(me, 7, true).unwrap();
        assert!(crate::jobs::here());
        together(&line, false);
        drop(line);
        assert!(soon(|| !crate::jobs::here()), "收回了的接着跑");
        drop(join(me, 7, true).unwrap());
        // 断开了：这个进程自己结束，退出码 0，走不到下面
        std::thread::sleep(Duration::from_secs(5));
        std::process::exit(1);
    }

    /// 自己在结束的进程不再放新开的子进程出去：退出码也许已经交回去，在作业那边它算走掉了（PL/job_ended）
    #[test]
    fn a_process_that_is_leaving_lets_no_child_go() {
        if !on_its_own("a_process_that_is_leaving_lets_no_child_go") {
            return;
        }
        let into = crate::calls::IntoJobs { breakaway: false, given: Vec::new() };
        let new = Arc::new(MacProcess::This);
        assert_eq!(crate::jobs::place_new(&new, &into), Ok(()));
        leave();
        assert_eq!(crate::jobs::place_new(&new, &into), Err(GONE));
    }

    type PipeEnd = base_nt::file::File<crate::files::MacFile>;

    /// 听着的那个进程建一个管道，把建实例的那一端交出去，自己也留着。`theirs` 当拿着它的进程，答那一端
    fn lent(owner: &Nobody, name: &[u16]) -> (PipeEnd, PipeEnd) {
        let call = base_nt::pipe::Create {
            access: 0xC000_0000 | 0x100 | 0x10_0000,
            share: 3,
            disposition: 3,
            options: 0x20,
            pipe_type: 0,
            read_mode: 0,
            completion: 0,
            most: 1,
            inbound: 512,
            outbound: 512,
            timeout: Some(-500_000),
        };
        let open = base_nt::pipe::check(&call).unwrap();
        let (server, _) = owner.1.create(name, &call, open).unwrap();
        let (fd, passed) = crate::files::to_inherit(&server);
        let there = crate::files::wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, 0).unwrap();
        (server, there)
    }

    /// Lent/cut_wait_keep、cut_never_keep：拿着建实例那一端的进程断开了它，建管道的进程自己那份还开着，
    /// 也不再让人连上断开了的那一个
    #[test]
    fn a_pipe_disconnected_there_is_not_offered_here() {
        if !on_its_own("a_pipe_disconnected_there_is_not_offered_here") {
            return;
        }
        let (owner, theirs) = (listening(), crate::pipes::Pipes::default());
        let name: Vec<u16> = "LENT".encode_utf16().collect();
        let (_server, there) = lent(&owner, &name);
        assert_eq!(theirs.disconnect(there.storage().pipe().unwrap()), Status::SUCCESS);
        let open = base_nt::file::Open {
            access: 0xC000_0000 | 0x100 | 0x10_0000,
            keeps_position: true,
            want: base_nt::file::Want::File,
            share: 3,
            mode: 0x20,
        };
        assert_eq!(owner.1.open(&name, open).err(), Some(Status::PIPE_NOT_AVAILABLE));
    }

    /// 有人来连、建管道的进程正好没了：来连的没拿全就没连上，托它等着的那边也不许听到「连上了」；拿全了就是连上了，由来连的去说。
    /// 这里照样子当那个进程，交到一半、交完了就断
    #[test]
    fn a_maker_that_dies_never_leaves_only_one_side_connected() {
        if !on_its_own("a_maker_that_dies_never_leaves_only_one_side_connected") {
            return;
        }
        let folder = crate::base_folder_from(|name| std::env::var_os(name)).unwrap();
        // 大过系统会给的进程号
        let path = socket_path(&folder, 999_999);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let maker = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let (_server, there) = lent(&Nobody::default(), &[65]);
        let handed = Handed { server: false, home: None, ..there.storage().pipe().unwrap().handed().unwrap() };
        for whole in [false, true] {
            let ((mut waits, line), (_mine, other)) = (pair(), pair());
            let opening = std::thread::spawn(|| pipe_open(999_999, &[65], 0));
            let (asked, _) = maker.accept().unwrap();
            assert_eq!(receive(&asked).unwrap().unwrap().0[0], PIPE_OPEN);
            let body = Body::default().number(0).pipe_end(&handed).number(1);
            send(&asked, &body.0, Some(other.as_fd())).unwrap();
            if whole {
                send(&asked, &[], Some(line.as_fd())).unwrap();
                // 在路上就关了的，macOS 有时把它的读关掉（见 PIPE_OPEN）：这里只看说没说，等它收到
                assert_eq!(receive(&asked).unwrap().unwrap().0, [TAKEN]);
            }
            drop((asked, line, other));
            let opened = opening.join().unwrap();
            assert_eq!(
                opened.map(|(handed, _)| handed),
                if whole { Ok(handed.clone()) } else { Err(Status::OBJECT_NAME_NOT_FOUND) }
            );
            let mut said = Vec::new();
            waits.read_to_end(&mut said).unwrap();
            let me = base_nt::process::id_from_mac(std::process::id());
            let came = (u64::from(me) << 32).to_le_bytes();
            assert_eq!(said, if whole { &came[..] } else { &[] });
        }
    }

    /// 同上，这边是那个进程：来连的拿到以前不说等到了，拿到了、或者半路没了（那也是连上了又走了）才说
    #[test]
    fn the_waiting_one_hears_only_after_the_client_has_its_end() {
        if !on_its_own("the_waiting_one_hears_only_after_the_client_has_its_end") {
            return;
        }
        let owner = listening();
        for taken in [true, false] {
            let (_server, there) = lent(&owner, &[65]);
            let home = there.storage().pipe().unwrap().handed().unwrap().home.unwrap();
            let ((said, waits), name) = (pipe_listen(home, &[65], false).unwrap(), [65]);
            assert_eq!(said, (Status::PENDING, 0));
            let line = connect(std::process::id()).unwrap();
            let body = Body::default().byte(PIPE_OPEN).number(0).number(77).text(&name);
            send(&line, &body.0, None).unwrap();
            let (body, fd) = receive(&line).unwrap().unwrap();
            let mut from = Fields(&body);
            assert_eq!(status_first(&mut from), Ok(()));
            assert!(from.pipe_end().is_some() && fd.is_some());
            assert_eq!(from.number(), Some(1), "跟着来几条等着的连接");
            assert!(receive(&line).unwrap().unwrap().1.is_some());
            std::thread::sleep(Duration::from_millis(20));
            waits.set_nonblocking(true).unwrap();
            assert_eq!(crate::pipes::told(&waits), None, "还没拿到就说了");
            waits.set_nonblocking(false).unwrap();
            if taken {
                send(&line, &[TAKEN], None).unwrap();
            } else {
                drop(line);
            }
            assert_eq!(crate::pipes::told(&waits), Some((Status::SUCCESS, 77)));
        }
    }

    /// 一条连接的两头
    fn pair() -> (UnixStream, UnixStream) {
        let (a, b) = UnixStream::pair().unwrap();
        for side in [&a, &b] {
            side.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        }
        (a, b)
    }

    /// 照样子发 `bytes`，跟着 `count` 个 `fd`（None 是连控制消息都没有）
    fn send_with(to: &UnixStream, bytes: &[u8], fd: RawFd, count: Option<usize>) {
        let mut room = Room([0; 3 + MOST_FDS]);
        let mut iov = libc::iovec { iov_base: bytes.as_ptr().cast_mut().cast(), iov_len: bytes.len() };
        // 安全：几个结构都是自己的；room 放得下 254 个
        let sent = unsafe {
            let mut message: libc::msghdr = std::mem::zeroed();
            message.msg_iov = &mut iov;
            message.msg_iovlen = 1;
            if let Some(count) = count {
                message.msg_control = room.0.as_mut_ptr().cast();
                message.msg_controllen = libc::CMSG_SPACE(4 * count as u32);
                let head = libc::CMSG_FIRSTHDR(&message);
                (*head).cmsg_level = libc::SOL_SOCKET;
                (*head).cmsg_type = libc::SCM_RIGHTS;
                (*head).cmsg_len = libc::CMSG_LEN(4 * count as u32);
                for i in 0..count {
                    libc::CMSG_DATA(head).cast::<i32>().add(i).write_unaligned(fd);
                }
            }
            libc::sendmsg(to.as_raw_fd(), &message, 0)
        };
        assert_eq!(sent, bytes.len() as isize, "{}", io::Error::last_os_error());
    }

    /// `line` 的另一头一份也没人拿着了：读到断开。还有人拿着的话两秒以后答没有
    fn all_closed(mut line: &UnixStream) -> bool {
        matches!(line.read(&mut [0; 1]), Ok(0))
    }

    /// 跟着消息来的 fd：一个的照收；一个都没带的是没有，不是 0 号；多了的、跟着内容来的是乱来，一个不漏全关掉
    #[test]
    fn every_fd_that_comes_with_a_message_is_kept_or_closed() {
        // 收到的 fd 会跟着进程里别的测试这时开的子进程走，关了也还有一份（6 遍里错 2 遍）：单独一个进程
        if !on_its_own("every_fd_that_comes_with_a_message_is_kept_or_closed") {
            return;
        }
        const FRAME: &[u8] = &[1, 0, 0, 0, 9];
        let (from, to) = pair();
        send_with(&to, FRAME, 0, None);
        assert!(matches!(receive(&from), Ok(Some((body, None))) if body == [9]));
        send_with(&to, FRAME, 0, Some(0));
        assert!(matches!(receive(&from), Ok(Some((body, None))) if body == [9]), "空的 SCM_RIGHTS");
        let (kept, theirs) = pair();
        send_with(&to, FRAME, theirs.as_raw_fd(), Some(1));
        drop(theirs);
        let Ok(Some((body, Some(fd)))) = receive(&from) else { panic!("一个的照收") };
        assert_eq!(body, [9]);
        let (mut fd, mut kept) = (UnixStream::from(fd), kept);
        fd.write_all(&[7]).unwrap();
        let mut one = [0];
        kept.read_exact(&mut one).unwrap();
        assert_eq!(one, [7]);
        drop(fd);
        assert!(all_closed(&kept));
        for count in [2, 12, MOST_FDS] {
            let ((from, to), (kept, theirs)) = (pair(), pair());
            send_with(&to, FRAME, theirs.as_raw_fd(), Some(count));
            drop(theirs);
            assert!(receive(&from).is_err(), "{count} 个");
            assert!(all_closed(&kept), "{count} 个都关了");
        }
        let ((from, to), (kept, theirs)) = (pair(), pair());
        send_with(&to, &FRAME[..4], 0, None);
        send_with(&to, &FRAME[4..], theirs.as_raw_fd(), Some(5));
        drop(theirs);
        assert!(receive(&from).is_err(), "跟着内容来的");
        assert!(all_closed(&kept));
    }
}

#[cfg(test)]
pub(crate) mod key_tests {
    use super::*;
    use base_nt::registry::{view::KEY_WOW64_64KEY, OpenKey, Registry, KEY_READ};

    /// dupkey.c：走复制句柄的打包、消息编解码和接收。两端在同一进程，不需要监听。
    pub(crate) fn transfer(source: Arc<OpenKey>, registry: &Registry) -> Result<Arc<OpenKey>, Status> {
        let object = Object::Key(source);
        let (carried, fd) = pack(&object, None)?;
        assert!(carried.has_fd());
        let bytes = Body::default().carried(&carried).0;
        let mut fields = Fields(&bytes);
        let carried = fields.carried().ok_or(Status::UNSUCCESSFUL)?;
        assert!(fields.0.is_empty());
        let fd = fd.map(|f| f.as_fd().try_clone_to_owned()).transpose().map_err(|_| Status::UNSUCCESSFUL)?;
        let (got, _) = unpack_in(carried, fd, None, KEY_READ, Some(registry))?;
        let Object::Key(copy) = got else { return Err(Status::OBJECT_TYPE_MISMATCH) };
        Ok(copy)
    }

    /// 文档「DuplicateHandle」和 dupkey.c：接过去以后读到后来写入的值，原来的 64 位视图不变。
    #[test]
    fn a_carried_key_uses_the_receivers_live_tree() -> Result<(), Status> {
        let registry = Registry::new("S-1");
        let path: Vec<_> = r"\Registry\User\S-1\Software".encode_utf16().collect();
        let key = registry.open(None, &path, 0)?;
        let source = Arc::new(OpenKey::new(key.clone(), KEY_WOW64_64KEY));
        // 真 Windows dupkey.c：关源句柄时仍等着，目标关了才响。
        let event = Arc::new(base_nt::Event::new(true, false));
        source.watch(None, base_nt::registry::REG_NOTIFY_CHANGE_NAME, false, event.clone())?;
        let copy = transfer(source, &registry)?;
        assert!(!event.is_set());
        assert!(copy.is_high());
        assert!(Arc::ptr_eq(copy.key(), &key));
        key.set_value(&[118], 4, &42u32.to_le_bytes())?;
        assert_eq!(copy.key().value(&[118])?, (4, 42u32.to_le_bytes().to_vec()));
        drop(copy);
        let until = Instant::now() + Duration::from_secs(1);
        while !event.is_set() && Instant::now() < until {
            std::thread::yield_now();
        }
        assert!(event.is_set());
        Ok(())
    }
}
