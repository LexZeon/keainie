// SPDX-License-Identifier: LGPL-2.1-or-later
//! 动一个名字：删、改名。
//!
//! 名字在哪由 [`super::names`] 认，动手是另一步，Mac 没有「这上面是这个文件才删、才改」的调用，中间谁都能把名字换成别的文件
//! （存盘的老办法：写一份新的，改名盖过去），照着路径动手，删掉、搬走的就是人家的新文件。真 Windows 上认和动是一步
//! （Server 2025：一边关、一边盖，各 3000 回，新文件一次没丢）。反过来，中间让文件没有名字也不行：进程这时没了（自己退、给人结束、
//! 断电），用户的文件就剩一个谁也不认识的名字；别的程序「没有就建」，建出来的空文件占了它的位置。真 Windows 上改名改到一半被结束
//! 600 回，每回都正好剩一个名字。所以：
//!
//! 1. **底座进程之间排队**（[`crate::shared::Shared::lock_names`]）：从认名字到动完，别的底座进程不动这两个文件夹里的名字。
//! 2. **改名一步做完，只动一次**（[`rename`]）：文件从头到尾都有名字，注定改不成的（跨盘、锁着、有东西的文件夹）Mac 自己答失败，
//!    什么都没动过。动完以后 `to`、`from` 上是谁的就留着谁的，哪怕改过去的不是自己的（认完到动手那几十微秒里 Mac 上别的程序换了
//!    一个上来）：再搬一次，搬走的说不定又是人家后来存的，`to` 上就空了。只管自己盖掉的：动手前先开着，盖错了放成「名字 (2)」
//!    （[`After`]）。原描述符在覆盖时写入且旧稿已没有名字的，也按此法留一份。搬过去了就答改成了，是谁都一样：`from` 已经空了，答没成，
//!    叫的人会当成什么都没动（带备份换文件，先把旧的改成备份名，没成就不换了，那个名字从此没有）。先换位（RENAME_SWAP）、核对过再删换下来的不行：
//!    换下来的在 `from` 上，那一刻进程没了，`from` 的名字上就是别人的旧内容，看不出来，下一次存盘拿它盖掉最后一份好的
//!    （随机时刻结束正在带备份存盘的进程，60 回里 20 回；真 Windows Server 2025 一回没有）。
//! 3. **删才先拿走，核对，再动**（[`take_away`]）：删了就回不来，要先改到空着的临时名上，看是自己的才删；
//!    刚拿走就发现拿错了，原样放回去，当名字已经没了。文件夹不用：Mac 只删得掉空的。
//!    中间还要改别的名字的（[`make_way`]），收尾前再认一次。临时名上后来换进来的文件不删也不搬。
//! 4. **核对看的是名字，不只是文件**（[`Live::same`]）：同一个文件的另一个硬链接名换上来的，也不是要动的那个。
//! 5. **刚开过的可以省查名，不能省掉动手时的核对**（[`Untold`]、[`Table::find_untold`]）。DeleteFile、MoveFileEx 里头
//!    那次打开没有把句柄交给程序。开的时候查过，没听到变化就先按原目录里的名字找。别的程序仍能在认完以后换进一份新稿，
//!    关时删和改名一样要认原件（Server 2025 的 SV/own_open_deleted_other_moved_in、own_on_close_link_over）。
//! 6. **一路上不许有符号链接**（[`super::nolinks`]）：给的、记着的都是真正的位置，动手以前路上给人换成了链接的 Mac 答 ELOOP，
//!    什么都没动过，从头认：自己的跟着文件找得到，要去的地方没了就是没了。
//! 7. **照开着的文件夹开的，动手也在那个文件夹里**（[`Untold::spot`]）：句柄说了是哪个文件夹，它这时给人改了名、和别的文件夹对换了，
//!    照记着的路径动就动到别人那里的同名文件头上。真 Windows（Server 2025，
//!    `tools/nt-answers/swap.c`）一次都没有错过。
//! 8. 中间要停一下的，**停的样子不能给人当真**：盘不会一步改成「还没有的名字」（FAT32、exFAT），占住新名字的是指着原文件的链接，
//!    谁来读，读到的都是要改过来的那份内容（[`move_to_new`]）。

use super::names::{Id, Live, Ready, Seen, Table};
use super::nolinks::{self, Metadata, Spot};
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// 一个打开还没让谁知道它开到了哪个文件（规矩 5），三样都要：
///
/// - 只要了 DELETE、SYNCHRONIZE：读不了内容，问不了大小和时间。DeleteFile、MoveFileEx 里头是这样开的，句柄不交给程序；
///   程序自己 CreateFile 开的总多给一样 FILE_READ_ATTRIBUTES，不算；
/// - 没问过它（[`Untold::asked`]）：文件号、名字、几个链接，没有权限也问得到；
/// - 刚开的（[`JUST_NOW`]）：直接叫 NtOpenFile 的程序也能这样开，开成了再告诉别人
#[derive(Debug)]
pub(super) struct Untold {
    opened: Option<Instant>,
    asked: AtomicBool,
    /// 照这个开着的文件夹开的（规矩 7）
    within: Option<OwnedFd>,
}

const JUST_NOW: Duration = Duration::from_micros(50);

impl Untold {
    /// 刚打开的，要了 `access`（换过的文件权限）；`None` 是现成的 fd，谁开的、谁知道都说不准
    pub(super) fn new(access: Option<u32>) -> Untold {
        let quiet = access.is_some_and(Self::quiet);
        Untold { opened: quiet.then(Instant::now), asked: AtomicBool::new(false), within: None }
    }

    /// 规矩 5：可能沿用刚登记名字的打开，需把原目录留到删时。
    pub(super) fn quiet(access: u32) -> bool {
        access & !(base_nt::file::DELETE | base_nt::file::SYNCHRONIZE) == 0
    }

    /// 照开着的文件夹 `within` 开的
    pub(super) fn within(self, within: Option<OwnedFd>) -> Untold {
        Untold { within, ..self }
    }

    /// 名字在 `path`、看到的是 `seen`，动手的时候怎么说它在哪：还在打开时那个文件夹里的，在那里面动
    pub(super) fn spot<'a>(&self, path: &'a Path, seen: &Seen) -> Spot<'a> {
        let there = self.within.as_ref().map(|folder| Spot { folder: folder.as_raw_fd(), path });
        there.filter(|there| there.folder_now().is_some_and(|now| seen.is_in(&now))).unwrap_or(path.into())
    }

    /// 问过它了
    pub(super) fn asked(&self) {
        self.asked.store(true, Ordering::Release);
    }

    /// 多给 `more`：慢的机器上 [`JUST_NOW`] 里一回也做不完
    #[cfg(test)]
    pub(super) fn given(self, more: Duration) -> Untold {
        Untold { opened: self.opened.map(|opened| opened + more), ..self }
    }

    #[cfg(test)]
    pub(super) fn was_asked(&self) -> bool {
        self.asked.load(Ordering::Acquire)
    }

    /// 动手前那一刻看：等过锁、耽搁了的就不算了
    pub(super) fn still(&self) -> bool {
        self.opened.is_some_and(|opened| opened.elapsed() < JUST_NOW) && !self.asked.load(Ordering::Acquire)
    }

    /// 改名时可省掉改完再查拼写，显式 POSIX 覆盖也不另开旧稿。照文件夹开的，已经不在那里面时不能省。
    fn blind(&self, at: Spot) -> bool {
        (self.within.is_none() || at.is_inside()) && self.still()
    }
}

/// 占着新名字的链接开头写这个：和「这个文件夹里」是一回事，平常没人这样写，认得出是底座占的（[`is_holding`]）
const HOLDING: &str = ".//.//./";

/// `path` 旁边一个候选名字（用时才知道有没有重名）：先在这里弄好，再改名盖过去；或者先搁到这里。`own`：搁的就是 `path` 上原来的那个，名字写在里头，
/// 半路断了的放得回去（[`put_back`]）；写不下的（一段最多 255 个字节，按最严的算）不写。别的内容不能写：放回去就成了那个名字的
pub(super) fn unused_beside(path: &Path, own: bool) -> io::Result<PathBuf> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    // 进程号会重新用，上一个用这个号的要是没收尾就死了，留下的是用户的文件，不能盖：再加上是什么时候起头的
    static SINCE: std::sync::OnceLock<u128> = std::sync::OnceLock::new();
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_micros());
    let since = SINCE.get_or_init(now);
    let (folder, called) = path.parent().zip(path.file_name()).ok_or(io::ErrorKind::PermissionDenied)?;
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = std::ffi::OsString::from(format!(".keainie-{}-{since:x}-{number}", std::process::id()));
    // 整条路径也有头（PATH_MAX，1024）
    let fits =
        name.len() + called.len() + 5 <= 255 && path.as_os_str().len() + name.len() + 6 < libc::PATH_MAX as usize;
    if own && fits {
        name.push("-");
        name.push(called);
    }
    name.push(".tmp");
    Ok(folder.join(name))
}

/// [`unused_beside`]，那里放的是底座自己正在建的（[`super::reparse`]），一样用户的东西都没有：半路断了的收掉就是（[`put_back`]）
pub(super) fn building(path: &Path) -> io::Result<PathBuf> {
    Ok(unused_beside(path, false)?.with_extension("link.tmp"))
}

/// [`building`] 的那个收掉：链接直接删，文件夹、文件只有空的才删（对换下来的在这里，正好又有人放了东西的留着）
pub(super) fn discard_built(at: Spot) -> bool {
    let Ok(own) = Metadata::direct(at) else { return false };
    if own.is_dir() {
        return nolinks::remove_folder(at).is_ok();
    }
    let blank = own.is_symlink() || own.is_file() && own.nlink() == 1 && own.0.st_size == 0;
    blank && nolinks::remove_file(at).is_ok()
}

/// [`unused_beside`] 起的名字里写着的
pub(super) struct Aside<'a> {
    name: &'a std::ffi::OsStr,
    /// 哪个进程起的，它头一回起名字是什么时候（1970 年以来的微秒）
    by: (libc::pid_t, u128),
    /// 原来叫什么；写不下没写的 None
    own: Option<&'a std::ffi::OsStr>,
    /// 是 [`building`] 起的
    built: bool,
}

/// Server 2025 的 NtQueryDirectoryFile/c63_exact、Window/watch_delete。不能因列目录
/// 改掉用户的文件名或吞掉通知。按 [`unused_beside`] 的 Rust Display、LowerHex 读，
/// 没有补零，进程号按 getpid(2) 为正，最后一段计数放得进 u64。
fn aside(name: &std::ffi::OsStr) -> Option<Aside<'_>> {
    let rest = name.as_bytes().strip_prefix(b".keainie-")?.strip_suffix(b".tmp")?;
    let mut parts = rest.splitn(4, |byte| *byte == b'-');
    let number = |part: &'_ [u8], digit: fn(&u8) -> bool| {
        if matches!(part, [] | [b'0', _, ..]) || !part.iter().all(digit) {
            return None;
        }
        std::str::from_utf8(part).ok().map(str::to_string)
    };
    let pid: libc::pid_t = number(parts.next()?, u8::is_ascii_digit)?.parse().ok()?;
    if pid == 0 {
        return None;
    }
    let since = number(parts.next()?, |byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))?;
    let by = (pid, u128::from_str_radix(&since, 16).ok()?);
    let count = parts.next()?;
    let own = parts.next().map(std::ffi::OsStr::from_bytes);
    // 正在建的不写原名，后面跟着的是 [`building`] 加的
    let building = count.strip_suffix(b".link").filter(|_| own.is_none());
    number(building.unwrap_or(count), u8::is_ascii_digit)?.parse::<u64>().ok()?;
    // Path::file_name 不会把点和双点写成原名。
    if own.is_some_and(|part| matches!(part.as_bytes(), b"" | b"." | b"..")) {
        return None;
    }
    Some(Aside { name, by, own, built: building.is_some() })
}

/// 是 [`unused_beside`] 起的名字。FAT32、exFAT 上带扩展属性的文件旁边还有一个 `._` 开头的，跟着它改名
pub(super) fn temporary(name: &std::ffi::OsStr) -> Option<Aside<'_>> {
    let bytes = name.as_bytes();
    if bytes.first() != Some(&b'.') {
        return None;
    }
    let Some(main) = bytes.strip_prefix(b"._") else { return aside(name) };
    let original = aside(std::ffi::OsStr::from_bytes(main))?;
    // 伴随项沿用同一次操作的进程号和时间，不拿正件的名字放回。
    Some(Aside { name, by: original.by, own: None, built: false })
}

pub(crate) fn is_aside(name: &std::ffi::OsStr) -> bool {
    temporary(name).is_some()
}

/// 搁着的（[`is_aside`]）原来叫什么；写不下没写的、`._` 的答 None
pub(crate) fn own_name_of(aside_name: &std::ffi::OsStr) -> Option<&std::ffi::OsStr> {
    temporary(aside_name)?.own
}

