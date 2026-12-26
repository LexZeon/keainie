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
//!    （APFS，[`keep_covered`]）。没盖掉谁的，动完不用再看。搬过去了就答改成了，是谁都一样：`from` 已经空了，答没成，
//!    叫的人会当成什么都没动（带备份换文件，先把旧的改成备份名，没成就不换了，那个名字从此没有）。先换位（RENAME_SWAP）、核对过再删换下来的不行：
//!    换下来的在 `from` 上，那一刻进程没了，`from` 的名字上就是别人的旧内容，看不出来，下一次存盘拿它盖掉最后一份好的
//!    （随机时刻结束正在带备份存盘的进程，60 回里 20 回；真 Windows Server 2025 一回没有）。
//! 3. **删才先拿走，核对，再动**（[`take_away`]）：删了就回不来，要先改名拿到只有自己知道的名字上，别人动不着了，看是自己的才删；
//!    不是就原样放回去，当名字已经没了。这时进程没了，剩在怪名字上的是本来就要删的。文件夹不用：Mac 只删得掉空的。
//! 4. **核对看的是名字，不只是文件**（[`Live::same`]）：同一个文件的另一个硬链接名换上来的，也不是要动的那个。
//! 5. **谁都不知道开到了哪个文件的，不用核对**（[`Untold`]，DeleteFile、MoveFileEx 自己里头那次打开都是），名字也照打开时看到的（[`Table::find_untold`]）：中间换上来的，
//!    等于先换上、再打开、再动，真 Windows 上也有这种先后，没有谁看得出不是；盖掉的也一样，直接盖过去。拿走再删要多改一次名（APFS 上 40 微秒变 100，
//!    exFAT 上 0.6 毫秒变 2.5），一个个删几千个文件的走的都是这条，不多花。只看打开了多久不行：打开的结果从一个进程传到
//!    另一个再改完名，有不到 50 微秒的（本机量过，忙的时候 4000 回里 50 回搬走了新文件）。
//! 6. **一路上不许有符号链接**（[`super::nolinks`]）：给的、记着的都是真正的位置，动手以前路上给人换成了链接的 Mac 答 ELOOP，
//!    什么都没动过，从头认：自己的跟着文件找得到，要去的地方没了就是没了。
//! 7. **照开着的文件夹开的，动手也在那个文件夹里**（[`Untold::spot`]）：句柄说了是哪个文件夹，它这时给人改了名、和别的文件夹对换了，
//!    照记着的路径动就动到别人那里的同名文件头上，规矩 5 的「等于先换上、再打开」说不通了。真 Windows（Server 2025，
//!    `tools/nt-answers/swap.c`）一次都没有错过。
//! 8. 中间要停一下的，**停的样子不能给人当真**：盘不会一步改成「还没有的名字」（FAT32、exFAT），占住新名字的是指着原文件的链接，
//!    谁来读，读到的都是要改过来的那份内容（[`move_to_new`]）。

use super::names::{Id, Live, Ready, Seen, Table};
use super::nolinks::{self, Metadata, Spot};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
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
        let quiet = access.is_some_and(|access| access & !(base_nt::file::DELETE | base_nt::file::SYNCHRONIZE) == 0);
        Untold { opened: quiet.then(Instant::now), asked: AtomicBool::new(false), within: None }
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

    /// 在 `at`（[`Untold::spot`]）动手不用再核对。照文件夹开的、不在那里面了的要核对：说得出错在哪
    fn blind(&self, at: Spot) -> bool {
        (self.within.is_none() || at.is_inside()) && self.still()
    }
}

/// 占着新名字的链接开头写这个：和「这个文件夹里」是一回事，平常没人这样写，认得出是底座占的（[`is_holding`]）
const HOLDING: &str = ".//.//./";

/// `path` 旁边一个没人用的名字：先在这里弄好，再改名盖过去；或者先搁到这里。`own`：搁的就是 `path` 上原来的那个，名字写在里头，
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

/// [`unused_beside`] 起的名字里写着的
struct Aside<'a> {
    /// 哪个进程起的，它头一回起名字是什么时候（1970 年以来的微秒）
    by: (libc::pid_t, u128),
    /// 原来叫什么；写不下没写的 None
    own: Option<&'a std::ffi::OsStr>,
}