/// 起名字的进程不在了：没有这个号，或者号给重新用了，现在这个是在它起名字以后才开的（关机重开以后，号常常是哪个一直开着的系统进程的）。
/// `sysctl` 的 KERN_PROC_PID 谁的进程都答，没有的一个字节不答；答的 kinfo_proc 开头是进程几时开的，一个 timeval（`sys/proc.h`）
fn is_over((pid, since): (libc::pid_t, u128)) -> bool {
    // 比 kinfo_proc（本机 648 个字节）大
    let mut answer = [0i64; 256];
    let mut size = size_of_val(&answer);
    let mut name = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    // 安全：四个数的名字，答案写在自己的地方里，不超过给的大小
    let done =
        unsafe { libc::sysctl(name.as_mut_ptr(), 4, answer.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
    // 问不出来的当还在：说不准的不碰
    if done != 0 {
        return false;
    }
    // 微秒那一格只有 32 位
    let opened = answer[0] as u128 * 1_000_000 + (answer[1] & 0xFFFF_FFFF) as u128;
    size == 0 || opened > since
}

/// 文件夹 `folder` 里搁着的 `name`（[`is_aside`]）怎么办
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Leftover {
    /// 有人正在动它，马上就好：当没看见
    Busy,
    /// 搁它的进程断在了半路上：放回原来的名字了，要重新列
    Back,
    /// 同上，放不回去：原来的名字上又有了别的，或者不知道原来叫什么。照样给人看见，不动它
    Stays,
}

/// 收拾半路断了留下的：搁它的进程不在了、原来的名字又空着，就改回去（删到一半的，等于没删）
/// Server 2025 的 Swap/list、规矩 7 和 Apple renameatx_np(2)：两头都用列目录的句柄。
pub(super) fn put_back(folder: BorrowedFd<'_>, aside: Aside<'_>) -> Leftover {
    if !is_over(aside.by) {
        return Leftover::Busy;
    }
    // 占着名字的链接（[`is_holding`]），收到一半路断了：后面没有文件
    let at = Spot { folder: folder.as_raw_fd(), path: aside.name.as_ref() };
    if aside.built {
        return if discard_built(at) { Leftover::Back } else { Leftover::Stays };
    }
    if let Ok(link) = nolinks::read_link(at) {
        if holds_a_name(&link) {
            #[cfg(test)]
            tests::step_in("认出旧占位");
            // 换件或没删成，留在原处；不能再拿它当旧稿改名。
            return if remove_holding(at, &link) { Leftover::Back } else { Leftover::Stays };
        }
    }
    // `._` 的跟着文件走，不单独动
    match aside.own.map(|own| move_to_new(at, at.beside(own.as_ref()))) {
        Some(Ok(())) => Leftover::Back,
        _ => Leftover::Stays,
    }
}

/// 原来叫 `from`、拿走了搁着叫 `at` 的，都在 `folder` 里。文件夹一直开着：路给人挪断了，核对、放回去、删掉照样做得完
#[must_use]
struct Away {
    folder: OwnedFd,
    at: PathBuf,
    from: PathBuf,
}

/// 把 `from` 上的拿走，核对是 `mine`；不是的放回去，答 None。`from` 上没有的是 ENOENT
fn take_away<'a>(from: impl Into<Spot<'a>>, mine: &dyn Fn(Spot) -> bool) -> io::Result<Option<Away>> {
    let from = from.into();
    let at = unused_beside(from.path, true)?;
    take_away_as(from, at, mine)
}

/// Apple renameatx_np(2)：临时名只是候选。和放回原处一样，重名不能盖，换号仍用原目录。
fn take_away_as(from: Spot, at: PathBuf, mine: &dyn Fn(Spot) -> bool) -> io::Result<Option<Away>> {
    let mut away = Away::prepare(from, at)?;
    Ok(away.take(mine)?.then_some(away))
}

impl Away {
    fn prepare(from: Spot, at: PathBuf) -> io::Result<Self> {
        let (folder, name) = nolinks::inside(from, true)?;
        let name = std::ffi::OsString::from_vec(name.into_bytes());
        Ok(Self { folder, at: at.file_name().unwrap_or_default().into(), from: name.into() })
    }

    // 临时名能带上原名才试长名。已用短名的撞名也只换号，不再加长。
    fn has_original(&self) -> bool {
        own_name_of(self.at.as_os_str()).is_some()
    }

    /// Apple renameatx_np(2)。只有移开前的错误才向外报，拿错后即使放不回也不能再动原名。
    fn take(&mut self, mine: &dyn Fn(Spot) -> bool) -> io::Result<bool> {
        let mut retries = 7;
        loop {
            #[cfg(test)]
            delete_room::attempt(Some(&self.at))?;
            match self.move_between(&self.from, &self.at) {
                Ok(()) => break,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && retries > 0 => {
                    retries -= 1;
                    self.at = unused_beside(&self.from, self.has_original())?;
                }
                Err(error) => return Err(error),
            }
        }
        #[cfg(test)]
        tests::step_in("藏起来以后");
        if mine(self.here(&self.at)) {
            return Ok(true);
        }
        self.back();
        Ok(false)
    }

    fn here<'a>(&self, name: &'a Path) -> Spot<'a> {
        Spot { folder: self.folder.as_raw_fd(), path: name }
    }

    /// 在同一目录里把 `from` 改叫 `name`，已经有了的是 EEXIST。FAT32、exFAT 不会一步做完（[`move_to_new`]）：先看没有再改，中间几微秒拦不住
    fn move_between(&self, from: &Path, name: &Path) -> io::Result<()> {
        let (at, to) = (self.here(from), self.here(name));
        match exclusive(at, to) {
            Err(error) if unsupported(&error) => {
                vacant(Metadata::direct(to))?;
                nolinks::rename(at, to, 0)?;
                #[cfg(test)]
                unheld_tests::renamed(to);
                Ok(())
            }
            done => done,
        }
    }

    /// 放回原处。原处已经又有了别的，不盖，内容也不能藏在怪名字上：照平常重名的样子叫「名字 (2)」
    fn back(&self) {
        let Err(error) = self.move_between(&self.at, &self.from) else { return };
        let there = if error.raw_os_error() == Some(libc::EEXIST) {
            keep_beside(self.here(&self.from), Saved::Aside(self)).ok()
        } else {
            None
        };
        if crate::verbose() {
            let there = there.as_deref().unwrap_or(&self.at);
            eprintln!("放不回去（{error}），留在 {}：{}", there.display(), self.from.display());
        }
    }

    /// 删掉；删不掉的放回去
    fn remove(&self) -> io::Result<()> {
        nolinks::remove_file(self.here(&self.at)).inspect_err(|_| self.back())
    }
}

enum Saved<'a> {
    Aside(&'a Away),
    Covered(&'a std::fs::File),
    Copied(&'a rescue::Draft<'a>),
}

/// 规矩 2、3。按 man 2 rename、clonefile，APFS 上用 RENAME_EXCL 或克隆，重名才换号。常用的号都占了，
/// 换一组大号，免得在名字锁里一直试。只有盘说太长才缩短（有的盘放得下超过 255 字节的中文名）。
fn keep_beside(to: Spot, saved: Saved) -> io::Result<PathBuf> {
    let mut short = false;
    for n in numbers() {
        loop {
            let path = numbered(to.path, n, short);
            let done = match saved {
                Saved::Aside(away) => away.move_between(&away.at, &path),
                Saved::Covered(file) => clone_beside(file, to.beside(&path)),
                Saved::Copied(draft) => draft.publish(to.beside(&path)),
            };
            let Err(error) = done else { return Ok(path) };
            match error.raw_os_error() {
                Some(libc::EEXIST) => break,
                Some(libc::ENAMETOOLONG) if !short => short = true,
                _ => return Err(error),
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn clone_beside(file: &std::fs::File, to: Spot) -> io::Result<()> {
    #[cfg(test)]
    if let Some(code) = draft::CLONE_ERROR.get() {
        return Err(io::Error::from_raw_os_error(code));
    }
    nolinks::clone_of(file.as_raw_fd(), to)
}

fn numbers() -> impl Iterator<Item = u64> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let more = (0..8).map(|_| (u64::from(std::process::id()) << 32) | NEXT.fetch_add(1, Ordering::Relaxed));
    (2..=100).chain(more)
}

/// `report.txt` 的第 `n` 份叫 `report (n).txt`。同 unused_beside，短名按一段 255 字节算。
/// 先保留完整扩展名，连第一个字都放不下时才舍掉扩展名，不能截成另一种文件类型。
fn numbered(path: &Path, n: u64, short: bool) -> PathBuf {
    const LIMIT: usize = 255;
    let stem = path.file_stem().unwrap_or_default();
    let mut suffix = std::ffi::OsString::from(format!(" ({n})"));
    if let Some(kind) = path.extension() {
        if !short
            || suffix.len() + 1 + kind.len() + stem.to_string_lossy().chars().next().map_or(0, char::len_utf8) <= LIMIT
        {
            suffix.push(".");
            suffix.push(kind);
        }
    }
    let mut name = if short {
        let text = stem.to_string_lossy();
        std::ffi::OsString::from(&text[..text.floor_char_boundary(LIMIT - suffix.len())])
    } else {
        stem.to_os_string()
    };
    name.push(suffix);
    path.with_file_name(name)
}

/// 那条路上没有它了：没有这个名字，或者路上换成了链接（规矩 6）
fn is_gone(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ELOOP))
}

/// 看了一眼名字（`seen`），是不是空着：说「没有」的才是。有东西的是 EEXIST；没看成的（没有权限、盘读不出）不知道有没有，
/// 照原样报错，不能当成空着就改名盖过去
fn vacant(seen: io::Result<Metadata>) -> io::Result<()> {
    match seen {
        Ok(_) => Err(io::Error::from_raw_os_error(libc::EEXIST)),
        // 路上换成了链接的（ELOOP）也是没看成
        Err(error) if error.raw_os_error() == Some(libc::ENOENT) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Server 2025 Swap/a_thread/delete、SV/own_open_deleted_other_moved_in，Apple renameatx_np(2)、unlinkat(2)。
/// 移开原名多占目录项，盘满时删东西腾空间正好碰上。先试不带原名的短名，仍然盘满才就地删。
/// 始终留着第一次移开用的目录，在里面重认。名字太长只许换短名，其他错误不能当成盘满。
fn remove_file<'a>(at: impl Into<Spot<'a>>, mine: &dyn Fn(Spot) -> bool) -> io::Result<Option<()>> {
    let at = at.into();
    let mut away = Away::prepare(at, unused_beside(at.path, true)?)?;
    loop {
        let error = match away.take(mine) {
            Ok(true) => return away.remove().map(Some),
            Ok(false) => return Ok(None),
            Err(error) => error,
        };
        let shorten = away.has_original();
        match error.raw_os_error() {
            Some(libc::ENOSPC | libc::EDQUOT) => {}
            Some(libc::ENAMETOOLONG) if shorten => {}
            _ => return Err(error),
        }
        let original = away.here(&away.from);
        if !mine(original) {
            return Ok(None);
        }
        if !shorten {
            #[cfg(test)]
            delete_room::attempt(None)?;
            return nolinks::remove_file(original).map(Some);
        }
        away.at = unused_beside(&away.from, false)?;
    }
}

/// 规矩 3。收回多建的硬链接或占位链接不为腾空间，移不开就保留，绝不就地删。
fn discard<'a>(at: impl Into<Spot<'a>>, mine: &dyn Fn(Spot) -> bool) -> bool {
    matches!(take_away(at, mine), Ok(Some(away)) if away.remove().is_ok())
}

/// ADR 0334、0353、Apple kqueue(2)、renameatx_np(2)、unlinkat(2)。输出残稿和拖入稿核对后仍可能另存。
/// 移开前就听原件，改名本身会改 ctime，移开后另比身份、权限和链接数，写入由原句柄核对。
/// 移不开就留稿，拿错或改过就放回，原名又被占用时按规矩 3 另存。FAT32、exFAT 和删文件一样先看没有再移。
pub(super) fn discard_temporary(at: Spot, old: Metadata, sum: Option<u64>) -> io::Result<()> {
    let Some(mut watch) = Writes::for_cleanup(at, old, sum)? else { return Ok(()) };
    let away = Away::prepare(at, unused_beside(at.path, true)?)?;
    #[cfg(test)]
    {
        super::remains::late::output::prepare(at.path)?;
        super::remains::late::step(false)?;
    }
    let moved = away.here(&away.at);
    match exclusive(at, moved) {
        // 这种盘上改名自己就报一次 NOTE_ATTRIB，空稿的文件号也跟着变（FAT32、exFAT，本机量过）
        Err(error) if unsupported(&error) => {
            away.move_between(&away.from, &away.at)?;
            watch.expect_attributes();
        }
        done => done?,
    }
    #[cfg(test)]
    super::remains::late::step(true)?;
    // Apple fstatat(2)。比完正文再认临时名，避免把读正文的时间也算进认名后到删除前的空当。
    if watch.quiet()
        && Metadata::direct(moved).is_ok_and(|m| {
            held_open(&watch.file).is_some_and(|own| m.file() == own.file())
                && m.nlink() == 1
                && m.mode() == old.mode()
                && m.0.st_uid == old.0.st_uid
        })
    {
        away.remove()
    } else {
        away.back();
        Ok(())
    }
}

/// Apple openat(2)、fstatat(2)：替换链接用的是独占新建的空文件。有人写过或另添了名字，
/// 即使文件号没变也不能交出去。否则清空或接下来的写入会同时改掉另一份。
pub(super) fn still_blank(at: Spot, id: Id) -> bool {
    Metadata::direct(at).is_ok_and(|m| m.file() == id && m.is_file() && m.nlink() == 1 && m.0.st_size == 0)
}

/// 规矩 3。失败时只收掉原来的空文件，拿走后再核对一次。这里不必为腾空间就地删。
pub(super) fn discard_blank(at: Spot, id: Id) {
    if still_blank(at, id) {
        discard(at, &|there| still_blank(there, id));
    }
}

/// [`remove_file`]，删的是文件夹。就地删：搬开一下，里面的文件那一刻都找不到了；核对完才换上来的是别人的空文件夹，也没有内容可丢
fn remove_folder<'a>(at: impl Into<Spot<'a>>, mine: &dyn Fn(Spot) -> bool) -> io::Result<Option<()>> {
    let at = at.into();
    if !mine(at) {
        return Ok(None);
    }
    nolinks::remove_folder(at).map(Some)
}

#[cfg(test)]
mod close_name;
#[cfg(test)]
mod delete_room;

/// 删掉账上 `(id, at)` 那个名字，`fd` 是它开着的一个，`untold` 是这个打开的（规矩 5；用不上的 None）。名字没了的、认不准的、文件夹里有东西的什么都不删
pub(super) fn remove(table: &mut Table, who: (Id, usize, RawFd), untold: Option<&Untold>) {
    // Server 2025 Swap/delete、Apple unlinkat(2)。目录换掉不会通知里面的文件。
    // 没留住原目录（例如复制描述符失败），不能凭刚登记的路径直接删，按普通删除重认。
    let untold = untold.filter(|opening| opening.within.is_some());
    // 正要动手时给别人改了名的，从头认
    for round in 0..16 {
        let first = untold.filter(|_| round == 0);
        let Some(Ready { path, seen, others, _lock }) = table.ready(who, None, first) else { return };
        let Some(live) = table.live(who.0, who.2) else { return };
        let mine = |there: Spot| live.same_age(there, &seen);
        let at = untold.map_or((&path).into(), |untold| untold.spot(&path, &seen));
        #[cfg(test)]
        close_name::change(false);
        let done = if live.is_folder() {
            remove_folder(at, &mine)
        } else if first.is_some() && !mine(at) {
            // SV/own_open_deleted_other_moved_in。第一轮可能沿用打开时的名字。
            // 已经换了的连临时名也不搬，放开这轮的目录锁再从原句柄找。
            Ok(None)
        } else {
            // Apple renameatx_np(2)、unlinkat(2)。查过之后仍能换件，移开后也要认。
            #[cfg(test)]
            close_name::change(true);
            remove_file(at, &mine)
        };
        table.resettle(who.0, others, None);
        match done {
            Ok(None) => {}
            Err(error) if is_gone(&error) => {}
            _ => return,
        }
    }
}

/// 不在账上的（管道文件这些）：`path` 上还是 `live` 就删掉，不是的不动
pub(super) fn remove_alone(path: &Path, live: &Live) {
    let _ = remove_file(path, &|there| live.holds(there));
}

fn unsupported(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::ENOTSUP)
}