/// 是 [`unused_beside`] 起的名字才答；样子差一点的是用户自己的文件
fn aside(name: &std::ffi::OsStr) -> Option<Aside<'_>> {
    let rest = name.as_bytes().strip_prefix(b".keainie-")?.strip_suffix(b".tmp")?;
    let mut parts = rest.splitn(4, |byte| *byte == b'-');
    let mut number = |digit: fn(&u8) -> bool| {
        let part = parts.next().filter(|part| !part.is_empty() && part.iter().all(digit))?;
        std::str::from_utf8(part).ok()
    };
    let pid = number(u8::is_ascii_digit)?.parse().ok()?;
    let since = number(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))?;
    let by = (pid, u128::from_str_radix(since, 16).ok()?);
    number(u8::is_ascii_digit)?;
    let own = parts.next().map(std::ffi::OsStr::from_bytes);
    own.is_none_or(|own| !own.is_empty()).then_some(Aside { by, own })
}

/// 是 [`unused_beside`] 起的名字。FAT32、exFAT 上带扩展属性的文件旁边还有一个 `._` 开头的，跟着它改名
pub(crate) fn is_aside(name: &std::ffi::OsStr) -> bool {
    let bytes = name.as_bytes();
    bytes.first() == Some(&b'.')
        && aside(std::ffi::OsStr::from_bytes(bytes.strip_prefix(b"._").unwrap_or(bytes))).is_some()
}

/// 搁着的（[`is_aside`]）原来叫什么；写不下没写的、`._` 的答 None
pub(crate) fn own_name_of(aside_name: &std::ffi::OsStr) -> Option<&std::ffi::OsStr> {
    aside(aside_name)?.own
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
pub(super) fn put_back(folder: &Path, name: &std::ffi::OsStr) -> Leftover {
    let own = std::ffi::OsStr::from_bytes(name.as_bytes().strip_prefix(b"._").unwrap_or(name.as_bytes()));
    let Some(aside) = aside(own) else { return Leftover::Stays };
    if !is_over(aside.by) {
        return Leftover::Busy;
    }
    // 占着名字的链接（[`is_holding`]），收到一半路断了：后面没有文件
    let at = folder.join(name);
    if nolinks::read_link(&at).is_ok_and(|link| holds_a_name(&link)) && nolinks::remove_file(&at).is_ok() {
        return Leftover::Back;
    }
    // `._` 的跟着文件走，不单独动
    match aside.own.filter(|_| own == name).map(|own| move_to_new(&at, &folder.join(own))) {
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
    let (folder, name) = nolinks::inside(from, true)?;
    let name = std::ffi::OsString::from_vec(name.into_bytes());
    let away = Away { folder, at: at.file_name().unwrap_or_default().into(), from: name.into() };
    nolinks::rename(away.here(&away.from), away.here(&away.at), 0)?;
    #[cfg(test)]
    tests::step_in("藏起来以后");
    if mine(away.here(&away.at)) {
        return Ok(Some(away));
    }
    away.back();
    Ok(None)
}

impl Away {
    fn here<'a>(&self, name: &'a Path) -> Spot<'a> {
        Spot { folder: self.folder.as_raw_fd(), path: name }
    }

    /// 改叫 `name`，已经有了的是 EEXIST。FAT32、exFAT 不会一步做完（[`move_to_new`]）：先看没有再改，中间几微秒拦不住
    fn call(&self, name: &Path) -> io::Result<()> {
        let (at, to) = (self.here(&self.at), self.here(name));
        match nolinks::rename(at, to, libc::RENAME_EXCL) {
            Err(error) if unsupported(&error) => vacant(Metadata::direct(to)).and_then(|()| nolinks::rename(at, to, 0)),
            done => done,
        }
    }

    /// 放回原处。原处已经又有了别的，不盖，内容也不能藏在怪名字上：照平常重名的样子叫「名字 (2)」
    fn back(self) {
        let Err(error) = self.call(&self.from) else { return };
        let there = (error.raw_os_error() == Some(libc::EEXIST))
            .then(|| (2..100).map(|n| numbered(&self.from, n)).find(|there| self.call(there).is_ok()))
            .flatten();
        if crate::verbose() {
            let there = there.as_deref().unwrap_or(&self.at);
            eprintln!("放不回去（{error}），留在 {}：{}", there.display(), self.from.display());
        }
    }

    /// 删掉；删不掉的放回去
    fn remove(self) -> io::Result<()> {
        nolinks::remove_file(self.here(&self.at)).inspect_err(|_| self.back())
    }
}