/// `path` 最后一段在盘上真正怎么写，和给的一样或者只差大小写才答（`man getattrlist` 的 ATTR_CMN_NAME，量过）
pub(crate) fn spelled(path: &Path) -> Option<std::ffi::OsString> {
    spelled_at(path.into())
}

fn spelled_at(there: Spot) -> Option<std::ffi::OsString> {
    let c = there.c().ok()?;
    let given = there.path.file_name()?;
    // 整段的长度、名字在哪（从这一格算起）、多长，后面是名字，以 0 结尾；一个名字最多 255 个字，一个字最多 3 个字节
    let mut answer = [0u8; 12 + 256 * 3];
    // 安全：路径以 0 结尾，答案写在自己的地方里，不超过给的大小
    let done = unsafe {
        let mut list: libc::attrlist = std::mem::zeroed();
        list.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        list.commonattr = libc::ATTR_CMN_NAME;
        let (at, size) = (answer.as_mut_ptr().cast(), answer.len());
        libc::getattrlistat(there.folder, c.as_ptr(), (&raw mut list).cast(), at, size, libc::FSOPT_NOFOLLOW_ANY.into())
    };
    let from = 4 + i32::from_ne_bytes([answer[4], answer[5], answer[6], answer[7]]) as usize;
    let name = answer.get(from..).unwrap_or_default().split(|&byte| byte == 0).next().unwrap_or_default();
    let name = std::ffi::OsStr::from_bytes(name);
    let same = || super::same_name(name.to_str()?, given.to_str()?).then_some(());
    (done == 0 && (name == given || same().is_some())).then(|| name.to_os_string())
}

/// `to` 的大小写照给的写：盖上去的 Mac 留着原来那个名字的写法，真 Windows 照新写的（Server 2025，`tools/nt-answers/two-files/posix.c` 的 case_*）。
/// 改不成的还是同一个名字，不算错
pub(super) fn spell<'a>(to: impl Into<Spot<'a>>) {
    let to = to.into();
    if let Some(name) = spelled_at(to).filter(|name| Some(name.as_os_str()) != to.path.file_name()) {
        let _ = nolinks::rename(to.beside(&to.path.with_file_name(name)), to, 0);
    }
}

/// Rename/readonly_1、link2_ex_readonly_target（ADR 0256）：只读目标要另给标志才能盖。
/// 旧文件还有硬链接，光看开着的那份还有名字，不知道要盖的那个名字上是不是已经换成了新稿。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    file: Id,
    changed: (i64, i64),
    pub(super) read_only: bool,
}

impl Target {
    pub(super) fn of(metadata: Metadata) -> Target {
        Target {
            file: metadata.file(),
            changed: (metadata.0.st_ctime, metadata.0.st_ctime_nsec),
            read_only: metadata.mode() & 0o222 == 0,
        }
    }

    /// Server 2025 的 SV/that_open_name_covered、other_open_name_covered：同号的两个名字
    /// 只有开着的那一个不能盖。Apple stat(2) 的状态变动时间在 APFS 改名时也变（见 cover_check），
    /// 能发现查占用时末段换走又换回、查完后两个硬链接名对调。时间没变不证明没换过。
    pub(super) fn unchanged(self, to: Spot) -> io::Result<bool> {
        self.current(to).map(|now| now.is_some())
    }

    fn current(self, to: Spot) -> io::Result<Option<Metadata>> {
        match Metadata::direct(to) {
            Ok(now) => Ok((Self::of(now) == self).then_some(now)),
            Err(error) if is_gone(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// 照 Mac 的 fstatat 再看一次末段自己，沿用开着的父目录。换了文件、状态变动时间或只读位变了，
    /// 让上层重查共享、只读和替换标志。再看和改名之间仍有空当（B141⑭）。
    fn replace(self, from: Spot, to: Spot) -> io::Result<Option<()>> {
        #[cfg(test)]
        super::tests::change_before_replace(to.path)?;
        if !self.unchanged(to)? {
            return Ok(None);
        }
        cover(from, to)?;
        Ok(Some(()))
    }
}

// Apple renameatx_np(2)。普通覆盖、硬链接和输出稿都只交付一次（规矩 2）。
fn cover(from: Spot, to: Spot) -> io::Result<()> {
    #[cfg(test)]
    parent_tests::move_after_check()?;
    #[cfg(test)]
    aside_writes::step("覆盖前");
    #[cfg(test)]
    draft::exchange(from, true)?;
    nolinks::rename(from, to, 0)?;
    #[cfg(test)]
    draft::exchange(to, false)?;
    #[cfg(test)]
    aside_writes::reading::delivered();
    #[cfg(test)]
    aside_writes::step("覆盖后");
    Ok(())
}

#[cfg(test)]
mod draft;
#[cfg(test)]
pub(super) use draft::mapped;

/// 改名改到什么上面
#[derive(Debug, Clone, Copy)]
pub(super) enum Onto {
    /// 还没有的名字，已经有了的不盖
    New,
    /// 就是它自己那一项，只改大小写
    Itself,
    /// 盖掉看过的这个文件
    File(Target),
    /// 盖掉看过的这个空文件夹：有东西的 Mac 自己不让（ENOTEMPTY）
    Folder(Target),
}

/// 改名的是谁
pub(super) struct Mover<'a> {
    pub live: &'a Live,
    /// 认名字时看到的那一项
    pub seen: &'a Seen,
    pub untold: &'a Untold,
    /// 从认名字起 Mac 说没说过它给改了名（NOTE_RENAME）；没盯着的不知道，答 None
    pub moved: &'a mut dyn FnMut() -> Option<bool>,
}

/// 真机 Swap/rename_across、Apple openat。目标已在开着的目录里，源也得固定在认过的目录里。
/// 有现成句柄先借用，否则另开。返回的目录要留到改名结束。
pub(super) fn checked_source<'a>(
    live: &Live,
    seen: &Seen,
    mut from: Spot<'a>,
    to: Spot,
) -> Option<(Spot<'a>, Option<OwnedFd>)> {
    if !from.is_inside() {
        if !to.folder_now().is_some_and(|now| seen.is_in(&now)) {
            let parent = live.parent(from.path, Some(seen))?;
            from.folder = parent.as_raw_fd();
            return Some((from, Some(parent)));
        }
        from.folder = to.folder;
    }
    live.same(from, seen).then_some((from, None))
}

/// Apple openat(2)。只开父目录，沿途不跟链接。路已经断了就交回上层重认，其他错误照实报。
fn cover_parent(at: Spot) -> io::Result<Option<OwnedFd>> {
    let folder = at.path.parent().ok_or(io::ErrorKind::PermissionDenied)?;
    match nolinks::folder_at(libc::AT_FDCWD, folder, true) {
        Err(error) if is_gone(&error) => Ok(None),
        done => done.map(Some),
    }
}

/// 把 `from`（账上 `who` 的名字）改成 `to`，只动一次（规矩 2）。动手前看到 `from` 上不是它了的、`to` 又变了样的答 None，要从头认
pub(super) fn rename<'a, 'b>(
    who: Mover,
    from: impl Into<Spot<'a>>,
    to: impl Into<Spot<'b>>,
    onto: Onto,
) -> io::Result<Option<()>> {
    let mut after = After::default();
    let to = to.into();
    let done = rename_and_keep_parent(who, from.into(), to, onto, false, None, &mut after)?;
    after.finish(to);
    Ok(done)
}

/// Server 2025 的 Swap/rename_across、link_then_rename。改名后登记新名字也得用刚才的目录，
/// 否则旧路径上的新目录会让账上丢掉这一个硬链接的凭据。借来的目录由调用方保管。
pub(super) fn rename_and_keep_parent(
    who: Mover,
    mut from: Spot,
    mut to: Spot,
    onto: Onto,
    posix: bool,
    destination: Option<Id>,
    after: &mut After,
) -> io::Result<Option<()>> {
    let parent = &mut after.parent;
    // Server 2025 的 Swap/rename_across、rename_case_only、rename_exists，Apple openat(2)、
    // renameatx_np(2)。空名也要认准两头。连用 RENAME_EXCL 也可能从同名目录搬错稿，
    // 不支持独占的盘更可能在查完空名后盖掉别人的稿子。只改大小写也在这里固定目录。
    #[cfg(test)]
    source_tests::change(false)?;
    let new = matches!(onto, Onto::New | Onto::Itself);
    let _new_source;
    if new && !to.is_inside() {
        let dest = nolinks::inside(to, true)?.0;
        to.folder = dest.as_raw_fd();
        // 对上层拿名字锁时认的目录。新目录里同样没有这个名字，光看末段认不出来。
        if destination.is_some_and(|id| to.folder_now().is_none_or(|dir| dir.file() != id)) {
            return Ok(None);
        }
        let Some(checked) = checked_source(who.live, who.seen, from, to) else { return Ok(None) };
        (from, _new_source) = checked;
        *parent = Some(dest);
    }
    // 改成它自己：没有要动的，别惊动盯着它的。记着的写法是别人开的时候给的，盘上的大小写可能不一样。
    // 要去的是照开着的文件夹说的，路径一样还不算，得真是那个文件夹
    let here = |to: Spot| !to.is_inside() || to.folder_now().is_some_and(|now| who.seen.is_in(&now));
    if from.path == to.path && here(to) {
        let mine = who.live.same(from, who.seen);
        if mine {
            spell(to);
        }
        return Ok(mine.then_some(()));
    }
    // Server 2025 的 Rename/then_rename_old、then_c，ADR 0375。固定父目录后还会
    // 读取源属性、给目标目录打记号。RENAME_EXCL 只保目标空着，源可能已换成了另一份。
    // 对不上就让上层从原句柄重找，不能把后来占住原名的文件或目录搬走。
    if new && !who.live.same_age(from, who.seen) {
        return Ok(None);
    }
    let blind = who.untold.blind(from);
    let mut under = None;
    let source;
    #[cfg(test)]
    if new {
        new_parent::shift(false)?;
    }
    let done = match onto {
        Onto::New => match try_new_name(from, to, Some((who.live, who.seen))) {
            Ok(None) => return Ok(None),
            done => done.map(|_| ()),
        },
        // 同一项，谁也盖不着；不会 RENAME_EXCL 的盘照平常改
        Onto::Itself => match exclusive(from, to) {
            Err(error) if unsupported(&error) => {
                #[cfg(test)]
                source_tests::change(true)?;
                if !who.live.same_age(from, who.seen) {
                    return Ok(None);
                }
                nolinks::rename(from, to, 0)
            }
            done => done,
        },
        // 文件夹盖文件，Mac 不肯一步做完（ENOTDIR）；真 Windows 盖得过去（Server 2025）
        Onto::File(old) if who.live.folder => {
            return make_way(who, from, to, to, Displaced::File(old), parent);
        }
        Onto::File(old) | Onto::Folder(old) => {
            // Server 2025 的 Swap/rename_across、Rename/folder_over_open_folder_3，
            // Apple openat(2)、fstatat(2)、renameatx_np(2)。核对完再按整路径改名，
            // 父目录一换就会盖掉另一份同名文件。刚开即改、不能克隆的卷和目录覆盖也一样。
            // 两头都是整路径且在同一目录，只开一次，以免前后开到两个目录。
            let together = !from.is_inside() && !to.is_inside() && from.path.parent() == to.path.parent();
            if !from.is_inside() {
                let Some(opened) = cover_parent(from)? else { return Ok(None) };
                source = opened;
                from.folder = source.as_raw_fd();
                if together {
                    to.folder = from.folder;
                    *parent = Some(source);
                }
            }
            let folder = matches!(onto, Onto::Folder(_));
            // SV/writing_7_posix。明说 POSIX 的允许旧句柄写到没有名字的文件，
            // 只保留规矩 2 原有的盖错补救。普通覆盖另听未登记的 Mac 写者。
            if !folder && who.live.is_steady() && (!blind || !posix) {
                under = match Writes::covered(to, !posix, blind.then_some(who.live.source_fd())) {
                    Err(e) if is_gone(&e) => return Ok(None),
                    other => other?,
                };
                if under.as_ref().is_some_and(|held| !held.matches(old)) {
                    return Ok(None);
                }
            }
            if !who.live.same(from, who.seen) {
                return Ok(None);
            }
            #[cfg(test)]
            tests::step_in("动手以前");
            if !to.is_inside() {
                let Some(dest) = cover_parent(to)? else { return Ok(None) };
                to.folder = dest.as_raw_fd();
                *parent = Some(dest);
            }
            match old.replace(from, to) {
                Ok(None) => return Ok(None),
                done => done.map(|_| ()),
            }
        }
    };
    if let Err(error) = done {
        // 没有的是 `from`，或者要盖掉的刚没了；不是要放进去的文件夹
        let over = matches!(onto, Onto::File(_) | Onto::Folder(_));
        let gone = |at: Spot| Metadata::direct(at).is_err();
        let folder = || to.folder_now().is_some_and(|there| there.is_dir());
        let again = is_gone(&error) && (gone(from) || over && gone(to) && folder());
        // 说已经有了，再看却没有，或者只是占着名字没收掉的：找的那一眼文件夹正好给人挪开了
        let held = || nolinks::read_link(to).is_ok_and(|link| holds_a_name(&link));
        let empty = error.raw_os_error() == Some(libc::EEXIST) && (gone(to) || held());
        return if again || empty { Ok(None) } else { Err(error) };
    }
    #[cfg(test)]
    tests::step_in("动完手");
    let spelled = match onto {
        Onto::New | Onto::Itself => return Ok(Some(())),
        Onto::File(_) if !blind => who.live.spelled(to),
        _ => Some(false),
    };
    if spelled == Some(false) {
        spell(to);
    }
    // 规矩 2。自己的没动过是盖错了。即便改过去的正是自己的，也可能有人刚写了旧稿。
    // 两种情况同时发生只留一次。刚打开就改名的也可能碰到另一位写者。
    if let Some(held) = under {
        if spelled.is_none() && (who.moved)() == Some(false) {
            after.keep(held.file, to);
        } else {
            held.keep_if_needed(to, after);
        }
    }
    Ok(Some(()))
}

/// 开着的 `file` 现在的样子
fn held_open(file: &std::fs::File) -> Option<Metadata> {
    super::names::stat(file.as_raw_fd()).map(Metadata)
}

mod rescue;

/// ADR 0371、Apple clonefile(2)。明确要留的当场克隆。还要比正文或卷不支持克隆时，
/// 把原件和目录留给外层，先登记改名、放开名字和共享锁。已经交付的正名不再动。
#[derive(Default)]
pub(super) struct After {
    pub parent: Option<OwnedFd>,
    copy: Option<Pending>,
}

enum Pending {
    Compare(Writes),
    Rescue(std::fs::File),
}

impl After {
    fn keep(&mut self, under: std::fs::File, to: Spot) {
        self.copy = Self::try_clone(under, to).map(Pending::Rescue);
    }

    // 只有卷答不支持才改用抄正文。其余错误不能另换办法交付。
    fn try_clone(under: std::fs::File, to: Spot) -> Option<std::fs::File> {
        if to.is_inside() {
            match keep_beside(to, Saved::Covered(&under)) {
                Ok(_) => return None,
                Err(e) if unsupported(&e) => return Some(under),
                Err(_) => {}
            }
        }
        if crate::verbose() {
            eprintln!("盖错了又留不住：{}", to.path.display());
        }
        None
    }

    pub(super) fn finish(self, mut to: Spot) {
        let Some(pending) = self.copy else { return };
        if let Some(parent) = &self.parent {
            to.folder = parent.as_raw_fd();
        }
        let file = match pending {
            Pending::Rescue(file) => file,
            Pending::Compare(held) => {
                if held.quiet() {
                    return;
                }
                let Some(file) = Self::try_clone(held.file, to) else { return };
                file
            }
        };
        if let Err(e) = rescue::save(&file, to) {
            if crate::verbose() {
                eprintln!("留副本没有做完（{e}）：{}", to.path.display());
            }
        }
    }
}

/// `live` 开的那个名字 `from` 改成同一个文件的另一个名字 `there`（写成 `to`）：原来的没了，剩下 `to`。答法同 [`rename`]，
/// `other` 是看 `there` 时的那一项。
///
/// 那个名字可能是别的进程设了删除、等着关的，光删掉 `from`，它一关文件就没了。所以不留它：把 `there` 拿走，
/// `from` 改过去，再删拿走的，谁对 `there` 设的删除都落不到剩下的头上。`from` 到改过去为止一直在，进程断在哪一步文件都有
/// 程序认得的名字，两样都核对过才删。Mac 的 rename 碰到同一个文件的两个名字什么都不做（`man 2 rename`），换位（RENAME_SWAP）
/// 也答成功、什么都不换（本机量过），不能一步盖过去
pub(super) fn take_place_of<'a, 'b, 'c>(
    who: Mover,
    from: impl Into<Spot<'a>>,
    (there, other): (impl Into<Spot<'b>>, &Seen),
    to: impl Into<Spot<'c>>,
    parent: &mut Option<OwnedFd>,
) -> io::Result<Option<()>> {
    make_way(who, from.into(), there.into(), to.into(), Displaced::Link(other), parent)
}

/// 给目录让路的文件，或同一文件的另一个硬链接名（Rename/other_name_3）。
enum Displaced<'a> {
    File(Target),
    Link(&'a Seen),
}

/// 先把 `there` 上的拿走，核对是 `old`，`from` 改成 `to`（和 `there` 在同一个文件夹里），再删拿走的。答法同 [`rename`]。
fn make_way(
    who: Mover,
    from: Spot,
    there: Spot,
    to: Spot,
    old: Displaced,
    parent: &mut Option<OwnedFd>,
) -> io::Result<Option<()>> {
    let (live, seen) = (who.live, who.seen);
    // 目录盖文件先把旧稿移开。那一步自己也会改变时间，只在移开以前比时间。
    let mut writes = None;
    if let Displaced::File(target) = old {
        #[cfg(test)]
        super::tests::cover_check::exchange(there.path)?;
        let Some(now) = target.current(there)? else { return Ok(None) };
        if now.is_file() {
            let Some(watch) = writes::Writes::displacing(there, now)? else { return Ok(None) };
            writes = Some(watch);
        }
    }
    let mine = |at: Spot| match old {
        Displaced::File(target) => Metadata::direct(at)
            .is_ok_and(|now| now.file() == target.file && Target::of(now).read_only == target.read_only),
        Displaced::Link(other) => live.same_age(at, other),
    };
    let away = match take_away(there, &mine) {
        Ok(Some(away)) => away,
        Ok(None) => return Ok(None),
        Err(error) if is_gone(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    #[cfg(test)]
    tests::step_in("拿走以后");
    // Apple fstatat(2)、unlinkat(2)：临时名也能被别的程序改掉。收尾前再认，换了文件既不删也不搬。
    // 原文件若变成只读，或硬链接只剩这一个名字，不能删，照旧放回或留副本。
    let finish = |remove: bool| {
        // Apple kqueue(2)、renameatx_np(2)。原句柄在移开期间写过，照只读旧稿的办法
        // 留副本。仍要先认临时名，不能把换入的另一份搬成副本。
        let remove = remove && writes.as_ref().is_none_or(writes::Writes::quiet);
        let at = away.here(&away.at);
        if mine(at) {
            if remove {
                let _ = away.remove();
            } else {
                away.back();
            }
            return;
        }
        // 规矩 4：另一个硬链接的文件号也相同。只有孤本才按文件认回。
        let recover = match old {
            Displaced::File(target) => Metadata::direct(at).is_ok_and(|now| now.file() == target.file),
            Displaced::Link(_) => Metadata::direct(at).is_ok_and(|now| now.nlink() == 1) && live.holds(at),
        };
        if recover {
            away.back();
        }
    };
    // 真机 Swap/rename_across、Rename/other_name_3，Apple openat、fstatat、renameatx_np。
    // 拿走时已经开着目标目录。整条路径若已指向别处，放回重认。按句柄给的照旧跟着目录。
    // 核对过后两头都用目录句柄，不能从同名新目录搬走一份，或把稿件交进同名新目录。
    let target = away.here(to.path);
    if !to.is_inside() && !to.folder_now().zip(target.folder_now()).is_some_and(|(a, b)| a.file() == b.file()) {
        finish(false);
        return Ok(None);
    }
    let Some((from, _source)) = checked_source(live, seen, from, target) else {
        finish(false);
        return Ok(None);
    };
    #[cfg(test)]
    tests::step_in("动手以前");
    let done = rename(who, from, target, Onto::New);
    let over = match done {
        // 删了就回不来：看清楚改过去的真是自己的
        Ok(Some(())) => live.holds(target),
        // 原处已经又有了别的：文件还有 `from`，多出来的这个名字收掉
        _ => {
            matches!(old, Displaced::Link(_))
                && Metadata::direct(away.here(&away.from)).is_ok()
                && live.same(from, seen)
        }
    };
    finish(over);
    // Server 2025 的 link_then_rename、Swap/rename_across，ADR 0371。改名、收尾和登记
    // 要在同一目录。原路径换入的另一个硬链接也能对上文件号，错记后关时删就删了它。
    if let Ok(Some(())) = done {
        *parent = Some(away.folder);
    }
    done
}

mod writes;
pub(super) use writes::{Body, Writes, CHECK_CONTENT};

#[cfg(test)]
mod aside_tests;
#[cfg(test)]
mod aside_writes;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod new_parent;
#[cfg(test)]
mod parent_tests;
#[cfg(test)]
mod source_tests;
#[cfg(test)]
mod unheld_tests;

#[cfg(test)]
pub(super) fn link<'a, 'b>(
    live: &Live,
    from: impl Into<Spot<'a>>,
    to: impl Into<Spot<'b>>,
    target: Option<Target>,
    posix: bool,
) -> io::Result<Option<()>> {
    let mut after = After::default();
    let to = to.into();
    let done = link_and_keep_parent(live, from.into(), to, target, posix, &mut after)?;
    after.finish(to);
    Ok(done)
}

/// 给 `live` 开的文件多一个名字 `to`，从 `from`（它现在的一个名字）建；给了 `target` 时盖掉 `to` 上的那份。答法同 [`rename`]。
///
/// 还没有的名字直接建，建完核对，`from` 上刚换了人的收回；盖掉已经有的先在旁边建好、核对过再改名过去，中途出错原来的还在。
/// 不都走后一条：改名 Mac 会告诉盯着这个文件的别的进程，几个名字的符号链接在那边就认不出是哪个了（[`super::names`] 的规矩 2）
pub(super) fn link_and_keep_parent<'a, 'b>(
    live: &Live,
    from: impl Into<Spot<'a>>,
    to: impl Into<Spot<'b>>,
    target: Option<Target>,
    posix: bool,
    after: &mut After,
) -> io::Result<Option<()>> {
    let (from, mut to) = (from.into(), to.into());
    // 真机 Swap/hard_link、Apple linkat(2)、renameatx_np(2)。建临时名、覆盖和收尾都在同一个目录。
    if target.is_some() && !to.is_inside() {
        let folder = nolinks::inside(to, true)?.0;
        to.folder = folder.as_raw_fd();
        after.parent = Some(folder);
    }
    let gone = |error: io::Error| match is_gone(&error) && Metadata::direct(from).is_err() {
        true => Ok(None),
        false => Err(error),
    };
    // Apple linkat(2)、kqueue(2)。先听旧稿再建临时名，免得描述符用完时既无法监听，
    // 又不能再开目录收回多建的名字。link2_ex_open_target_posix 不收旧句柄的写入。
    let under = if target.is_some() && !posix && live.is_steady() {
        match Writes::covered(to, true, Some(live.source_fd())) {
            Err(e) if is_gone(&e) => return Ok(None),
            other => other?,
        }
    } else {
        None
    };
    let made = if target.is_some() { unused_beside(to.path, false)? } else { to.path.to_path_buf() };
    let made = to.beside(&made);
    #[cfg(test)]
    super::tests::link_parent::shift(false)?;
    if let Err(error) = nolinks::link(from, made) {
        return gone(error);
    }
    #[cfg(test)]
    super::tests::link_parent::shift(true)?;
    if let Some(seen) = live.look(made) {
        let Some(old) = target else { return Ok(Some(())) };
        #[cfg(test)]
        link_tests::before(made, to)?;
        // Apple rename(2)、unlinkat(2)。临时名也可能被拿去另存，覆盖和收尾前都要认它。
        let done = if under.as_ref().is_none_or(|held| held.matches(old)) && live.same_age(made, &seen) {
            old.replace(made, to)
        } else {
            Ok(None)
        };
        #[cfg(test)]
        link_tests::after(made)?;
        // 要重查目标，或 Mac 对同一文件的两个名字什么都没做：只收回这次多建的名字。
        if live.same_age(made, &seen) {
            discard(made, &|at| live.same_age(at, &seen) && Metadata::direct(at).is_ok_and(|m| m.nlink() > 1));
        }
        if matches!(done, Ok(Some(()))) {
            spell(to);
            if let Some(held) = under {
                held.keep_if_needed(to, after);
            }
        }
        return done;
    }
    // 建成了别人的
    if let Ok(wrong) = Metadata::direct(made) {
        if Metadata::direct(from).is_ok_and(|now| now.file() == wrong.file()) {
            remove_extra(made, wrong.file());
        }
    }
    Ok(None)
}

/// 收掉给 `wrong` 多建的名字 `made`；它只剩这一个名字的、又换了人的都留着
fn remove_extra<'a>(made: impl Into<Spot<'a>>, wrong: (u64, u64)) {
    let extra = |there: Spot| Metadata::direct(there).is_ok_and(|there| there.file() == wrong && there.nlink() > 1);
    discard(made, &extra);
}

/// `path` 是正在改过去的新名字、底座先占住的（[`move_to_new`]）：马上就换成真的；改的那个断在了半路上的见 [`settle_holding`]。
/// 只看一眼，路上有链接也跟过去
pub(crate) fn is_holding(path: &Path) -> bool {
    std::fs::read_link(path).is_ok_and(|to| holds_a_name(&to))
}

/// 占着新名字的链接里写什么，指着同一个文件夹里的 `name`
#[cfg(test)]
pub(super) fn held_link(name: &str) -> String {
    format!("{HOLDING}{name}")
}

// Server 2025 的 Linkroot/followed_open、Window/watch_create。用户链接不能因查名被删或漏报。
// 按 readlinkat(2) 的原字节认，Path::components 会略去空段和点。holding 只在开头写若干
// 个 ../，随后逐段写目录名和最后的文件名，哪怕两头在同一目录也一定有最后一段。
pub(super) fn holds_a_name(link: &Path) -> bool {
    let Some(mut rest) = link.as_os_str().as_bytes().strip_prefix(HOLDING.as_bytes()) else { return false };
    while let Some(tail) = rest.strip_prefix(b"../") {
        rest = tail;
    }
    rest.split(|&byte| byte == b'/').all(|part| !matches!(part, b"" | b"." | b".."))
}

/// `at` 给占着（[`is_holding`]）：等改的那个改完；没人在改了还占着的，是断在了半路上，收掉。原文件一直在它原来的名字上，
/// 这个名字当还没有。答完要重新找。`direct`：`at` 是真正的位置，不是的先换成
pub(super) fn settle_holding<'a>(at: impl Into<Spot<'a>>, direct: bool) {
    let at = at.into();
    let settled = (!direct && !at.is_inside()).then(|| nolinks::settled(at.path));
    let at = settled.as_ref().map_or(at, |path| path.into());
    let folder = at.folder_now().map(|folder| folder.file());
    match crate::shared::shared().and_then(|shared| shared.lock_names([folder, None])) {
        Some(_lock) => clear_holding(at),
        // 没有共用的表，或者等不到：不知道有没有人在改，不动它
        None => std::thread::sleep(Duration::from_micros(100)),
    }
}

/// [`settle_holding`]，那个文件夹里动名字的锁已经拿着了：还占着的就是没人管的
pub(super) fn clear_holding<'a>(at: impl Into<Spot<'a>>) {
    let at = at.into();
    let Ok(link) = nolinks::read_link(at) else { return };
    if holds_a_name(&link) {
        remove_holding(at, &link);
    }
}