/// `report.txt` 的第 `n` 份：`report (n).txt`
fn numbered(path: &Path, n: u32) -> PathBuf {
    let mut name = path.file_stem().unwrap_or_default().to_os_string();
    name.push(format!(" ({n})"));
    if let Some(kind) = path.extension() {
        name.push(".");
        name.push(kind);
    }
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

/// 删掉 `path` 上的文件，核对是 `mine` 才删；已经不是的答 None。拿不走的（盘满了、名字太长：搁着的名字要多占几个目录项，
/// 比原来的长）核对完就地删：盘满了删东西腾地方正好碰上，不能答了成功却没删
fn remove_file<'a>(at: impl Into<Spot<'a>>, mine: &dyn Fn(Spot) -> bool) -> io::Result<Option<()>> {
    let at = at.into();
    match take_away(at, mine) {
        Ok(away) => away.map(Away::remove).transpose(),
        Err(error) if is_gone(&error) => Err(error),
        Err(_) if mine(at) => nolinks::remove_file(at).map(Some),
        Err(_) => Ok(None),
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

/// 删掉账上 `(id, at)` 那个名字，`fd` 是它开着的一个，`untold` 是这个打开的（规矩 5；用不上的 None）。名字没了的、认不准的、文件夹里有东西的什么都不删
pub(super) fn remove(table: &mut Table, who: (Id, usize, RawFd), untold: Option<&Untold>) {
    // 正要动手时给别人改了名的，从头认
    for round in 0..16 {
        let first = untold.filter(|_| round == 0);
        let Some(Ready { path, seen, others, _lock }) = table.ready(who, None, first) else { return };
        let Some(live) = table.live(who.0, who.2) else { return };
        let mine = |there: Spot| live.same_age(there, &seen);
        let at = untold.map_or((&path).into(), |untold| untold.spot(&path, &seen));
        let done = if live.is_folder() {
            remove_folder(at, &mine)
        } else if untold.is_some_and(|untold| untold.blind(at)) {
            nolinks::remove_file(at).map(Some)
        } else {
            remove_file(at, &mine)
        };
        table.resettle(who.0, others);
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

/// 改名改到什么上面
#[derive(Debug, Clone, Copy)]
pub(super) enum Onto {
    /// 还没有的名字，已经有了的不盖
    New,
    /// 就是它自己那一项，只改大小写
    Itself,
    /// 盖掉看过的这个文件（设备号、inode）
    File((u64, u64)),
    /// 盖掉空的文件夹：有东西的 Mac 自己不让（ENOTEMPTY）
    Folder,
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

/// 把 `from`（账上 `who` 的名字）改成 `to`，只动一次（规矩 2）。动手前看到 `from` 上不是它了的、`to` 又变了样的答 None，要从头认
pub(super) fn rename<'a, 'b>(
    who: Mover,
    from: impl Into<Spot<'a>>,
    to: impl Into<Spot<'b>>,
    onto: Onto,
) -> io::Result<Option<()>> {
    let (from, to) = (from.into(), to.into());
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
    let blind = who.untold.blind(from);
    let mut under = None;
    let done = match onto {
        Onto::New => move_to_new(from, to),
        // 同一项，谁也盖不着；不会 RENAME_EXCL 的盘照平常改
        Onto::Itself => match nolinks::rename(from, to, libc::RENAME_EXCL) {
            Err(error) if unsupported(&error) => nolinks::rename(from, to, 0),
            done => done,
        },
        Onto::Folder => nolinks::rename(from, to, 0),
        // 文件夹盖文件，Mac 不肯一步做完（ENOTDIR）；真 Windows 盖得过去（Server 2025）
        Onto::File(old) if who.live.folder => {
            let mine = |there: Spot| Metadata::direct(there).is_ok_and(|there| there.file() == old);
            return make_way(who, from, (to, &mine), to, false);
        }
        Onto::File(_) if blind => nolinks::rename(from, to, 0),
        Onto::File(old) => {
            under = if who.live.is_steady() { nolinks::open_itself(to).ok() } else { None };
            // 开不了的（没有读的权限）、不会克隆的盘留不住盖掉的：动手前紧接着再看一眼
            if !who.live.same(from, who.seen) {
                return Ok(None);
            }
            #[cfg(test)]
            tests::step_in("动手以前");
            // 紧贴着动手再问盖掉的是哪个：一个名字都没有了的，`to` 刚给 Mac 上别的程序换成了新的，从头认。
            // 有别的硬链接名的看不出来
            let there = under.as_ref().and_then(held_open);
            if there.is_some_and(|there| there.file() != old || there.nlink() == 0) {
                return Ok(None);
            }
            nolinks::rename(from, to, 0)
        }
    };
    if let Err(error) = done {
        // 没有的是 `from`，或者要盖掉的刚没了；不是要放进去的文件夹
        let over = matches!(onto, Onto::File(_) | Onto::Folder);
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
    match spelled {
        Some(false) => spell(to),
        // 不是自己的：自己的动过没有，Mac 说得出来。没动过是盖错了；动过的是改过去以后又给人盖了，和先后存盘一样
        None if (who.moved)() == Some(false) => under.iter().for_each(|under| keep_covered(under, to)),
        _ => {}
    }
    Ok(Some(()))
}

/// 开着的 `file` 现在的样子
fn held_open(file: &std::fs::File) -> Option<Metadata> {
    super::names::stat(file.as_raw_fd()).map(Metadata)
}

/// 盖错了：把盖掉的 `under`（还开着）放在 `to` 旁边，叫「名字 (2)」。已经没有名字的文件照样克隆得了
/// （`man clonefile`，内容、属性、时间都一样，本机量过）；不会克隆的盘没有办法
fn keep_covered(under: &std::fs::File, to: Spot) {
    for n in 2..100 {
        match nolinks::clone_of(under.as_raw_fd(), to.beside(&numbered(to.path, n))) {
            // 已经有了的 Mac 不盖，接着往后数
            Err(error) if error.raw_os_error() == Some(libc::EEXIST) => {}
            Err(_) => break,
            Ok(()) => return,
        }
    }
    if crate::verbose() {
        eprintln!("盖错了又留不住：{}", to.path.display());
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
) -> io::Result<Option<()>> {
    let live = who.live;
    make_way(who, from.into(), (there.into(), &|there| live.same_age(there, other)), to.into(), true)
}

/// 先把 `there` 上的拿走，核对是 `mine`，`from` 改成 `to`（和 `there` 在同一个文件夹里），再删拿走的。`spare`：拿走的是同一个文件的
/// 另一个名字。答法同 [`rename`]
fn make_way(
    who: Mover,
    from: Spot,
    (there, mine): (Spot, &dyn Fn(Spot) -> bool),
    to: Spot,
    spare: bool,
) -> io::Result<Option<()>> {
    let (live, seen) = (who.live, who.seen);
    let away = match take_away(there, mine) {
        Ok(Some(away)) => away,
        Ok(None) => return Ok(None),
        Err(error) if is_gone(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    #[cfg(test)]
    tests::step_in("拿走以后");
    let done = rename(who, from, to, Onto::New);
    let over = match done {
        // 删了就回不来：看清楚改过去的真是自己的
        Ok(Some(())) => to.path.file_name().is_some_and(|to| live.holds(away.here(Path::new(to)))),
        // 原处已经又有了别的：文件还有 `from`，多出来的这个名字收掉
        _ => spare && Metadata::direct(away.here(&away.from)).is_ok() && live.same(from, seen),
    };
    if over {
        let _ = away.remove();
    } else {
        away.back();
    }
    done
}

/// 给 `live` 开的文件多一个名字 `to`，从 `from`（它现在的一个名字）建；`replaces` 时盖掉 `to` 上的。答法同 [`rename`]。
///
/// 还没有的名字直接建，建完核对，`from` 上刚换了人的收回；盖掉已经有的先在旁边建好、核对过再改名过去，中途出错原来的还在。
/// 不都走后一条：改名 Mac 会告诉盯着这个文件的别的进程，几个名字的符号链接在那边就认不出是哪个了（[`super::names`] 的规矩 2）
pub(super) fn link<'a, 'b>(
    live: &Live,
    from: impl Into<Spot<'a>>,
    to: impl Into<Spot<'b>>,
    replaces: bool,
) -> io::Result<Option<()>> {
    let (from, to) = (from.into(), to.into());
    let gone = |error: io::Error| match is_gone(&error) && Metadata::direct(from).is_err() {
        true => Ok(None),
        false => Err(error),
    };
    let made = if replaces { unused_beside(to.path, false)? } else { to.path.to_path_buf() };
    let made = to.beside(&made);
    if let Err(error) = nolinks::link(from, made) {
        return gone(error);
    }
    if live.holds(made) {
        if !replaces {
            return Ok(Some(()));
        }
        let done = nolinks::rename(made, to, 0).map(Some);
        // `to` 刚好成了同一个文件的，Mac 的 rename 什么都不做：多出来的也要收
        let _ = nolinks::remove_file(made);
        if done.is_ok() {
            spell(to);
        }
        return done;
    }
    // 建成了别人的
    if let Ok(wrong) = Metadata::direct(made) {
        remove_extra(made, wrong.file());
    }
    Ok(None)
}

/// 收掉给 `wrong` 多建的名字 `made`；它只剩这一个名字的、又换了人的都留着
fn remove_extra<'a>(made: impl Into<Spot<'a>>, wrong: (u64, u64)) {
    let extra = |there: Spot| Metadata::direct(there).is_ok_and(|there| there.file() == wrong && there.nlink() > 1);
    let _ = remove_file(made, &extra);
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

pub(super) fn holds_a_name(link: &Path) -> bool {
    link.as_os_str().as_bytes().starts_with(HOLDING.as_bytes())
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
        let _ = remove_file(at, &|there| nolinks::read_link(there).is_ok_and(|now| now == link));
    }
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
    let (from, to) = (from.into(), to.into());
    match nolinks::rename(from, to, libc::RENAME_EXCL) {
        Err(error) if unsupported(&error) => hold_and_move(from, to),
        done => done,
    }
}

/// 占住新名字的是一个指着 `from` 的符号链接：建的时候已经有了的建不成，盖过去以前谁来读都读到 `from` 的内容
/// （等着文件出现就读的程序，以前占位的是空文件，几乎每次都读到空的；真 Windows Server 2025 上 400 回里没有一回）。
/// 建不了链接的盘、文件夹（链接占着的名字文件夹盖不过去）只能先看没有再改：文件夹盖不掉文件，也盖不掉有东西的文件夹
///
/// 占住以后别的程序照样能改名盖到 `to` 上（存盘的老办法），盖过去以前再看一眼；看完到盖过去还有几微秒，这种盘上没有更好的办法
pub(super) fn hold_and_move<'a, 'b>(from: impl Into<Spot<'a>>, to: impl Into<Spot<'b>>) -> io::Result<()> {
    let (from, to) = (from.into(), to.into());
    let folder = Metadata::direct(from)?.is_dir();
    // 链接里只写得了路径：照两个文件夹这时在哪写
    let link = if folder { None } else { holding(from.path, to.path) };
    let held = match link.as_ref().map(|link| nolinks::symlink(link, to)) {
        Some(Err(error)) if error.kind() == io::ErrorKind::AlreadyExists => return Err(error),
        made => matches!(made, Some(Ok(()))),
    };
    let mine = |there: Spot| nolinks::read_link(there).is_ok_and(|now| Some(now.as_os_str()) == link.as_deref());
    #[cfg(test)]
    tests::step_in("占住以后");
    if let Some(link) = link.as_deref().filter(|_| held) {
        still_held(to, link)?;
    } else if Metadata::direct(to).is_ok() {
        return Err(io::Error::from_raw_os_error(libc::EEXIST));
    }
    nolinks::rename(from, to, 0).inspect_err(|_| {
        // 占着的收掉，别人换上来的不动
        if held {
            let _ = remove_file(to, &mine);
        }
    })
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

    fn empty_folder(test: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("keainie-moves-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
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
        assert!(matches!(super::link(&live, &link, &root.join("real/two"), false), Ok(None)));
        assert!(remove_file(&link, &|_| true).is_err_and(|error| is_gone(&error)));
        assert_eq!(list(&root.join("real")), ["Doc"]);
        assert_eq!(spelled(&link.with_file_name("doc")), None);
        std::fs::remove_dir_all(&root).unwrap();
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
        let root = empty_folder("left-aside");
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
            assert_eq!(put_back(&root, std::ffi::OsStr::new(name)), *want, "{name}");
            let own = own_name_of(std::ffi::OsStr::new(name)).filter(|_| *want == Leftover::Back);
            let there = own.map_or_else(|| root.join(name), |own| root.join(own));
            assert_eq!(std::fs::read_to_string(there).unwrap(), *name);
        }
        assert_eq!(std::fs::read_to_string(root.join("taken")).unwrap(), "new");
        // 占着名字的链接，收到一半的：后面没有文件，直接收掉
        let held = std::ffi::OsString::from(format!(".keainie-{dead}-ab-4-held.tmp"));
        std::os::unix::fs::symlink(held_link("taken"), root.join(&held)).unwrap();
        assert_eq!(put_back(&root, &held), Leftover::Back);
        assert!([Path::new(&held), Path::new("held")].iter().all(|name| root.join(name).symlink_metadata().is_err()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    type Step = Box<dyn Fn(&str)>;

    thread_local! {
        /// [`rename`] 走到半路插一脚：到了哪一步叫它
        static STEP_IN: std::cell::RefCell<Option<Step>> = const { std::cell::RefCell::new(None) };
    }

    pub(super) fn step_in(at: &str) {
        STEP_IN.with_borrow(|step_in| step_in.iter().for_each(|step_in| step_in(at)));
    }

    /// Mac 上别的程序正好也在换这两个名字：只动一次，动完以后名字上是谁的就留着谁的，不搬不盖；盖错了的，盖掉的那个放在旁边。
    /// 上面还是自己的，多了个硬链接名也是改成了
    #[test]
    fn whoever_is_there_after_the_move_stays() {
        use std::os::unix::fs::MetadataExt;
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
            (false, true, true, "", true, ["stranger", "", ""]),
            (false, true, true, "动完手", true, ["newest", "", ""]),
            (false, true, false, "动完手", true, ["newest", "", ""]),
        ] {
            put("ours", &tmp);
            let file = std::fs::File::open(&tmp).unwrap();
            let live = Live::of(file.as_raw_fd(), clones).unwrap();
            let (seen, untold) = (live.look(&tmp).unwrap(), Untold::new(None));
            let onto = if over {
                put("old", &doc);
                let old = doc.metadata().unwrap();
                Onto::File((old.dev(), old.ino()))
            } else {
                // 改成还没有的，动手前不再看：早换上来的
                stranger.then(|| put("stranger", &tmp));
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
        let on_tmp = tmp.clone();
        STEP_IN.set(Some(Box::new(move |at| {
            (at == "拿走以后").then(|| put("stranger", &on_tmp));
        })));
        let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || None };
        assert_eq!(take_place_of(who, &tmp, (&doc, &other), &doc).unwrap(), Some(()));
        STEP_IN.set(None);
        assert_eq!([&doc, &tmp, &beside].map(|path| read(path)), ["stranger", "", "ours"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 文件夹盖文件、改成同一个文件的另一个名字，做到一半，上层文件夹给人挪走了（另一个 Windows 程序也行）：没成的，两个名字都在
    /// 原来的叫法上；改过去了的，答成，拿走的那份照样删掉。哪样都不剩怪名字（真 Windows Server 2025 也没有丢的、答错的）
    #[test]
    fn nothing_stays_hidden_when_the_folder_goes_away() {
        use std::os::unix::fs::MetadataExt;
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
            let (seen, untold, old) = (live.look(&from).unwrap(), Untold::new(None), to.metadata().unwrap());
            let (here, gone) = (at.clone(), there.clone());
            STEP_IN.set(Some(Box::new(move |step| {
                (step == when).then(|| std::fs::rename(&here, &gone).unwrap());
            })));
            let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || None };
            let answer = if folder {
                rename(who, &from, &to, Onto::File((old.dev(), old.ino())))
            } else {
                let other = live.look(&to).unwrap();
                take_place_of(who, &from, (&to, &other), &to)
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
        let old = held_open(&old).unwrap().file();
        assert_eq!(rename(who, &tmp, &doc, Onto::File(old)).unwrap(), None);
        let left = [&tmp, &doc].map(|path| std::fs::read_to_string(path).unwrap());
        assert_eq!((list(&root), left), (vec!["doc".into(), "tmp".into()], ["ours".into(), "newest".into()]));
        std::fs::remove_dir_all(&root).unwrap();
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
                Onto::File(Metadata::direct(&doc).unwrap().file())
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
        keep_covered(&under, (&to).into());
        keep_covered(&under, (&to).into());
        assert_eq!(list(&root), ["doc (2).txt", "doc (3).txt"]);
        assert_eq!(std::fs::read_to_string(root.join("doc (3).txt")).unwrap(), "old");
        // 盖掉的是符号链接：放回来的还是链接，不是那头的内容
        let link = root.join("link");
        std::os::unix::fs::symlink("doc.txt", &link).unwrap();
        let under = nolinks::open_itself(&link).unwrap();
        std::fs::remove_file(&link).unwrap();
        keep_covered(&under, (&link).into());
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

    /// 谁都不知道开到了哪个文件的才一步动手：程序自己开的（多一样读属性）、问过的、现成的、开了一会儿的都不算
    #[test]
    fn only_an_opening_nobody_knows_of_acts_in_one_step() {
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