/// 规矩 3，Apple readlinkat(2)、unlinkat(2)。拿走前后都按原字节认，Path 比较会忽略占位用的重复斜杠。
fn remove_holding(at: Spot, link: &Path) -> bool {
    let mine = |there: Spot| nolinks::read_link(there).is_ok_and(|now| now.as_os_str() == link.as_os_str());
    mine(at) && discard(at, &mine)
}

/// 放在 `to` 的链接里写什么，指着 `from`。写相对的：两头在同一个盘上，盘换个地方挂、插到别的 Mac 上照样指得到。
/// 问不出来的 None
fn holding(from: &Path, to: &Path) -> Option<std::ffi::OsString> {
    let mut link = std::ffi::OsString::from(HOLDING);
    let (there, here) = (from.parent()?, to.parent()?);
    if there != here {
        // 链接照真的文件夹往上走：两头给的都是真正的位置
        let same = there.components().zip(here.components()).take_while(|(a, b)| a == b).count();
        here.components().skip(same).for_each(|_| link.push("../"));
        for part in there.components().skip(same) {
            link.push(part);
            link.push("/");
        }
    }
    link.push(from.file_name()?);
    Some(link)
}

/// 改成还没有的名字，已经有了的是 EEXIST，哪怕刚刚才有。`renamex_np` 的 RENAME_EXCL 一步做完（`man rename`）；
/// FAT32、exFAT 不会这个（答 ENOTSUP，本机量过）：先占住，再盖过去
pub(super) fn move_to_new<'a, 'b>(from: impl Into<Spot<'a>>, to: impl Into<Spot<'b>>) -> io::Result<()> {
    try_new_name(from.into(), to.into(), None).map(|_| ())
}

/// Apple renameatx_np(2)。只改大小写和改到空名都先试独占改名。
fn exclusive(from: Spot, to: Spot) -> io::Result<()> {
    #[cfg(test)]
    if unheld_tests::NO_EXCL_OR_LINK.get() || new_parent::HOLD.get() {
        return Err(io::Error::from_raw_os_error(libc::ENOTSUP));
    }
    nolinks::rename(from, to, libc::RENAME_EXCL)
}

/// 按句柄改名传入源的凭据，按名字恢复临时稿的没有句柄，不改变原来的判断。
fn try_new_name(from: Spot, to: Spot, source: Option<(&Live, &Seen)>) -> io::Result<Option<()>> {
    match exclusive(from, to) {
        Err(error) if unsupported(&error) => hold_new(from, to, source),
        done => done.map(Some),
    }
}

#[cfg(test)]
pub(super) fn hold_and_move<'a, 'b>(from: impl Into<Spot<'a>>, to: impl Into<Spot<'b>>) -> io::Result<()> {
    hold_new(from.into(), to.into(), None).map(|_| ())
}

/// 占住新名字的是一个指着 `from` 的符号链接：建的时候已经有了的建不成，盖过去以前谁来读都读到 `from` 的内容
/// （等着文件出现就读的程序，以前占位的是空文件，几乎每次都读到空的；真 Windows Server 2025 上 400 回里没有一回）。
/// 建不了链接的盘、文件夹（链接占着的名字文件夹盖不过去）只能先看没有再改：文件夹盖不掉文件，也盖不掉有东西的文件夹
///
/// 占住以后别的程序照样能改名盖到 `to` 上（存盘的老办法），盖过去以前再看一眼；看完到盖过去还有几微秒，这种盘上没有更好的办法
fn hold_new(from: Spot, to: Spot, source: Option<(&Live, &Seen)>) -> io::Result<Option<()>> {
    let folder = Metadata::direct(from)?.is_dir();
    // 链接里只写得了路径：照两个文件夹这时在哪写
    let link = if folder { None } else { holding(from.path, to.path) };
    #[cfg(test)]
    let link = link.filter(|_| !unheld_tests::NO_EXCL_OR_LINK.get());
    let held = match link.as_deref().map(|link| nolinks::symlink(link, to)) {
        Some(Err(error)) if error.kind() == io::ErrorKind::AlreadyExists => return Err(error),
        Some(Ok(())) => link.as_deref(),
        _ => None,
    };
    #[cfg(test)]
    tests::step_in("占住以后");
    #[cfg(test)]
    source_tests::change(true)?;
    // 同上。Apple symlinkat(2) 成功或失败前，原名都可能已经换稿。先查源，最后
    // 仍查占位或空名，不能拉长查完目标到覆盖之间的空当。两头都换时沿用原来的重名错误。
    let changed = source.is_some_and(|(live, seen)| !live.same_age(from, seen));
    if let Some(link) = held {
        still_held(to, link)?;
    } else {
        // Server 2025 的 rename_exists、Apple fstatat(2)。没占住名字时和放回旧稿一样，
        // 只有 ENOENT 才能继续。查不清就改名，下一步可能盖掉已有的文件或空目录。
        vacant(unheld_target(to))?;
    }
    let done = if changed {
        Ok(None)
    } else {
        #[cfg(test)]
        new_parent::shift(true)?;
        nolinks::rename(from, to, 0).map(Some)
    };
    if !matches!(done, Ok(Some(()))) {
        if let Some(link) = held {
            remove_holding(to, Path::new(link));
        }
    }
    done
}

fn unheld_target(to: Spot) -> io::Result<Metadata> {
    #[cfg(test)]
    if let Some(error) = unheld_tests::LOOKUP_ERROR.take() {
        return Err(io::Error::from_raw_os_error(error));
    }
    Metadata::direct(to)
}

/// `to` 上还是占着它的 `link`；换上了别的是 EEXIST。路断了、路上换成了链接的不是有了别的，照实答：答成已经有了，程序就不再改了
fn still_held<'a>(to: impl Into<Spot<'a>>, link: &std::ffi::OsStr) -> io::Result<()> {
    match nolinks::read_link(to) {
        Ok(now) if now.as_os_str() == link => Ok(()),
        Err(error) if is_gone(&error) => Err(error),
        _ => Err(io::Error::from_raw_os_error(libc::EEXIST)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::file::{DELETE, FILE_READ_ATTRIBUTES, SYNCHRONIZE};

    pub(super) fn empty_folder(test: &str) -> PathBuf {
        crate::files::tests::empty_folder(&format!("moves-{test}"))
    }
    fn list(folder: &Path) -> Vec<String> {
        let names = folder.read_dir().unwrap().flatten().map(|entry| entry.file_name().into_string().unwrap());
        // exFAT、FAT32 存不了扩展属性，Mac 另配一个「._名字」的文件装着，不是底座留下的
        let mut names: Vec<_> = names.filter(|name| !name.starts_with("._")).collect();
        names.sort();
        names
    }

    /// 路上换成了链接的，等于没有了：什么都不动，答的是从头认
    #[test]
    fn a_way_through_a_link_is_no_way() {
        let root = empty_folder("no-way");
        std::fs::create_dir(root.join("real")).unwrap();
        std::os::unix::fs::symlink("real", root.join("link")).unwrap();
        let (real, link) = (root.join("real/Doc"), root.join("link/Doc"));
        std::fs::write(&real, "x").unwrap();
        let file = nolinks::open_itself(&real).unwrap();
        let live = Live::of(file.as_raw_fd(), true).unwrap();
        assert!(matches!(super::link(&live, &link, &root.join("real/two"), None, false), Ok(None)));
        assert!(remove_file(&link, &|_| true).is_err_and(|error| is_gone(&error)));
        assert_eq!(list(&root.join("real")), ["Doc"]);
        assert_eq!(spelled(&link.with_file_name("doc")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 真机 link2_ex_readonly_target。目标改成只读时，文件号没变也要重查。
    /// 原名已空也交回上层按新建处理，两次都不该留下旁边的临时名。
    #[test]
    fn link_replace_rechecks_mode_and_presence() -> io::Result<()> {
        let root = empty_folder("link-mode");
        let (from, to) = (root.join("from"), root.join("to"));
        std::fs::write(&from, b"X")?;
        std::fs::write(&to, b"Y")?;
        let file = std::fs::File::open(&from)?;
        let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
        let old = Target::of(Metadata::direct(&to)?);
        let mut mode = to.metadata()?.permissions();
        mode.set_readonly(true);
        std::fs::set_permissions(&to, mode)?;
        assert_eq!(link(&live, &from, &to, Some(old), false)?, None);
        assert_eq!(std::fs::read(&to)?, b"Y");
        assert_eq!(list(&root), ["from", "to"]);
        std::fs::remove_file(&to)?;
        assert_eq!(link(&live, &from, &to, Some(old), false)?, None);
        assert_eq!(list(&root), ["from"]);
        assert_eq!(Metadata::direct(&from)?.nlink(), 1);
        std::fs::remove_dir_all(root)
    }

    /// 底座自己起的名字才认：用户叫得像的（真 Windows Server 2025 照样报、照样列）不算
    #[test]
    fn only_names_the_base_made_are_aside() {
        let is = |name: &str| is_aside(std::ffi::OsStr::new(name));
        let made = unused_beside(Path::new("/a/报告 - 最终.txt"), true).unwrap();
        let name = made.file_name().unwrap();
        let read = aside(name).unwrap();
        assert_eq!((read.by.0, read.own), (std::process::id() as i32, Some(std::ffi::OsStr::new("报告 - 最终.txt"))));
        assert!(is_aside(name) && is(&format!("._{}", name.to_str().unwrap())));
        assert!(is(".keainie-12-6636f64e29629-3.tmp"));
        for user in [
            ".keainie-notes.tmp",
            ".keainie-old.tmp",
            ".keainie-12-xyz-3.tmp",
            ".keainie-12-ab-3-.tmp",
            ".keainie-12-ab.tmp",
            ".keainie--ab-3.tmp",
            "keainie-12-ab-3.tmp",
            ".keainie-12-ab-3.txt",
        ] {
            assert!(!is(user), "{user}");
        }
        // 内容不是那个名字原来的，不写
        let other = unused_beside(Path::new("/a/b"), false).unwrap();
        assert_eq!(aside(other.file_name().unwrap()).unwrap().own, None);
        // 写不下原来的名字的，不写
        for long in [format!("/a/{}", "长".repeat(80)), format!("/{}a", "d/".repeat(505))] {
            let made = unused_beside(Path::new(&long), true).unwrap();
            assert!(made.file_name().unwrap().len() <= 255);
            assert_eq!(aside(made.file_name().unwrap()).unwrap().own, None);
        }
    }

    /// 删到一半进程没了：进程不在、原来的名字空着的放回去，号后来给别的进程用了的（1 号是 launchd）也是；还有人在动的、原来的名字又有了的、不知道原来叫什么的不碰
    #[test]
    fn what_a_dead_process_left_aside_goes_back() {
        use std::os::fd::AsFd;
        let root = empty_folder("left-aside");
        let folder = std::fs::File::open(&root).unwrap();
        let mut child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        let dead = child.id();
        child.wait().unwrap();
        let alive = std::process::id();
        let made = unused_beside(&root.join("busy"), true).unwrap();
        let names = [
            (format!(".keainie-{dead}-ab-1-report.txt.tmp"), Leftover::Back),
            (".keainie-1-ab-1-reused.tmp".to_string(), Leftover::Back),
            (format!(".keainie-{alive}-ab-1-mine.tmp"), Leftover::Back),
            (format!(".keainie-{dead}-ab-2-taken.tmp"), Leftover::Stays),
            (format!(".keainie-{dead}-ab-3.tmp"), Leftover::Stays),
            (made.file_name().unwrap().to_str().unwrap().to_string(), Leftover::Busy),
            (".keainie-notes.tmp".to_string(), Leftover::Stays),
        ];
        std::fs::write(root.join("taken"), "new").unwrap();
        for (name, _) in &names {
            std::fs::write(root.join(name), name).unwrap();
        }
        for (name, want) in &names {
            let result = temporary(name.as_ref()).map_or(Leftover::Stays, |item| put_back(folder.as_fd(), item));
            assert_eq!(result, *want, "{name}");
            let own = own_name_of(std::ffi::OsStr::new(name)).filter(|_| *want == Leftover::Back);
            let there = own.map_or_else(|| root.join(name), |own| root.join(own));
            assert_eq!(std::fs::read_to_string(there).unwrap(), *name);
        }
        assert_eq!(std::fs::read_to_string(root.join("taken")).unwrap(), "new");
        // 占着名字的链接，收到一半的：后面没有文件，直接收掉
        let held = std::ffi::OsString::from(format!(".keainie-{dead}-ab-4-held.tmp"));
        std::os::unix::fs::symlink(held_link("taken"), root.join(&held)).unwrap();
        assert_eq!(temporary(&held).map(|item| put_back(folder.as_fd(), item)), Some(Leftover::Back));
        assert!([Path::new(&held), Path::new("held")].iter().all(|name| root.join(name).symlink_metadata().is_err()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    type Step = Box<dyn Fn(&str)>;

    thread_local! {
        /// [`rename`] 走到半路插一脚：到了哪一步叫它
        pub(super) static STEP_IN: std::cell::RefCell<Option<Step>> = const { std::cell::RefCell::new(None) };
    }

    pub(super) fn step_in(at: &str) {
        aside_writes::step(at);
        STEP_IN.with_borrow(|step_in| step_in.iter().for_each(|step_in| step_in(at)));
    }

    /// Mac 上别的程序正好也在换这两个名字：只动一次，动完以后名字上是谁的就留着谁的，不搬不盖；盖错了的，盖掉的那个放在旁边。
    /// 上面还是自己的，多了个硬链接名也是改成了
    #[test]
    fn whoever_is_there_after_the_move_stays() {
        fn put(what: &str, to: &Path) {
            let aside = to.with_file_name("aside");
            std::fs::write(&aside, what).unwrap();
            std::fs::rename(&aside, to).unwrap();
        }
        let root = empty_folder("whoever");
        let (tmp, doc, beside) = (root.join("tmp"), root.join("doc"), root.join("doc (2)"));
        let read = |path: &Path| std::fs::read_to_string(path).unwrap_or_default();
        // 本来有没有 doc、盘克隆得了没有、tmp 换了人没有、doc 几时换的；答改成了没有，doc、tmp、doc (2) 上是什么
        for (over, clones, stranger, newest, done, want) in [
            (true, true, true, "", true, ["stranger", "", "old"]),
            (true, false, true, "", true, ["stranger", "", ""]),
            (true, true, true, "动手以前", false, ["newest", "stranger", ""]),
            (true, true, true, "动完手", true, ["newest", "", "old"]),
            (true, false, true, "动完手", true, ["newest", "", ""]),
            (true, true, false, "动完手", true, ["newest", "", ""]),
            (true, true, false, "多个名字", true, ["ours", "", ""]),
            (false, true, true, "", false, ["", "stranger", ""]),
            (false, true, true, "动完手", true, ["newest", "", ""]),
            (false, true, false, "动完手", true, ["newest", "", ""]),
        ] {
            put("ours", &tmp);
            let file = std::fs::File::open(&tmp).unwrap();
            let live = Live::of(file.as_raw_fd(), clones).unwrap();
            let (seen, untold) = (live.look(&tmp).unwrap(), Untold::new(None));
            let onto = if over {
                put("old", &doc);
                Onto::File(Target::of(Metadata::direct(&doc).unwrap()))
            } else {
                // 改成空名，固定父目录前换上来的也要重认
                if stranger && newest == "动完手" {
                    // 末段在最后一次核对后才换。动完手以后再有一份，仍要留那一份。
                    put("stranger", &root.join("other"));
                    new_parent::schedule(tmp.clone(), false);
                } else if stranger {
                    put("stranger", &tmp);
                }
                Onto::New
            };
            let (on_tmp, on_doc) = (tmp.clone(), doc.clone());
            STEP_IN.set(Some(Box::new(move |at| match at {
                "动手以前" if stranger => {
                    put("stranger", &on_tmp);
                    (newest == at).then(|| put("newest", &on_doc));
                }
                "动完手" if newest == at => put("newest", &on_doc),
                "动完手" if newest == "多个名字" => {
                    std::fs::hard_link(&on_doc, on_doc.with_file_name("more")).unwrap()
                }
                _ => {}
            })));
            let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || Some(!stranger) };
            let answer = rename(who, &tmp, &doc, onto).unwrap().is_some();
            STEP_IN.set(None);
            let there = [&doc, &tmp, &beside].map(|path| read(path));
            assert_eq!((answer, there), (done, want.map(String::from)), "{over} {clones} {stranger} {newest}");
            let _ = [&doc, &tmp, &beside, &root.join("more")].map(std::fs::remove_file);
        }
        // 先拿到旁边再改过去的（改成同一个文件的另一个名字）：改过去的不是自己的，拿走的那份不删
        std::fs::write(&tmp, "ours").unwrap();
        std::fs::hard_link(&tmp, &doc).unwrap();
        let file = std::fs::File::open(&tmp).unwrap();
        let live = Live::of(file.as_raw_fd(), true).unwrap();
        let ([seen, other], untold) = ([&tmp, &doc].map(|path| live.look(path).unwrap()), Untold::new(None));
        // 最后一次核对以后才换末段，仍须走盖错后的留副本分支。
        put("stranger", &root.join("other"));
        new_parent::schedule(tmp.clone(), false);
        let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || None };
        assert_eq!(take_place_of(who, &tmp, (&doc, &other), &doc, &mut None).unwrap(), Some(()));
        assert_eq!([&doc, &tmp, &beside].map(|path| read(path)), ["stranger", "", "ours"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 真机 swap/rename_across，Apple openat、renameatx_np。两头都给整条路径时，
    /// 核对后搬走源目录，不能把新搬来的同名稿件交给目标。另测目标已经给了目录句柄。
    #[test]
    fn cover_uses_the_checked_source_folder() -> io::Result<()> {
        for inside in [false, true] {
            let root = empty_folder("cover-source");
            let (here, dest, moved) = (root.join("here"), root.join("dest"), root.join("moved"));
            let (tmp, doc) = (here.join("tmp"), dest.join("doc"));
            std::fs::create_dir(&here)?;
            std::fs::create_dir(&dest)?;
            std::fs::write(&tmp, "ours")?;
            std::fs::write(&doc, "old")?;
            let target = Target::of(Metadata::direct(&doc)?);
            let parent = inside.then(|| std::fs::File::open(&dest)).transpose()?;
            let to = Spot { folder: parent.as_ref().map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd), path: &doc };
            let file = std::fs::File::open(&tmp)?;
            let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
            let seen = live.look(&tmp).ok_or(io::ErrorKind::NotFound)?;
            let away = moved.clone();
            STEP_IN.set(Some(Box::new(move |at| {
                if at == "动手以前" {
                    assert!(std::fs::rename(&here, &away).is_ok());
                    assert!(std::fs::create_dir(&here).is_ok());
                    assert!(std::fs::write(here.join("tmp"), "unrelated").is_ok());
                }
            })));
            let who = Mover { live: &live, seen: &seen, untold: &Untold::new(None), moved: &mut || Some(true) };
            let done = rename(who, &tmp, to, Onto::File(target));
            STEP_IN.set(None);
            assert_eq!(done?, Some(()));
            assert_eq!(std::fs::read(&doc)?, b"ours");
            assert_eq!(std::fs::read(&tmp)?, b"unrelated");
            assert!(list(&moved).is_empty());
            std::fs::remove_dir_all(root)?;
        }
        Ok(())
    }

    /// 规矩 2、7，swap.c 的 rename_across。目标目录换了地方，整条路径在动手前要重认，
    /// 已经有目录句柄的仍在原目录里动。改完才换的，盖错后留下的旧稿也要跟着原目录走。
    #[test]
    fn saved_copies_follow_the_destination_folder() -> io::Result<()> {
        for (when, inside, replacement) in [
            ("动完手", false, "目录"),
            ("动完手", false, "链接"),
            ("动完手", false, "空"),
            ("动手以前", false, "目录"),
            ("动手以前", false, "链接"),
            ("动手以前", false, "空"),
            ("动手以前", true, "目录"),
            ("动完手", true, "目录"),
        ] {
            let root = empty_folder("moved-doc");
            let (folder, moved, other) = (root.join("in"), root.join("out"), root.join("other"));
            std::fs::create_dir(&folder)?;
            std::fs::create_dir(&other)?;
            let (tmp, doc) = (root.join("tmp"), folder.join("doc.txt"));
            std::fs::write(&tmp, "ours")?;
            std::fs::write(root.join("next"), "new")?;
            std::fs::write(&doc, "old")?;
            std::fs::write(folder.join("doc (2).txt"), "keep")?;
            std::fs::write(other.join("doc.txt"), "other")?;
            let old = Metadata::direct(&doc)?;
            let file = std::fs::File::open(&tmp)?;
            let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
            let seen = live.look(&tmp).ok_or(io::ErrorKind::NotFound)?;
            let parent = inside.then(|| std::fs::File::open(&folder)).transpose()?;
            let to = Spot { folder: parent.as_ref().map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd), path: &doc };
            let here = root.clone();
            STEP_IN.set(Some(Box::new(move |at| {
                if at == "动手以前" {
                    assert!(std::fs::rename(here.join("next"), here.join("tmp")).is_ok());
                }
                if at == when {
                    assert!(std::fs::rename(here.join("in"), here.join("out")).is_ok());
                    match replacement {
                        "目录" => assert!(std::fs::rename(here.join("other"), here.join("in")).is_ok()),
                        "链接" => assert!(std::os::unix::fs::symlink("other", here.join("in")).is_ok()),
                        _ => {}
                    }
                }
            })));
            let who = Mover { live: &live, seen: &seen, untold: &Untold::new(None), moved: &mut || Some(false) };
            let done = rename(who, &tmp, to, Onto::File(Target::of(old)));
            STEP_IN.set(None);
            let unrelated = if replacement == "目录" { &folder } else { &other };
            let changed = inside || when == "动完手";
            assert_eq!(done?, changed.then_some(()), "{when} {inside} {replacement}");
            assert_eq!(list(unrelated), ["doc.txt"]);
            assert_eq!(std::fs::read(unrelated.join("doc.txt"))?, b"other");
            assert_eq!(std::fs::read(moved.join("doc (2).txt"))?, b"keep");
            if changed {
                assert!(!tmp.exists());
                assert_eq!(list(&moved), ["doc (2).txt", "doc (3).txt", "doc.txt"]);
                assert_eq!(std::fs::read(moved.join("doc (3).txt"))?, b"old");
                assert_eq!(std::fs::read(moved.join("doc.txt"))?, b"new");
            } else {
                assert_eq!(std::fs::read(&tmp)?, b"new");
                assert_eq!(list(&moved), ["doc (2).txt", "doc.txt"]);
                assert_eq!(std::fs::read(moved.join("doc.txt"))?, b"old");
            }
            std::fs::remove_dir_all(&root)?;
        }
        Ok(())
    }

    /// 规矩 2：核对以后，另一个写者把自己的稿子换到临时名上。要读回两份原文，已有的副本也不能改。
    pub(super) fn check_saved_copies(tag: &str, name: &str, copies: u32) {
        let root = empty_folder(tag);
        let (tmp, doc, other) = (root.join("tmp"), root.join(name), root.join("other"));
        std::fs::write(&tmp, "ours").unwrap();
        std::fs::write(&doc, "old").unwrap();
        std::fs::write(&other, "new").unwrap();
        let old = Metadata::direct(&doc).unwrap();
        let file = std::fs::File::open(&tmp).unwrap();
        let live = Live::of(file.as_raw_fd(), true).unwrap();
        let (seen, untold) = (live.look(&tmp).unwrap(), Untold::new(None));
        for n in 2..=copies + 1 {
            std::fs::write(root.join(format!("doc ({n}).txt")), n.to_string()).unwrap();
        }
        let on_tmp = tmp.clone();
        STEP_IN.set(Some(Box::new(move |at| {
            if at == "动手以前" {
                std::fs::rename(&other, &on_tmp).unwrap();
            }
        })));
        let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || Some(false) };
        let done = rename(who, &tmp, &doc, Onto::File(Target::of(old)));
        STEP_IN.set(None);
        assert_eq!(done.unwrap(), Some(()));
        assert_eq!(std::fs::read(&doc).unwrap(), b"new");
        for n in 2..=copies + 1 {
            assert_eq!(std::fs::read_to_string(root.join(format!("doc ({n}).txt"))).unwrap(), n.to_string());
        }
        let names = list(&root);
        let saved: Vec<_> = names.iter().filter(|s| std::fs::read(root.join(s)).unwrap() == b"old").collect();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!((names.len(), saved.len()), (copies as usize + 2, 1), "{tag}");
        assert!(!saved[0].starts_with('.'));
        assert!(saved[0].ends_with(".txt") && saved[0].contains(" ("));
    }

    #[test]
    fn saved_copies_at_name_limit() {
        check_saved_copies("long-doc", &format!("{}.txt", "a".repeat(251)), 0);
        check_saved_copies("long-utf8", &format!("{}📒{}.txt", "稿".repeat(82), "a".repeat(167)), 0);
    }

    #[test]
    fn saved_copies_after_ninety_nine() {
        check_saved_copies("many-docs", "doc.txt", 98);
        check_saved_copies("more-docs", "doc.txt", 99);
    }

    /// 规矩 3：移回时原名已有新稿，缩短后的第一个候选也有人在用。扩展名太长不能只保留一截。
    #[test]
    fn saved_copies_put_back_without_overwriting() {
        let root = empty_folder("put-back-long");
        for (name, stem, ext) in [
            (format!("{}.txt", "x".repeat(251)), "x".repeat(247), ".txt"),
            (format!("a.{}", "z".repeat(253)), "a".into(), ""),
        ] {
            let doc = root.join(name);
            let taken = root.join(format!("{stem} (2){ext}"));
            std::fs::write(&doc, "old").unwrap();
            let away = take_away(&doc, &|_| true).unwrap().unwrap();
            std::fs::write(&doc, "new").unwrap();
            std::fs::write(&taken, "taken").unwrap();
            away.back();
            assert_eq!(std::fs::read(&doc).unwrap(), b"new");
            assert_eq!(std::fs::read(&taken).unwrap(), b"taken");
            assert_eq!(std::fs::read(root.join(format!("{stem} (3){ext}"))).unwrap(), b"old");
        }
        assert_eq!(list(&root).len(), 6);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// man 2 clonefile：原路径刚好放得下，带序号的要在文件夹里照最后一段克隆。
    #[test]
    fn saved_copies_at_path_limit() {
        let root = empty_folder("deep-doc");
        let mut folder = root.clone();
        while folder.as_os_str().len() < 890 {
            folder.push("d".repeat(60));
        }
        folder.push("e".repeat(libc::PATH_MAX as usize - folder.as_os_str().len() - 10));
        std::fs::create_dir_all(&folder).unwrap();
        let doc = folder.join("doc.txt");
        std::fs::write(&doc, "old").unwrap();
        let under = nolinks::open_itself(&doc).unwrap();
        std::fs::remove_file(&doc).unwrap();
        std::fs::write(&doc, "new").unwrap();
        let (parent, _) = nolinks::inside(&doc, true).unwrap();
        keep_beside(Spot { folder: parent.as_raw_fd(), path: &doc }, Saved::Covered(&under)).unwrap();
        let here = root.join("here");
        std::fs::rename(&folder, &here).unwrap();
        assert_eq!(std::fs::read(here.join("doc.txt")).unwrap(), b"new");
        assert_eq!(std::fs::read(here.join("doc (2).txt")).unwrap(), b"old");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 真机 Rename/other_name_3 和 Swap/rename_across。两条先移开目标的路都要看两头。
    /// 在 Mac 上把一整个目录移走，再把另一份放回原路径。只由当前测试线程换，不拿名字锁。
    fn swap_while_aside(folder: bool, source: bool, when: &'static str, inside: bool) -> io::Result<()> {
        use std::fs;
        let root = empty_folder(&format!("aside-{folder}-{source}-{inside}"));
        let (src, dst, moved) = (root.join("src"), root.join("dst"), root.join("moved"));
        let (from, to) = (src.join("from"), dst.join("to"));
        fs::create_dir(&src)?;
        fs::create_dir(&dst)?;
        fs::write(&to, "old")?;
        if folder {
            fs::create_dir(&from)?;
            fs::write(from.join("note"), "ours")?;
        } else {
            fs::hard_link(&to, &from)?;
        }
        let file = fs::File::open(&from)?;
        let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
        let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
        let parent = inside.then(|| fs::File::open(&dst)).transpose()?;
        let held = (inside && source).then(|| fs::File::open(&src)).transpose()?;
        let from = Spot { folder: held.as_ref().map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd), path: &from };
        let target = Spot { folder: parent.as_ref().map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd), path: &to };
        let at = if source { src.clone() } else { dst.clone() };
        let away = moved.clone();
        STEP_IN.set(Some(Box::new(move |step| {
            if step == when {
                assert!(fs::rename(&at, &away).is_ok());
                assert!(fs::create_dir(&at).is_ok());
                assert!(fs::write(at.join("from"), "unrelated").is_ok());
            }
        })));
        let who = Mover { live: &live, seen: &seen, untold: &Untold::new(None), moved: &mut || None };
        let done = if folder {
            rename(who, from, target, Onto::File(Target::of(Metadata::direct(target)?)))
        } else {
            let other = live.look(target).ok_or(io::ErrorKind::NotFound)?;
            take_place_of(who, from, (target, &other), target, &mut None)
        };
        STEP_IN.set(None);
        let (original, destination, unrelated) = if source { (&moved, &dst, &src) } else { (&src, &moved, &dst) };
        let changed = inside || matches!(when, "动手以前" | "动完手");
        let result = (done?, list(original), list(destination), list(unrelated));
        let expected = if changed { vec![] } else { vec!["from".to_string()] };
        assert_eq!(
            result,
            (changed.then_some(()), expected, vec!["to".into()], vec!["from".into()]),
            "{when} {source} {inside}"
        );
        assert_eq!(fs::read(unrelated.join("from"))?, b"unrelated");
        let ours = if changed { destination.join("to") } else { original.join("from") };
        assert!(live.holds(&ours));
        if folder {
            assert_eq!(fs::read(ours.join("note"))?, b"ours");
        }
        if !folder || !changed {
            assert_eq!(fs::read(destination.join("to"))?, b"old");
        }
        fs::remove_dir_all(root)
    }

    fn aside_cases(folder: bool, source: bool) -> io::Result<()> {
        for when in ["藏起来以后", "拿走以后", "动手以前", "动完手"] {
            for inside in [false, true] {
                swap_while_aside(folder, source, when, inside)?;
            }
        }
        Ok(())
    }

    #[test]
    fn aside_link_source() -> io::Result<()> {
        aside_cases(false, true)
    }

    #[test]
    fn aside_folder_source() -> io::Result<()> {
        aside_cases(true, true)
    }

    #[test]
    fn aside_link_destination() -> io::Result<()> {
        aside_cases(false, false)
    }

    #[test]
    fn aside_folder_destination() -> io::Result<()> {
        aside_cases(true, false)
    }

    /// 文件夹盖文件、改成同一个文件的另一个名字，做到一半，上层文件夹给人挪走了（另一个 Windows 程序也行）：没成的，两个名字都在
    /// 原来的叫法上；改过去了的，答成，拿走的那份照样删掉。哪样都不剩怪名字（真 Windows Server 2025 也没有丢的、答错的）
    #[test]
    fn nothing_stays_hidden_when_the_folder_goes_away() {
        let root = empty_folder("folder-gone");
        let (at, there) = (root.join("at"), root.join("there"));
        let (from, to) = (at.join("from"), at.join("to"));
        for (folder, when, done) in [false, true].into_iter().flat_map(|folder| {
            [("藏起来以后", false), ("拿走以后", false), ("动完手", true)].map(|(when, done)| (folder, when, done))
        }) {
            std::fs::create_dir(&at).unwrap();
            std::fs::write(&to, "old").unwrap();
            if folder {
                std::fs::create_dir(&from).unwrap();
            } else if let Err(error) = std::fs::hard_link(&to, &from) {
                // exFAT、FAT32 没有硬链接，只试文件夹那半
                assert!(unsupported(&error), "{error}");
                std::fs::remove_dir_all(&at).unwrap();
                continue;
            }
            let file = std::fs::File::open(&from).unwrap();
            let live = Live::of(file.as_raw_fd(), true).unwrap();
            let (seen, untold) = (live.look(&from).unwrap(), Untold::new(None));
            let (here, gone) = (at.clone(), there.clone());
            STEP_IN.set(Some(Box::new(move |step| {
                (step == when).then(|| std::fs::rename(&here, &gone).unwrap());
            })));
            let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || None };
            let answer = if folder {
                rename(who, &from, &to, Onto::File(Target::of(Metadata::direct(&to).unwrap())))
            } else {
                let other = live.look(&to).unwrap();
                take_place_of(who, &from, (&to, &other), &to, &mut None)
            };
            STEP_IN.set(None);
            assert_eq!(answer.is_ok_and(|answer| answer.is_some()), done, "{folder} {when}");
            assert_eq!(list(&there), if done { vec!["to"] } else { vec!["from", "to"] }, "{folder} {when}");
            assert_eq!(there.join("to").is_dir(), folder && done, "{folder} {when}");
            std::fs::remove_dir_all(&there).unwrap();
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 认完名字、动手以前，要盖掉的已经换成了别的文件：什么都不动，从头认
    #[test]
    fn a_file_replaced_before_the_move_is_not_covered() {
        let root = empty_folder("replaced");
        let (tmp, doc, new) = (root.join("tmp"), root.join("doc"), root.join("new"));
        std::fs::write(&tmp, "ours").unwrap();
        std::fs::write(&doc, "old").unwrap();
        let old = std::fs::File::open(&doc).unwrap();
        std::fs::write(&new, "newest").unwrap();
        std::fs::rename(&new, &doc).unwrap();
        let file = std::fs::File::open(&tmp).unwrap();
        let live = Live::of(file.as_raw_fd(), true).unwrap();
        let (seen, untold) = (live.look(&tmp).unwrap(), Untold::new(None));
        let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || Some(true) };
        let old = Target::of(held_open(&old).unwrap());
        assert_eq!(rename(who, &tmp, &doc, Onto::File(old)).unwrap(), None);
        let left = [&tmp, &doc].map(|path| std::fs::read_to_string(path).unwrap());
        assert_eq!((list(&root), left), (vec!["doc".into(), "tmp".into()], ["ours".into(), "newest".into()]));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 真机 swap.c 的 rename、rename_across：按句柄改名不能搬走后来占了原名的目录。
    /// 固定两次查找的先后，原目录改叫 aside，原名下已经是另一家的整棵目录。
    #[test]
    fn folder_replace_rechecks_source() -> io::Result<()> {
        let root = empty_folder("changed-folder-source");
        let [from, to, aside] = ["from", "to", "aside"].map(|name| root.join(name));
        std::fs::create_dir(&from)?;
        std::fs::create_dir(&to)?;
        let file = std::fs::File::open(&from)?;
        let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
        let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
        let who = Mover { live: &live, seen: &seen, untold: &Untold::new(None), moved: &mut || None };
        let onto = Onto::Folder(Target::of(Metadata::direct(&to)?));
        std::fs::rename(&from, &aside)?;
        std::fs::create_dir(&from)?;
        std::fs::write(from.join("keep"), b"new")?;
        let result = rename(who, &from, &to, onto)?;
        let left = (from.join("keep").exists(), to.join("keep").exists(), live.holds(&aside));
        std::fs::remove_dir_all(root)?;
        assert_eq!((result, left), (None, (true, false, true)));
        Ok(())
    }

    /// 同为可写也得重新查目标（Rename/open_1、ADR 0256）。连刚开就改名、不能留副本、
    /// 建硬链接也测。确定是现在这份以后照常替换，不因为重查就拒绝存盘。
    #[test]
    fn a_writable_replacement_needs_its_own_check() -> io::Result<()> {
        let root = empty_folder("changed-target");
        let (tmp, doc, new) = (root.join("tmp"), root.join("doc"), root.join("new"));
        std::fs::write(&tmp, "ours")?;
        std::fs::write(&doc, "old")?;
        std::fs::write(&new, "newest")?;
        let old = Target::of(Metadata::direct(&doc)?);
        std::fs::rename(&new, &doc)?;
        let file = std::fs::File::open(&tmp)?;
        let fresh = Untold::new(Some(DELETE)).given(Duration::from_secs(60));
        for (steady, untold) in [(true, &fresh), (false, &Untold::new(None))] {
            let live = Live::of(file.as_raw_fd(), steady).unwrap();
            let seen = live.look(&tmp).unwrap();
            let who = Mover { live: &live, seen: &seen, untold, moved: &mut || None };
            assert_eq!(rename(who, &tmp, &doc, Onto::File(old))?, None);
        }
        let live = Live::of(file.as_raw_fd(), true).unwrap();
        assert_eq!(link(&live, &tmp, &doc, Some(old), false)?, None);
        assert_eq!(list(&root), ["doc", "tmp"]);
        assert_eq!(std::fs::read(&doc)?, b"newest");
        let current = Target::of(Metadata::direct(&doc)?);
        assert_eq!(link(&live, &tmp, &doc, Some(current), false)?, Some(()));
        assert!(live.holds(&doc));
        assert_eq!(list(&root), ["doc", "tmp"]);
        std::fs::remove_dir_all(root)
    }

    /// 改完去看的那一眼，路正好给人挪开了、换成了链接：改成了就是改成了，盖掉的不当成盖错了留一份
    #[test]
    fn a_road_cut_right_after_a_move_does_not_undo_it() {
        let root = empty_folder("cut");
        let (folder, away) = (root.join("in"), root.join("out"));
        std::fs::create_dir(&folder).unwrap();
        let (tmp, doc) = (folder.join("tmp"), folder.join("doc"));
        for (over, linked) in [(false, false), (false, true), (true, false), (true, true)] {
            std::fs::write(&tmp, "new").unwrap();
            let onto = if over {
                std::fs::write(&doc, "old").unwrap();
                Onto::File(Target::of(Metadata::direct(&doc).unwrap()))
            } else {
                Onto::New
            };
            let file = std::fs::File::open(&tmp).unwrap();
            let live = Live::of(file.as_raw_fd(), true).unwrap();
            let (seen, untold) = (live.look(&tmp).unwrap(), Untold::new(None));
            let (on, off) = (folder.clone(), away.clone());
            STEP_IN.set(Some(Box::new(move |at| {
                if at == "动完手" {
                    std::fs::rename(&on, &off).unwrap();
                    if linked {
                        std::os::unix::fs::symlink(&off, &on).unwrap();
                    }
                }
            })));
            let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || Some(true) };
            let done = rename(who, &tmp, &doc, onto).unwrap();
            STEP_IN.set(None);
            if linked {
                std::fs::remove_file(&folder).unwrap();
            }
            std::fs::rename(&away, &folder).unwrap();
            let left = (done, list(&folder), std::fs::read_to_string(&doc).unwrap());
            assert_eq!(left, (Some(()), vec!["doc".into()], "new".into()), "盖 {over} 链接 {linked}");
            std::fs::remove_file(&doc).unwrap();
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 名字上已经换成别人的，文件、文件夹都不删；路上换成了链接的不跟过去删
    #[test]
    fn only_our_own_is_removed() {
        let root = empty_folder("ours");
        let (folder, file) = (root.join("folder"), root.join("file"));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&file, "x").unwrap();
        let (ours, theirs) = (|_: Spot| true, |_: Spot| false);
        assert_eq!((remove_folder(&folder, &theirs).unwrap(), remove_file(&file, &theirs).unwrap()), (None, None));
        assert_eq!(list(&root), ["file", "folder"]);
        let link = root.join("link");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        let gone = |done: io::Result<Option<()>>| done.unwrap_err().raw_os_error();
        let through = [remove_folder(&link.join("folder"), &ours), remove_file(&link.join("file"), &ours)];
        assert_eq!(through.map(gone), [Some(libc::ELOOP); 2]);
        std::fs::remove_file(&link).unwrap();
        assert_eq!((remove_folder(&folder, &ours).unwrap(), remove_file(&file, &ours).unwrap()), (Some(()), Some(())));
        assert!(list(&root).is_empty());
        // 建错了的硬链接名：别人又换过的、文件只剩这一个名字的不收
        std::fs::write(&file, "x").unwrap();
        std::fs::hard_link(&file, &link).unwrap();
        let wrong = Metadata::direct(&file).unwrap().file();
        remove_extra(&link, (wrong.0, wrong.1 + 1));
        assert_eq!(list(&root), ["file", "link"]);
        remove_extra(&link, wrong);
        assert_eq!(list(&root), ["file"]);
        remove_extra(&file, wrong);
        assert_eq!(list(&root), ["file"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 盖掉的已经没有名字，照开着的那个放在旁边；旁边又有了别的，接着往后数
    #[test]
    fn what_a_wrong_move_covered_is_kept_beside() {
        let root = empty_folder("covered");
        let to = root.join("doc.txt");
        std::fs::write(&to, "old").unwrap();
        let under = nolinks::open_itself(&to).unwrap();
        std::fs::remove_file(&to).unwrap();
        let (parent, _) = nolinks::inside(&to, true).unwrap();
        let at = Spot { folder: parent.as_raw_fd(), path: &to };
        keep_beside(at, Saved::Covered(&under)).unwrap();
        keep_beside(at, Saved::Covered(&under)).unwrap();
        assert_eq!(list(&root), ["doc (2).txt", "doc (3).txt"]);
        assert_eq!(std::fs::read_to_string(root.join("doc (3).txt")).unwrap(), "old");
        // 盖掉的是符号链接：放回来的还是链接，不是那头的内容
        let link = root.join("link");
        std::os::unix::fs::symlink("doc.txt", &link).unwrap();
        let under = nolinks::open_itself(&link).unwrap();
        std::fs::remove_file(&link).unwrap();
        keep_beside(at.beside(&link), Saved::Covered(&under)).unwrap();
        assert_eq!(std::fs::read_link(root.join("link (2)")).unwrap(), Path::new("doc.txt"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 放不回去的叫「名字 (2)」：内容不藏在怪名字上
    #[test]
    fn what_cannot_go_back_keeps_a_name_people_see() {
        let root = empty_folder("beside");
        let from = root.join("a.txt");
        std::fs::write(&from, "first").unwrap();
        std::fs::write(root.join("a (2).txt"), "two").unwrap();
        let away = take_away(&from, &|_| true).unwrap().unwrap();
        std::fs::write(&from, "second").unwrap();
        away.back();
        assert_eq!(list(&root), ["a (2).txt", "a (3).txt", "a.txt"]);
        assert_eq!(std::fs::read_to_string(root.join("a (3).txt")).unwrap(), "first");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 没看成的不能当成空着：FAT32、exFAT 上放回去是先看再改名，当成空着就把人家的盖了
    #[test]
    fn a_name_nobody_could_look_at_is_not_vacant() {
        let code = |seen| vacant(seen).err().and_then(|error| error.raw_os_error());
        assert_eq!(code(Metadata::of(&std::env::temp_dir())), Some(libc::EEXIST));
        assert_eq!(code(Err(io::Error::from_raw_os_error(libc::ENOENT))), None);
        for seen in [libc::EACCES, libc::EIO, libc::ELOOP] {
            assert_eq!(code(Err(io::Error::from_raw_os_error(seen))), Some(seen));
        }
    }

    /// 占着的链接写的是相对的：同一个文件夹、别的文件夹、经链接走到的文件夹都指得到，整个文件夹挪了地方也照样
    #[test]
    fn a_held_name_points_at_the_file_wherever_the_disk_is() {
        let root = empty_folder("holding");
        let (one, two) = (root.join("disk/one/deep"), root.join("disk/two"));
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        std::os::unix::fs::symlink(&two, root.join("link")).unwrap();
        let from = one.join("a");
        std::fs::write(&from, "a").unwrap();
        for to in [one.join("b"), two.join("c"), nolinks::settled(&root.join("link/d")), root.join("disk/e")] {
            std::os::unix::fs::symlink(holding(&from, &to).unwrap(), &to).unwrap();
            assert!(is_holding(&to));
            assert_eq!(std::fs::read_to_string(&to).unwrap(), "a", "{}", to.display());
        }
        let moved = root.join("other");
        std::fs::rename(root.join("disk"), &moved).unwrap();
        for to in ["one/deep/b", "two/c", "two/d", "e"] {
            assert_eq!(std::fs::read_to_string(moved.join(to)).unwrap(), "a", "{to}");
        }
        // 没人在改了还占着的收掉，原文件不动；用户自己的链接不碰
        let to = moved.join("one/deep/b");
        if crate::shared::shared().is_some() {
            settle_holding(&to, true);
            assert!(to.symlink_metadata().is_err());
        }
        let own = moved.join("own");
        std::os::unix::fs::symlink("./one/deep/a", &own).unwrap();
        assert!(!is_holding(&own));
        clear_holding(&own);
        assert_eq!(std::fs::read_to_string(&own).unwrap(), "a");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 占住以后别的程序把新文件改名放到了新名字上：不盖，答已经有了
    #[test]
    fn a_newcomer_on_a_held_name_stays() {
        let root = empty_folder("held-newcomer");
        let (from, to, new) = (root.join("from"), root.join("to"), root.join("new"));
        std::fs::write(&from, "MOVED").unwrap();
        std::fs::write(&new, "NEW").unwrap();
        let on = to.clone();
        STEP_IN.set(Some(Box::new(move |_| std::fs::rename(&new, &on).unwrap())));
        let done = hold_and_move(&from, &to).unwrap_err();
        STEP_IN.set(None);
        let left = [&from, &to].map(|path| std::fs::read_to_string(path).unwrap());
        assert_eq!((done.raw_os_error(), left), (Some(libc::EEXIST), ["MOVED".into(), "NEW".into()]));
        assert_eq!(list(&root), ["from", "to"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 新名字上只有没收掉的占位链接，不算已经有了，从头再找；真有别的才算
    #[test]
    fn a_held_name_nobody_wants_is_not_taken() {
        let root = empty_folder("held-stale");
        let (from, to) = (root.join("from"), root.join("to"));
        std::fs::write(&from, "MOVED").unwrap();
        let file = std::fs::File::open(&from).unwrap();
        let live = Live::of(file.as_raw_fd(), true).unwrap();
        let (seen, untold) = (live.look(&from).unwrap(), Untold::new(None));
        let try_it = || {
            let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || None };
            rename(who, &from, &to, Onto::New).map_err(|error| error.raw_os_error().unwrap())
        };
        std::os::unix::fs::symlink(held_link("from"), &to).unwrap();
        assert_eq!(try_it(), Ok(None));
        std::fs::remove_file(&to).unwrap();
        std::fs::write(&to, "OTHER").unwrap();
        assert_eq!(try_it(), Err(libc::EEXIST));
        std::fs::remove_file(&to).unwrap();
        assert_eq!(try_it(), Ok(Some(())));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "MOVED");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 占住以后换上了别的才是已经有了；文件夹给人挪走了、换成了链接，答的是路没了
    #[test]
    fn a_folder_gone_after_holding_is_not_a_newcomer() {
        let root = empty_folder("held-gone");
        let (folder, away) = (root.join("in"), root.join("out"));
        std::fs::create_dir(&folder).unwrap();
        let to = folder.join("to");
        let link = std::ffi::OsString::from(held_link("from"));
        std::os::unix::fs::symlink(&link, &to).unwrap();
        let answer = || still_held(&to, &link).map_err(|error| error.raw_os_error().unwrap());
        assert_eq!(answer(), Ok(()));
        std::fs::rename(&folder, &away).unwrap();
        assert_eq!(answer(), Err(libc::ENOENT));
        std::os::unix::fs::symlink(&away, &folder).unwrap();
        assert_eq!(answer(), Err(libc::ELOOP));
        std::fs::remove_file(&folder).unwrap();
        std::fs::rename(&away, &folder).unwrap();
        std::fs::remove_file(&to).unwrap();
        for newcomer in ["file", "link"] {
            match newcomer {
                "file" => std::fs::write(&to, "NEW").unwrap(),
                _ => std::os::unix::fs::symlink("from", &to).unwrap(),
            }
            assert_eq!(answer(), Err(libc::EEXIST), "{newcomer}");
            std::fs::remove_file(&to).unwrap();
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 谁都不知道开到了哪个文件的才沿用打开时的查名结果：程序自己开的（多一样读属性）、问过的、现成的、开了一会儿的都不算
    #[test]
    fn only_an_opening_nobody_knows_of_reuses_the_lookup() {
        // 正好给人停住了的再来一次
        let soon = |access| (0..100).any(|_| Untold::new(access).still());
        assert!(soon(Some(DELETE | SYNCHRONIZE)));
        assert!(!soon(Some(DELETE | SYNCHRONIZE | FILE_READ_ATTRIBUTES)));
        assert!(!soon(None));
        let asked = || {
            let one = Untold::new(Some(DELETE));
            one.asked();
            one.still()
        };
        assert!((0..100).all(|_| !asked()));
        let one = Untold::new(Some(DELETE));
        std::thread::sleep(JUST_NOW);
        assert!(!one.still());
    }
}
