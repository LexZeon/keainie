// SPDX-License-Identifier: LGPL-2.1-or-later
//! 一个打开认的是文件的哪个名字，那个名字现在在哪，能不能动它。
//!
//! Windows 的句柄跟着打开时的那个名字走：改名、挪走都跟着，删、改名动的是它；它没了就是没了，文件还有别的名字也不拿来充数
//! （真 Windows Server 2025）。Mac 只给一个 fd，fd 认的是文件，不认名字，所以这里自己记。删错了丢的是用户的文件，规矩是：
//!
//! 1. **名字是「哪个文件夹里的哪一项」**，不是路径，也不是文件。路径只是当时怎么走到它的：同一条路径上后来放的可以是别的文件，
//!    也可以是同一个文件的另一个名字。
//! 2. **没有凭据就当不知道，什么都不动、答错误码**（[`Table::find`] 答 None）。同一个文件、同一条路径都不算凭据。算的只有四样：
//!    - 号：名字自己的号对得上（`man getattrlist` 的 ATTR_CMNEXT_LINKID）。有的一律先比号；HFS+ 问来的号先核对过才算（[`Live::sure`]）；
//!    - 没动过：从记下起，Mac 说这个文件没有名字被删、被改（`man kqueue` 的 NOTE_DELETE、NOTE_RENAME）：还是原来文件夹里的那一项；
//!    - 只此一个：记的时候、现在都只有一个名字，中间没有多过、少过（NOTE_LINK）：现在的那个就是它，挪到哪都是（F_GETPATH）；
//!    - 时间：加进文件夹的时间一样（ATTR_CMN_ADDEDTIME；同一个文件夹里改名不变，后来加的名字只会更晚）。只有 APFS 的算，HFS+ 的不行。
//! 3. **一条路径上的事一次问全**（[`look`]：是哪个文件、有几个名字、这个名字的号和时间）。分两次问，中间别人删了另一个名字，拼出来的
//!    就是「几个名字、没有号」，什么凭据都不剩。认准一次就重新记一次，以后的变化从这时算起：Mac 会换号，APFS 上文件从一个名字变几个、
//!    从几个变一个，号都换新的（本机量过）。
//! 4. **打开和记名字是一件事，以盯上以后看的那一眼为准**（[`note`]、[`Table::enter`]）：那时路径上就是开到的文件，等于那一刻才开的；
//!    不是（刚被改了名、删了、换掉了）就当没开过，从头再来：真 Windows 上打开也只落在改名以前或者以后，没有「开到了却不知道是哪个名字」。
//!    自己刚建的不能重来（[`Through::Made`]）。
//! 5. **没要 DELETE 权限的打开不记名字**（除非文件有几个名字）：它自己动不了名字，问到它叫什么时答得出就行，不能拿那个答案去删、改名。
//! 6. **两个打开是不是同一个名字，也要凭据**：先认准原来那个现在在哪，再看是不是同一项。认不准的各记各的。
//! 7. **没有固定文件号的盘**（FAT32、exFAT：ATTR_VOL_CAPABILITIES 没有 VOL_CAP_FMT_PERSISTENTOBJECTIDS）：号跟着文件的内容放在哪走，
//!    清空、写头一个字节都会变，空出来的号马上给别的文件用。所以号只拿来当场比，账按打开时的路径记（[`Table::place`]）。
//!    删了还开着的：文件占着自己的号，FAT32 的文件夹不占，下一个新建的文件夹就拿到同一个号（本机量过）。听到过名字被删的
//!    （只改大小写也这样说），号一样还不算，要两头是 Mac 里的同一个（[`same_open`]）。
//! 8. **路径都是真正的位置**，一路上没有符号链接：记的时候解开（[`named`]），以后照着看的、动的都不许有（[`super::nolinks`]）。
//!    路上给人换成了链接的看着就是没有了，靠别的凭据找。不然看到的是链接那头的：同一个文件在那边也有名字的话，删掉的就是那边的。
//! 9. **动手**（删、改名、换成另一个名字）见 [`super::moves`]。

use super::lent::Loan;
use super::moves::Untold;
use super::nolinks::{self, Metadata, Spot};
use super::status_of;
use crate::shared::{Mark, Proof};
use base_nt::Status;
use std::ffi::OsString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirEntryExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

mod others;

/// 文件站着不动，连着几回没认到它的名字才算没了
#[cfg(not(test))]
fn misses() -> u32 {
    3
}

#[cfg(test)]
thread_local! {
    /// 改成 1，「正被改名的不算扑空」坏了马上看得见：三回里回回碰上的，快的机器上四万次才一次
    pub(super) static MISSES: std::cell::Cell<u32> = const { std::cell::Cell::new(3) };
}

#[cfg(test)]
fn misses() -> u32 {
    MISSES.get()
}

pub(crate) use others::to_be_deleted;
pub(super) use others::{moved_since, moves, moving};

/// 账上的一个文件：设备号、inode。没有固定文件号的盘上后一半是照路径算的（[`Table::place`]）
pub(crate) type Id = (u64, u64);

/// 设成关掉时删除、还开着的名字有几个：0 的时候按名字找不用去拿 [`OPEN_FILES`] 的锁
pub(super) static DOOMED: AtomicUsize = AtomicUsize::new(0);

/// 因为关掉时删除删过几次（Codex T-290）：按名字找的前后各看一次，变了就是中间有文件被删了，要再看一次
pub(super) static GONE: AtomicU64 = AtomicU64::new(0);

/// 这个进程开着的盘上的文件（ADR 0241）：开着的文件不能被改名盖掉（NtSetInformationFile/rename_replace_open）。
/// 别的进程开着的在几个进程共用的表里（[`others`]）
static OPEN_FILES: Mutex<Table> = Mutex::new(Table {
    ears: &EARS,
    files: std::collections::BTreeMap::new(),
    watched: std::collections::BTreeMap::new(),
    early: std::collections::BTreeMap::new(),
});

pub(super) fn open_files() -> MutexGuard<'static, Table> {
    OPEN_FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 几个：头一个就放在这里，第二个起才另外分配。反复开关同一个文件时表项每次重建，用 `Vec` 每次多分配一次内存，
/// 成对量开再关慢 1.5%（ADR 0254）
#[derive(Debug)]
struct Few<T> {
    first: Option<T>,
    more: Vec<T>,
}

impl<T> Default for Few<T> {
    fn default() -> Few<T> {
        Few { first: None, more: Vec::new() }
    }
}

impl<T> Few<T> {
    fn iter(&self) -> impl Iterator<Item = &T> {
        self.first.iter().chain(&self.more)
    }
    fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.first.iter_mut().chain(self.more.iter_mut())
    }
    fn len(&self) -> usize {
        usize::from(self.first.is_some()) + self.more.len()
    }
    fn get(&self, at: usize) -> Option<&T> {
        self.iter().nth(at)
    }
    fn get_mut(&mut self, at: usize) -> Option<&mut T> {
        self.iter_mut().nth(at)
    }
    /// 加一个，返回第几个
    fn push(&mut self, one: T) -> usize {
        if self.first.is_none() {
            self.first = Some(one);
            0
        } else {
            self.more.push(one);
            self.more.len()
        }
    }
}

impl Few<RawFd> {
    fn remove(&mut self, fd: RawFd) {
        if self.first == Some(fd) {
            self.first = self.more.pop();
        } else {
            self.more.retain(|one| *one != fd);
        }
    }
}

/// 一个文件开着哪些，经哪几个名字开的（ADR 0249、0254）
#[derive(Debug, Default)]
pub(super) struct Opens {
    /// 经这个进程开着的几个 fd。关之前先从这里拿掉，拿着锁时都是开着的
    fds: Few<RawFd>,
    /// 删除挂在名字上（第五十三批 /dispose2_link_*）：经 x 开的设了删除，按名字找 x 答 C0000056，经 y 开的看不到待删，
    /// 经 x 开的最后一个关了 x 就没了。只有一个名字的文件只有一条，和以前记在文件上一样
    /// （哪个有 DELETE 权限的打开都能设、能取消，最后一个关了才删，/dispose_other_open 的 mid）
    links: Few<Link>,
    /// 盘有固定的文件号
    steady: bool,
    folder: bool,
    /// 没有固定文件号的盘上用：账上的位置不是照它现在的路径算的（改过名、来的时候位置给别的占着），得比号才认得出（[`Table::near`]）
    astray: bool,
    /// 没有固定文件号的盘上用：听到过名字被删，号一样还不算（规矩 7）
    deleted: bool,
    /// 有几个 fd 在 [`Ears`] 上盯着
    watching: usize,
}

/// 文件的一个名字：经它开着几个，设成了关掉时删除没有
#[derive(Debug)]
struct Link {
    kept: Kept,
    count: usize,
    doomed: bool,
    /// 名字已经删了（照 POSIX 删的那个打开先关了、或者经它开的都关了而文件还有别的名字开着）：经它开的还看得到正在删
    /// （第五十三批 /dispose2_cancel_reset 的 afterA），关的时候不再按路径删一次——那时同名的可能已经是别的文件了
    gone: bool,
    /// 和第几条并成一条了（[`Table::merge`]）
    into: Option<usize>,
    /// 不止一个打开经过它
    shared: bool,
    /// 其中带 FILE_DELETE_ON_CLOSE 开的：关了就设成删除，进程没关它们就结束的也要删（[`Table::finish`]）。
    leaving: Vec<Leaving>,
    /// 几个进程共用的表里记着的
    told: others::Told,
}

/// 一个带 FILE_DELETE_ON_CLOSE 开的
#[derive(Debug)]
struct Leaving {
    fd: RawFd,
    /// 句柄交给过别的进程的，这个文件对象的号（[`super::lent`]）
    loan: Option<Loan>,
    /// 后来说了不算（第 64 类单给 FILE_DISPOSITION_ON_CLOSE）：关了文件留着
    kept: bool,
}

/// 经哪个名字开的
#[derive(Debug)]
enum Kept {
    /// 没记：没要 DELETE 权限，开的时候（记着是几时，[`Mark::Alone`]）只有一个名字
    Unnamed(u64),
    /// 不知道是哪个，或者开到的时候名字就换了。留着叫什么，只给问名字的用
    Lost(PathBuf),
    Named(Name),
}

/// 记下的一个名字和认它的凭据（规矩 2）
#[derive(Debug, Clone)]
pub(super) struct Name {
    path: PathBuf,
    /// 在哪个文件夹里（inode）
    folder: u64,
    /// 名字自己的号；文件只有一个名字时多半没有
    own: Option<u64>,
    /// 加进文件夹的时间，当得了凭据的才记（[`Seen::telling`]）
    added: Option<Time>,
    /// 记的时候只有一个名字
    single: bool,
    /// 路径最后一段是照盘上写的（[`Seen::spelled`]）
    spelled: bool,
    /// 从记下起 Mac 说过的（NOTE_*）；没盯着的是 None
    since: Option<u32>,
}

/// 秒、纳秒
type Time = (i64, i64);

fn nanos((seconds, nanos): Time) -> u64 {
    (seconds as u64).wrapping_mul(1_000_000_000).wrapping_add(nanos as u64)
}

fn time_of(nanos: u64) -> Time {
    ((nanos / 1_000_000_000) as i64, (nanos % 1_000_000_000) as i64)
}

/// 现在，1970 年以来的纳秒
pub(super) fn now() -> u64 {
    std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_nanos() as u64)
}

/// 换成别的进程也认得的凭据。`only`：只有一个名字的，它的文件夹（inode）和路径
fn proof(steady: bool, own: Option<u64>, added: Option<Time>, only: Option<(u64, &Path)>) -> Proof {
    let place =
        |folder: u64, path: &Path| number_of(Path::new(path.file_name().unwrap_or_default()), (folder as i64, 0));
    let mark = match (added, only) {
        // 没有硬链接，同一个文件就是同一个名字
        _ if !steady => Mark::Only(0),
        (Some(added), _) => Mark::Added(nanos(added)),
        (None, Some((folder, path))) => Mark::Only(place(folder, path) >> 2),
        (None, None) => Mark::None,
    };
    Proof { own, mark }
}

/// 同一个文件的两份凭据说得出是不是同一个名字：都有时间的看时间，不然看号（和 [`Proof::same`] 一样）；说不出的 None
fn told_apart(added: Option<(Time, Time)>, own: Option<(u64, u64)>) -> Option<bool> {
    added.map(|(a, b)| a == b).or_else(|| own.map(|(a, b)| a == b))
}

/// 没记名字的打开（[`Kept::Unnamed`]）的凭据
fn unnamed(steady: bool, then: u64) -> Proof {
    Proof { own: None, mark: if steady { Mark::Alone(then) } else { Mark::Only(0) } }
}

/// 一条路径上现在的是什么，一次 `getattrlist` 问来的（不跟符号链接，规矩 8）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Seen {
    /// 设备号、inode
    file: (u64, u64),
    symlink: bool,
    folder: u64,
    own: Option<u64>,
    added: Option<Time>,
    /// 这个文件有几个名字（[`names`]）
    names: u64,
    /// 盘上的名字就是这么写的，连大小写。Mac 报给盯着文件夹的照动名字的人怎么写，和盘上的不一样就配不上
    spelled: bool,
}

/// 一个开着的文件此刻
#[derive(Clone, Copy)]
pub(super) struct Live {
    fd: RawFd,
    file: (u64, u64),
    steady: bool,
    /// 号一样还不算（规矩 7）
    doubt: bool,
    pub(super) folder: bool,
    /// 有几个名字
    names: u64,
}

impl Seen {
    /// 见 [`Live::same`]
    fn same(&self, before: &Seen) -> bool {
        self.own == before.own && (self.names <= 1) == (before.names <= 1)
    }

    /// 在的文件夹就是 `folder`。几个名字又分不出号的（符号链接）Mac 答的可能是另一个名字的文件夹：说不准，当不是
    pub(super) fn is_in(&self, folder: &Metadata) -> bool {
        self.folder == folder.ino() && self.file.0 == folder.dev() && (self.own.is_some() || self.names <= 1)
    }

    /// 加进来的时间当得了凭据的：每个名字各有各的、分得出是哪个的（几个名字的符号链接 Mac 只答一个），以后加的名字不会一样。
    /// APFS 的精确到纳秒，是这样；HFS+ 的只到秒，新加的硬链接还把原来那个的时间抄过去（本机量过），当不了
    fn telling(&self) -> Option<Time> {
        self.added.filter(|&(_, nano)| nano != 0 && (self.own.is_some() || self.names <= 1))
    }

    /// 在 `path` 上看到的这一项，别的进程也认得的凭据
    fn proof(&self, path: &Path, steady: bool) -> Proof {
        proof(steady, self.own, self.telling(), (self.names <= 1).then_some((self.folder, path)))
    }

    /// `path` 上这一项在哪个文件夹里。几个名字又分不出号的（符号链接），Mac 答的可能是另一个名字的文件夹（本机量过），照路径的上一层问
    fn folder_of<'a>(&self, at: impl Into<Spot<'a>>) -> u64 {
        self.told_folder().unwrap_or_else(|| at.into().parent().unwrap_or(0))
    }

    /// 这一眼就说得准在哪个文件夹里的
    fn told_folder(&self) -> Option<u64> {
        (self.own.is_some() || self.names <= 1).then_some(self.folder)
    }
}

/// 一个文件有几个名字：普通文件是链接数；文件夹在 Mac 上的链接数是另一回事（数的是里面的文件夹），文件夹没有硬链接，算一个
pub(super) fn names(mode: u32, nlink: u64) -> u64 {
    if mode & u32::from(libc::S_IFMT) == u32::from(libc::S_IFDIR) {
        1
    } else {
        nlink
    }
}

impl Live {
    pub(super) fn of(fd: RawFd, steady: bool) -> Option<Live> {
        Some(Live::from(fd, &stat(fd)?, steady))
    }

    fn from(fd: RawFd, stat: &libc::stat, steady: bool) -> Live {
        Live {
            fd,
            file: (stat.st_dev as u64, stat.st_ino),
            steady,
            doubt: false,
            folder: stat.st_mode & libc::S_IFMT == libc::S_IFDIR,
            names: names(u32::from(stat.st_mode), u64::from(stat.st_nlink)),
        }
    }

    /// `path` 上的就是这个文件：上面是什么；不是的 None。没有固定文件号的盘上号随时会变：前后各问一次自己的，一样才算数
    pub(super) fn look<'a>(&self, path: impl Into<Spot<'a>>) -> Option<Seen> {
        let at = path.into();
        if self.steady {
            return look(at).filter(|seen| seen.file == self.file).map(|seen| self.sure(at, seen));
        }
        for _ in 0..3 {
            let before = Live::of(self.fd, false)?.file;
            let seen = look(at)?;
            if Live::of(self.fd, false)?.file == before {
                let same = seen.file == before && (!self.doubt || same_open(self.fd, at) == Some(true));
                return same.then_some(seen);
            }
        }
        None
    }

    /// swap.c、Mac 的 openat。认完名字以后父目录可能已被对换，开着它再从里面核对，
    /// 改名要对上那一项，建硬链接只需对上文件。核对不过就从头认，不能退回旧路径。
    pub(super) fn parent(&self, path: &Path, seen: Option<&Seen>) -> Option<OwnedFd> {
        let folder = nolinks::folder_at(libc::AT_FDCWD, path.parent()?, true).ok()?;
        let at = Spot { folder: folder.as_raw_fd(), path };
        let now = self.look(at)?;
        seen.is_none_or(|before| now.same(before) && now.folder == before.folder).then_some(folder)
    }

    /// Apple kqueue(2)。覆盖时借源描述符听改名，不能另按名字开到后来换入的稿件。
    pub(super) fn source_fd(&self) -> RawFd {
        self.fd
    }

    /// 在的盘有没有固定的文件号
    pub(super) fn is_steady(&self) -> bool {
        self.steady
    }

    pub(super) fn is_folder(&self) -> bool {
        self.folder
    }

    /// `path` 上的就是这个文件
    pub(super) fn holds<'a>(&self, path: impl Into<Spot<'a>>) -> bool {
        self.look(path).is_some()
    }

    /// `path` 上的就是这个文件，还是 `before` 那一项（刚才看到的，后来只改过名）：名字自己的号一样，仍旧是只此一个、不止一个。
    /// 有号的没了号（几个名字变成了一个，剩下的不一定是它）、换了号的都不是，从头再认
    pub(super) fn same<'a>(&self, path: impl Into<Spot<'a>>, before: &Seen) -> bool {
        self.look(path).is_some_and(|now| now.same(before))
    }

    /// `path` 上的就是这个文件的，答盘上的名字是不是就照 `path` 写的，连大小写
    pub(super) fn spelled<'a>(&self, path: impl Into<Spot<'a>>) -> Option<bool> {
        self.look(path).map(|now| now.spelled)
    }

    /// [`Live::same`]，中间只在同一个文件夹里改过名、没换过位的：加进来的时间说得出的也要一样。只此一个的文件没有号，
    /// 别人新加一个名字、删了原来的、再改成原来的叫法，只有时间认得出
    pub(super) fn same_age<'a>(&self, path: impl Into<Spot<'a>>, before: &Seen) -> bool {
        self.look(path).is_some_and(|now| {
            now.same(before) && before.telling().zip(now.telling()).is_none_or(|(before, now)| before == now)
        })
    }

    /// 核对名字自己的号：按号找过去得是这个文件夹里的这个名字，再问一次还得一样；对不上的当没有号。
    /// HFS+ 偶尔把同一个文件别的名字的号答过来，接着再问还是错的，按号找过一次才对（本机量过，几百回里一回）；照着它删，
    /// 删掉的是别的名字。
    /// APFS（时间精确到纳秒的）不用，一次核对要多问四回：旁边有人删、建的时候号也会答错，认的时候先看时间（[`Proof::same`]）
    fn sure(&self, at: Spot, seen: Seen) -> Seen {
        let named = |there: &Path| match (there.file_name()?.to_str()?, at.path.file_name()?.to_str()?) {
            (a, b) if a.is_ascii() && b.is_ascii() => Some(a.eq_ignore_ascii_case(b)),
            // 别的字怎么算一样说不准（é 有两种写法），靠下面再问的那一次
            (a, b) => Some(!a.is_ascii() && !b.is_ascii()),
        };
        if seen.added.is_some_and(|(_, nano)| nano != 0) {
            return seen;
        }
        let mut last = seen;
        for _ in 0..4 {
            let Some(own) = last.own else { return last };
            let there = path_by_id(self.fd, own).ok();
            let there =
                there.is_some_and(|there| named(&there) == Some(true) && Spot::from(&there).parent() == at.parent());
            match look(at) {
                Some(again) if again == last && there => return last,
                Some(again) if again.file == last.file => last = again,
                _ => break,
            }
        }
        Seen { own: None, added: None, ..last }
    }

    /// 两条路径上的（都是这个文件）是不是同一项；说不准的 None
    fn same_entry(a: (&Path, &Seen), b: (Spot, &Seen)) -> Option<bool> {
        if let Some(same) = told_apart(a.1.telling().zip(b.1.telling()), a.1.own.zip(b.1.own)) {
            return Some(same);
        }
        // 两眼中间名字的个数变了的，说不准
        if a.1.names != b.1.names {
            return None;
        }
        if a.1.names <= 1 {
            return Some(true);
        }
        if a.1.folder_of(a.0) != b.1.folder_of(b.0) {
            return Some(false);
        }
        let folder = a.0.parent()?;
        let (a, b) = (a.0.file_name()?.to_str()?, b.0.path.file_name()?.to_str()?);
        if a == b {
            return Some(true);
        }
        // 盘怎么算两个名字一样，只有英文字母的说得准（é 有两种写法，APFS 上是同一个名字）
        match (a.is_ascii() && b.is_ascii(), a.eq_ignore_ascii_case(b)) {
            (true, false) => Some(false),
            (true, true) => Some(super::ignores_case(folder)),
            (false, _) => None,
        }
    }

    /// 记下 `path` 上的这一项。`before` 是认它用的那一份
    /// 几个名字又分不出号的，是照文件夹没变认出来的（规矩 2 的「没动过」）：还在 `before` 那个文件夹里。照路径再问，文件夹正给人换走就问到别的上去了
    fn stamp(path: PathBuf, seen: &Seen, watched: bool, before: Option<&Name>) -> Name {
        let folder = seen.told_folder().or(before.map(|before| before.folder)).unwrap_or_else(|| seen.folder_of(&path));
        Live::stamp_in(folder, path, seen, watched, before)
    }

    /// [`Live::stamp`]，在哪个文件夹里已经知道的
    fn stamp_in(folder: u64, path: PathBuf, seen: &Seen, watched: bool, before: Option<&Name>) -> Name {
        Name {
            folder,
            own: seen.own,
            // 这回的当不了凭据：留着原来的，以后加的名字照样只会更晚
            added: seen.telling().or_else(|| before?.added),
            single: seen.names <= 1,
            spelled: seen.spelled,
            since: watched.then_some(0),
            path,
        }
    }
}

impl Link {
    /// 凭据，别的进程也认得的。没记名字的，别的进程给它搬过家（[`Table::catch_up`]），照那边替它换的
    fn proof(&self, steady: bool) -> Proof {
        match &self.kept {
            Kept::Named(name) => name.proof(steady),
            Kept::Unnamed(then) => self.told.moved().unwrap_or(unnamed(steady, *then)),
            Kept::Lost(_) => Proof::default(),
        }
    }
}

impl Name {
    /// 不记进账里的（管道文件这些，不是盘上的普通文件）：`fd` 是经 `path` 开的，记下来自己留着
    pub(super) fn alone(fd: RawFd, path: &Path, direct: bool) -> Option<Name> {
        let live = Live::of(fd, false)?;
        let path = if direct { path.to_path_buf() } else { super::real_name(path) };
        let seen = live.look(&path)?;
        Some(Live::stamp(path, &seen, false, None))
    }

    /// 删掉 [`Name::alone`] 记下的，没了的、认不准的不动
    pub(super) fn remove_alone(&self, fd: RawFd) {
        let Some(live) = Live::of(fd, false) else { return };
        if let Some((path, _)) = self.find(&live) {
            super::moves::remove_alone(&path, &live);
        }
    }

    /// 这个名字现在在哪（规矩 2）；认不准的 None
    fn find(&self, live: &Live) -> Option<(PathBuf, Seen)> {
        if live.names == 0 {
            return None;
        }
        let on = |path: PathBuf, sure: &dyn Fn(&Path, &Seen) -> bool| {
            let seen = live.look(&path)?;
            sure(&path, &seen).then_some((path, seen))
        };
        let only = |_: &Path, seen: &Seen| seen.names <= 1;
        let me = self.proof(live.steady);
        let mine = |path: &Path, seen: &Seen| seen.proof(path, live.steady).same(&me);
        // 号。APFS 上文件只剩一个名字时路径上问到的号换成了 inode，原来的号还认得到，直到它再改名；刚没了的那一刻，Mac 偶尔把
        // 剩下的另一个名字答过来（本机量过：旁边一直删、建的时候，二十万回里一百多回），所以找到了还要对上凭据
        if let Some(own) = self.own {
            let by_id = || on(path_by_id(live.fd, own).ok()?, &mine);
            // 只剩一个的先问 Mac：名字怎么写的（大小写）照现在的
            let last = || on(fd_path(live.fd).ok().filter(|_| live.names <= 1)?, &mine);
            if let Some(found) = last().or_else(|| on(self.path.clone(), &mine)).or_else(by_id) {
                return Some(found);
            }
        }
        if let Some(since) = self.since {
            let not = |what: u32| since & what == 0;
            // 只此一个。文件夹没有第二个名字，它的 NOTE_LINK 说的是里面多了、少了文件夹
            if self.single && live.names <= 1 && (live.folder || not(libc::NOTE_LINK)) {
                if let Some(found) = fd_path(live.fd).ok().and_then(|path| on(path, &only)) {
                    return Some(found);
                }
            }
            // 没动过。文件夹自己可能改了名
            if not(libc::NOTE_DELETE | libc::NOTE_RENAME) {
                let here = |path: &Path, seen: &Seen| seen.folder_of(path) == self.folder;
                if let Some(found) = on(self.path.clone(), &here).or_else(|| self.in_its_folder(live)) {
                    return Some(found);
                }
            }
        }
        // 时间
        self.added?;
        let now = fd_path(live.fd).ok();
        now.clone().and_then(|path| on(path, &mine)).or_else(|| {
            // 同一个文件夹里改名时间不变，翻一遍一定找得到；别的底座进程搬走的（[`Table::catch_up`]），看文件现在的名字在哪个文件夹
            let up = |path: &Path| path.parent().map(Path::to_path_buf);
            let folder = path_by_id(live.fd, self.folder).ok().or_else(|| up(&self.path));
            let another = now.as_deref().and_then(up).filter(|now| Some(now) != folder.as_ref());
            [folder, another].into_iter().flatten().find_map(|folder| {
                let here = folder.read_dir().ok()?.flatten().filter(|entry| entry.ino() == live.file.1);
                here.map(|entry| entry.path()).find_map(|path| on(path, &mine))
            })
        })
    }

    /// 文件夹改了名，名字还在它里面。先开着文件夹、核对过是它，再在里面看：照它的路径看，问到路径以后它又给人换走就扑空了。
    /// HFS+ 上没有别的凭据，扑空三回就当名字没了（两个文件夹不停对换，几万回里碰上一回，`swap.c`）
    fn in_its_folder(&self, live: &Live) -> Option<(PathBuf, Seen)> {
        let name = self.path.file_name()?;
        for _ in 0..64 {
            let path = path_by_id(live.fd, self.folder).ok()?;
            // 开的时候已经换走了的（开不到、开到的是另一个），再问一次在哪
            let Ok(folder) = nolinks::folder_at(libc::AT_FDCWD, &path, true) else { continue };
            if stat(folder.as_raw_fd())
                .is_none_or(|there| (there.st_dev as u64, there.st_ino) != (live.file.0, self.folder))
            {
                continue;
            }
            let path = path.join(name);
            let seen = live.look(Spot { folder: folder.as_raw_fd(), path: &path })?;
            return Some((path, seen));
        }
        None
    }

    /// 别的进程也认得的凭据
    fn proof(&self, steady: bool) -> Proof {
        proof(steady, self.own, self.added, self.single.then_some((self.folder, &self.path)))
    }

    /// 记的那一眼看到的，只此一个名字、照盘上写的；从那以后 Mac 说过什么的答 None
    fn untouched(&self, file: Id) -> Option<Seen> {
        let Name { folder, own, added, .. } = *self;
        let seen = Seen { file, symlink: false, folder, own, added, names: 1, spelled: true };
        (self.single && self.spelled && self.since == Some(0)).then_some(seen)
    }

    /// 和刚看过的 `new` 是不是同一项，不用再问 Mac 就知道的；说不准的 None
    fn same(&self, new: &Name) -> Option<bool> {
        if told_apart(self.added.zip(new.added), self.own.zip(new.own)) == Some(true) {
            return Some(true);
        }
        // 没有名字动过：原来那一项还在原来的地方
        (self.since == Some(0) && self.folder == new.folder && self.path == new.path).then_some(true)
    }
}

impl Opens {
    /// 开着的就是 `fd` 那个文件（没有固定文件号的盘上比）；`was` 是刚才问到的 `fd` 的号
    fn is(&self, fd: RawFd, was: (u64, u64)) -> bool {
        let same = |other| same_number(other, fd, was) && (!self.deleted || same_vnode(other, fd) == Some(true));
        self.fds.first.is_some_and(same)
    }
}

/// 改一个名字的「设成关掉时删除」：[`DOOMED`] 跟着改
fn set_doomed(link: &mut Link, doomed: bool) {
    if link.doomed != doomed {
        link.doomed = doomed;
        if doomed {
            DOOMED.fetch_add(1, Ordering::AcqRel);
        } else {
            DOOMED.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// 交给别的进程的凭据：那边只有一个 fd，不知道经哪个名字开的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handed {
    /// 名字自己的号（ATTR_CMNEXT_LINKID）
    pub own: Option<u64>,
    /// 加进文件夹的时间：秒、纳秒
    pub added: Option<(i64, i64)>,
    /// 路径算出来的数（[`number_of`]）。HFS+ 上只有一个名字的，上面两样都没有：在原来的路径上、还是只有一个名字的才是它
    pub place: u64,
}

impl Handed {
    fn of(name: &Name) -> Handed {
        Handed { own: name.own, added: name.added, place: place_of(&name.path) }
    }

    /// 交过来的这个名字在哪；交的路上变得认不出了的 None
    pub(super) fn find(&self, fd: RawFd) -> Option<PathBuf> {
        let live = Live::of(fd, false)?;
        let path = match self.own {
            Some(own) => path_by_id(fd, own).ok()?,
            None => fd_path(fd).ok()?,
        };
        let seen = live.look(&path)?;
        let there = Handed { own: seen.own, added: seen.telling(), place: place_of(&path) };
        // 几个名字又分不出号的，说不准是哪个
        let told = seen.own.is_some() || seen.names <= 1;
        // 没有硬链接的盘上，文件从头到尾只有一个名字
        let mine = !steady(fd, live.file.0) || told && self.proof().same(&there.proof());
        mine.then_some(path)
    }

    fn proof(&self) -> Proof {
        let mark = match (self.added, self.own) {
            (Some(added), _) => Mark::Added(nanos(added)),
            (None, None) => Mark::Only(self.place >> 2),
            (None, Some(_)) => Mark::None,
        };
        Proof { own: self.own, mark }
    }
}

/// 路径走到的地方（上层的链接都解开）算出来的数
fn place_of(path: &Path) -> u64 {
    let real = || Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?));
    number_of(&real().unwrap_or_else(|| path.to_path_buf()), (0, 0))
}

/// 经什么开的
pub(super) enum Through {
    /// 这条路径。`direct`：是真正的位置（规矩 8）
    Path { path: PathBuf, direct: bool },
    /// 自己刚在这条路径上建的
    Made { path: PathBuf, direct: bool },
    /// 开着的文件夹里叫这个名字的，`made` 是自己刚在里面建的。文件夹可能正给人改名：名字在它里面看，记的路径看的时候再问它
    Inside { folder: super::Within, name: OsString, made: bool },
    /// 现成的 fd，没说经哪个名字开的：只有一个名字的就是它
    Only,
    /// 说不准是哪个
    Lost,
}

impl Through {
    /// 经真正的位置
    pub(super) fn real(path: PathBuf) -> Through {
        Through::Path { path, direct: true }
    }
}

/// 刚打开、看过名字，还没进账的（规矩 4）。要问 Mac 的都在这里问完，进账时拿着锁不用再等：几条线程一起开文件不排长队
pub(super) struct Noted {
    fd: RawFd,
    file: (u64, u64),
    steady: bool,
    folder: bool,
    /// 没有固定文件号的盘上，账上的位置：打开时的路径算出来的（[`number_of`]）
    place: u64,
    names: u64,
    kept: Kept,
    /// 盯上了
    told: bool,
    /// 要了 DELETE 权限：会按名字删、改名
    deletes: bool,
}

/// 刚打开的 `fd` 是经哪个名字开的（`stat` 是 `then` 以后问的）；路径上已经不是它的答 None，要重新打开
pub(super) fn note(
    ears: &Ears,
    fd: RawFd,
    (stat, then): (&libc::stat, u64),
    steady: bool,
    through: &Through,
    deletes: bool,
) -> Option<Noted> {
    let live = Live::from(fd, stat, steady);
    let born = (stat.st_birthtime, stat.st_birthtime_nsec);
    let place = if steady { 0 } else { fd_path(fd).map_or(live.file.1, |path| now_at(live.file.0, &path, born)) };
    // 先盯上再看名字：看的时候变了也听得到
    let told = (deletes || !steady) && ears.watch(fd);
    // 盘上记的时间只到秒的（HFS+），几时开的说明不了什么：把名字记清楚
    let coarse = steady && stat.st_ctime_nsec == 0;
    let kept = if deletes || live.names > 1 || coarse {
        named(live, through, told)?
    } else {
        // 钟往回拨过的，名字倒像是以后才加的：它不会比文件最后一次改状态还晚（加名字、改名都算，本机量过）
        Kept::Unnamed(then.max(nanos((stat.st_ctime, stat.st_ctime_nsec))))
    };
    Some(Noted { fd, file: live.file, steady, folder: live.folder, place, names: live.names, kept, told, deletes })
}

/// 看一眼 `live` 是经哪个名字开的；路径上已经不是它的答 None。路径最后是符号链接、开的是那头的，名字是那头的：
/// 按名字删、改名，拿链接的名字会动错东西
fn named(live: Live, through: &Through, told: bool) -> Option<Kept> {
    let on = |path: PathBuf| live.look(&path).map(|seen| Kept::Named(Live::stamp(path, &seen, told, None)));
    let lost =
        |path: Option<&Path>| Kept::Lost(path.map_or_else(|| fd_path(live.fd).unwrap_or_default(), Path::to_path_buf));
    // 不是真正的位置的：先当是，路上有链接的解开再看，最后一段是链接、开的是那头的再跟过去
    let given = |path: &Path, direct: bool| {
        let settled = || on(nolinks::settled(path)).or_else(|| on(super::real_name(path)));
        on(path.to_path_buf()).or_else(|| if direct { None } else { settled() })
    };
    match through {
        Through::Inside { folder, name, made: new } => {
            let path = || folder.path().ok().map(|folder| folder.join(name));
            let look = || {
                let path = path()?;
                let at = Spot { folder: folder.as_raw_fd(), path: &path };
                let seen = live.look(at)?;
                Some(Kept::Named(Live::stamp_in(seen.folder_of(at), path, &seen, told, None)))
            };
            let new = || new.then(|| made(live, told).unwrap_or_else(|| lost(path().as_deref())));
            look().or_else(new)
        }
        Through::Path { path, direct } => given(path, *direct),
        Through::Made { path, direct } => {
            Some(given(path, *direct).or_else(|| made(live, told)).unwrap_or_else(|| lost(Some(path))))
        }
        Through::Only if live.names <= 1 => {
            let path = fd_path(live.fd).unwrap_or_default();
            Some(on(path.clone()).unwrap_or(Kept::Lost(path)))
        }
        // 几个名字的，Mac 答哪个只能拿来看
        Through::Only | Through::Lost => Some(lost(None)),
    }
}

/// 照 `through` 那条路径现在开到的还是 `fd` 开着的这个（最后是符号链接的，那头也算）
pub(super) fn leads_to(through: &Through, fd: RawFd, steady: bool) -> bool {
    Live::of(fd, steady).is_some_and(|live| named(live, through, false).is_some())
}

/// 自己刚建的 `live` 已经不在建它的地方了：现在的名字还是建的那个（改了名），认得准的才算。
/// APFS 上刚建的加进文件夹的时间就是它的生日，后来加的硬链接、搬到别的文件夹里的都更晚（本机量过）；
/// FAT32、exFAT 没有硬链接，文件从头到尾只有一个名字
fn made(live: Live, told: bool) -> Option<Kept> {
    let path = fd_path(live.fd).ok()?;
    let seen = live.look(&path)?;
    let birth = || {
        let stat = stat(live.fd)?;
        Some((stat.st_birthtime, stat.st_birthtime_nsec))
    };
    let mine = seen.names <= 1 && (!live.steady || seen.telling().is_some_and(|added| birth() == Some(added)));
    mine.then(|| Kept::Named(Live::stamp(path, &seen, told, None)))
}

pub(super) fn stat(fd: RawFd) -> Option<libc::stat> {
    // 安全：fd 是打开的，stat 是自己的内存
    unsafe {
        let mut stat: libc::stat = std::mem::zeroed();
        (libc::fstat(fd, &mut stat) == 0).then_some(stat)
    }
}

/// 开着的文件，和在 [`Ears`] 上盯着的 fd 各是哪个文件的
#[derive(Debug)]
pub(super) struct Table {
    ears: &'static Ears,
    files: std::collections::BTreeMap<Id, Opens>,
    watched: std::collections::BTreeMap<RawFd, Id>,
    /// 盯上了、还没进账的 fd 已经说过的
    early: std::collections::BTreeMap<RawFd, u32>,
}

/// 可以动手了（[`Table::ready`]）
pub(super) struct Ready {
    /// 名字现在在哪
    pub path: PathBuf,
    /// 那上面看到的
    pub seen: Seen,
    /// 文件的别的名字，动完了要 [`Table::resettle`]
    pub others: Vec<(usize, PathBuf)>,
    /// 别的底座进程这时候不动这两个文件夹里的名字
    pub _lock: Option<crate::shared::NameLock<'static>>,
}

impl Table {
    /// 刚打开的 `fd` 在账上是哪个文件；第二个是 [`Opens::astray`]。
    ///
    /// 没有固定文件号的盘（规矩 7）按打开时的路径记，几个进程算出来的一样。那个位置上不是它的，和位置对不上的比号，免得改过名
    /// 就认不出来；都不是的才是新开的，位置给别的文件占着（同一条路径上原来那个删了还开着）就往后挪一个。
    /// 别的进程给上层文件夹改了名、而这里没开着那个文件夹的，听不到：当成新开的，删的时候各算各的
    fn place(&self, fd: RawFd, was: (u64, u64), mut id: Id) -> (Id, bool) {
        if let Some((id, opens)) = self.near(id).find(|(_, opens)| opens.is(fd, was)) {
            return (id, opens.astray);
        }
        let mut astray = false;
        while self.files.contains_key(&id) {
            id.1 = id.1.wrapping_add(1);
            astray = true;
        }
        (id, astray)
    }

    /// 没有固定文件号的盘上，照路径算出来是 `id` 的文件可能是账上的哪几个：在那个位置上的，和位置对不上的。
    /// 不一个个全比：开着几百个文件时，每开一个都要问几百次
    fn near(&self, id: Id) -> impl Iterator<Item = (Id, &Opens)> {
        let astray =
            self.files.range((id.0, 0)..=(id.0, u64::MAX)).filter(move |(at, opens)| opens.astray && **at != id);
        self.files.get_key_value(&id).into_iter().chain(astray).map(|(at, opens)| (*at, opens))
    }

    /// `path` 上现在的是账上的哪个文件；没开着的 None
    pub(super) fn known_at<'a>(&mut self, path: impl Into<Spot<'a>>) -> Option<Id> {
        let path = path.into();
        self.known(path, look(path)?.file)
    }

    /// [`Table::known_at`]，`file` 是刚在 `path` 上看到的
    fn known(&mut self, path: Spot, file: (u64, u64)) -> Option<Id> {
        if self.files.get(&file).is_some_and(|opens| opens.steady) {
            return Some(file);
        }
        // 一个盘上的全有固定的号，或者全没有
        if self.files.range((file.0, 0)..=(file.0, u64::MAX)).next().is_none_or(|(_, opens)| opens.steady) {
            return None;
        }
        self.drain();
        self.near((file.0, number_at(path)?)).map(|(id, _)| id).find(|id| self.holds_now(*id, path))
    }

    /// 记上一个打开，返回是账上的哪个文件、经哪个名字开的（[`Opens::links`] 里的第几条，ADR 0254）。
    /// 看过名字以后又变了的重看一次；路径上已经不是它的答 None，要重新打开（规矩 4）
    pub(super) fn enter(&mut self, noted: Noted, through: &Through) -> io::Result<Option<(Id, usize)>> {
        let fd = noted.fd;
        let Some((id, at, added)) = self.enter_local(noted, through) else { return Ok(None) };
        if !self.mark(id, at) {
            // Server 2025 writing_7_MoveFileEx：不能交出别的进程看不见的打开。还没交出句柄，
            // 只撤这一次的计数和监看，不走关时删除，也不接手别人的待删名（ADR 0398）。
            if let Some(opens) = self.files.get_mut(&id) {
                // 还有别的硬链接开着时整笔账不会删。撤回刚添的末项，不能留下空的别名。
                if added {
                    if at == 0 {
                        opens.links.first = None;
                    } else {
                        opens.links.more.pop();
                    }
                } else if let Some(link) = opens.links.get_mut(at) {
                    link.count = link.count.saturating_sub(1);
                }
            }
            self.untrack(id, fd);
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        Ok(Some((id, at)))
    }

    /// 返回文件、名字下标和这次有没有添一条新名字。到共享登记结束一直拿着本地账的锁。
    fn enter_local(&mut self, noted: Noted, through: &Through) -> Option<(Id, usize, bool)> {
        let Noted { fd, file, steady, folder, place, mut names, mut kept, told, deletes } = noted;
        // 要和账上的比：别的打开早就盯着的，以前说过的先收下
        if told || !steady || names > 1 || self.files.get(&file).is_some_and(|opens| opens.watching != 0) {
            self.drain();
        }
        let mut heard = self.early.remove(&fd);
        let mut said = 0;
        for _ in 0..16 {
            let Some(what) = heard else { break };
            said |= what;
            if !deletes {
                break;
            }
            let live = Live::of(fd, steady)?;
            names = live.names;
            kept = named(live, through, told)?;
            self.drain();
            heard = self.early.remove(&fd);
        }
        // 自己没盯，可是别的打开盯着这个文件：从这一眼起，动过没有也听得到
        if !told && matches!(kept, Kept::Named(_)) && self.files.get(&file).is_some_and(|opens| opens.watching != 0) {
            let live = Live::of(fd, steady)?;
            names = live.names;
            kept = named(live, through, true)?;
        }
        let (id, astray) = if steady { (file, false) } else { self.place(fd, file, (file.0, place)) };
        let opens = self.files.entry(id).or_insert_with(|| Opens { steady, folder, astray, ..Opens::default() });
        opens.astray |= !steady && said != 0;
        opens.deleted |= !steady && said & libc::NOTE_DELETE != 0;
        opens.fds.push(fd);
        if told {
            opens.watching += 1;
            self.watched.insert(fd, id);
        } else if deletes || !steady {
            // 盯不了：没人盯着就再也不能当没动过，位置也说不准
            self.unwatched(id);
        }
        let at = self.same_name(id, fd, &kept, names);
        let added = at.is_none();
        let opens = self.files.get_mut(&id)?;
        let at = match at.and_then(|at| Some((at, opens.links.get_mut(at)?))) {
            Some((at, link)) => {
                // 原来那条一直有人盯着、新的没有的，留着原来的凭据
                let watched = |kept: &Kept| matches!(kept, Kept::Named(name) if name.since.is_some());
                if let (Kept::Unnamed(then), Kept::Unnamed(now)) = (&mut link.kept, &kept) {
                    *then = (*then).max(*now);
                    link.told.stale();
                } else if matches!(kept, Kept::Named(_)) && (watched(&kept) || !watched(&link.kept)) {
                    link.kept = kept;
                }
                link.shared = true;
                at
            }
            None => opens.links.push(Link {
                kept,
                count: 0,
                doomed: false,
                gone: false,
                into: None,
                shared: false,
                leaving: Vec::new(),
                told: others::Told::default(),
            }),
        };
        if let Some(link) = opens.links.get_mut(at) {
            link.count += 1;
        }
        Some((id, at, added))
    }

    /// 账上哪一条和刚开的是同一个名字（规矩 6）。`names` 是刚开的有几个名字
    fn same_name(&mut self, id: Id, fd: RawFd, fresh: &Kept, names: u64) -> Option<usize> {
        let steady = self.files.get(&id)?.steady;
        for at in 0..self.files.get(&id)?.links.len() {
            let link = self.files.get(&id)?.links.get(at)?;
            if link.gone || link.into.is_some() {
                continue;
            }
            let same = match (&link.kept, fresh) {
                // 都没记，开的时候都只有一个名字：就当是它。两个都动不了名字，当错了也只是多挡一会儿
                (Kept::Unnamed(_), Kept::Unnamed(_)) => names <= 1,
                (Kept::Unnamed(_), Kept::Named(new)) => {
                    self.proof(id, at).is_some_and(|old| old.same(&new.proof(steady)))
                }
                (Kept::Named(old), Kept::Unnamed(_)) => {
                    names <= 1 && (old.single && old.since == Some(0) || self.find_by(id, at, fd).is_some())
                }
                (Kept::Named(old), Kept::Named(new)) => old.same(new).unwrap_or_else(|| {
                    let old = self.find_by(id, at, fd);
                    let new = self.live(id, fd).and_then(|live| live.look(&new.path)).map(|seen| (&new.path, seen));
                    let same = |((a, old), (b, new)): ((PathBuf, Seen), (&PathBuf, Seen))| {
                        Live::same_entry((&a, &old), (b.into(), &new)) == Some(true)
                    };
                    old.zip(new).is_some_and(same)
                }),
                _ => false,
            };
            if same {
                return Some(at);
            }
        }
        None
    }

    /// 账上的 `id` 此刻，经它开着的 `fd` 问
    pub(super) fn live(&self, id: Id, fd: RawFd) -> Option<Live> {
        let opens = self.files.get(&id)?;
        let doubt = !opens.steady && (opens.deleted || opens.watching == 0);
        Some(Live { doubt, ..Live::of(fd, opens.steady)? })
    }

    /// 一个打开要关了（fd 还开着）：带 FILE_DELETE_ON_CLOSE 开的（[`Table::leaves`]）设成删除，`posix` 是它设的照 POSIX 删。
    /// 该删的删掉：只删经它开的那个名字，认不准在哪的什么都不删；`untold` 见 [`super::moves::remove`]。
    /// 返回是不是等着别的打开关了再删
    pub(super) fn close(&mut self, id: Id, at: usize, fd: RawFd, posix: bool, untold: Option<&Untold>) -> bool {
        let goes = self.goes(id, at, fd);
        let (mut waiting, mut last) = (false, false);
        if let Some((at, link)) = self.link_mut(id, at) {
            link.count = link.count.saturating_sub(1);
            last = link.count == 0;
            if last {
                if goes {
                    set_doomed(link, true);
                    waiting = true;
                }
                self.quit(id, at);
            } else if goes && self.find_by(id, at, fd).is_some() {
                // 这个进程还有别的打开：从这一刻起正在删，别的进程马上看得到，不会写进去再丢（真 Windows Server 2025）。
                // 名字已经没了的不说：说了会认到文件别的名字头上
                // 关句柄时已经没法回报给设删除的人。记不进就留文件，也不通知目录正在删。
                waiting = self.doom(id, at, true).is_ok();
            }
            if last || posix {
                self.go(id, at, fd, posix, untold);
            }
            waiting = waiting && self.link_mut(id, at).is_some_and(|(_, link)| !link.gone);
        }
        self.untrack(id, fd);
        if last {
            self.leftovers(id);
        }
        waiting
    }

    /// 正常关闭和打开中途撤回都要移走 fd，仍有人开着的要把监看交给它。
    fn untrack(&mut self, id: Id, fd: RawFd) {
        let told = self.watched.get(&fd) == Some(&id);
        let Some(opens) = self.files.get_mut(&id) else {
            self.watched.remove(&fd);
            return;
        };
        opens.fds.remove(fd);
        let next = opens.fds.first;
        if next.is_none() {
            opens.links.iter_mut().for_each(|link| set_doomed(link, false));
        }
        if told {
            opens.watching -= 1;
            // 盯着的只有这一个：先让还开着的接上，再把说过的收下来，中间不漏
            if let Some(next) = next.filter(|_| opens.watching == 0) {
                if self.ears.watch(next) {
                    opens.watching = 1;
                    self.watched.insert(next, id);
                } else {
                    self.unwatched(id);
                }
                self.drain();
            }
            self.watched.remove(&fd);
        }
        if next.is_none() {
            self.files.remove(&id);
        }
    }

    /// 没人盯着了：以前没听到什么也不能再当没动过，位置也说不准
    fn unwatched(&mut self, id: Id) {
        let Some(opens) = self.files.get_mut(&id).filter(|opens| opens.watching == 0) else { return };
        opens.astray = !opens.steady;
        for link in opens.links.iter_mut() {
            if let Kept::Named(name) = &mut link.kept {
                name.since = None;
            }
        }
    }

    /// 拿走一个文件的账、放回去：测「另一个进程」用，那边的账是空的
    #[cfg(test)]
    pub(super) fn take(&mut self, id: Id) -> Option<Opens> {
        self.files.remove(&id)
    }
    #[cfg(test)]
    pub(super) fn put(&mut self, id: Id, opens: Opens) {
        self.files.insert(id, opens);
    }

    fn link_mut(&mut self, id: Id, mut at: usize) -> Option<(usize, &mut Link)> {
        let links = &mut self.files.get_mut(&id)?.links;
        while let Some(into) = links.get(at)?.into {
            at = into;
        }
        links.get_mut(at).map(|link| (at, link))
    }

    /// 经第 `at` 条开的那个名字现在在 Mac 上的路径（规矩 2）；没了的、认不准的 None
    pub(super) fn find(&mut self, id: Id, at: usize) -> Option<PathBuf> {
        let fd = self.files.get(&id)?.fds.first?;
        self.find_by(id, at, fd).map(|(path, _)| path)
    }

    /// 只给新名字时，留下源的父目录（rename_simple_name、link_simple_name）。
    /// 和 MacFile::some_name 一样，没记经哪个名字开的才能用别的名字。
    pub(super) fn parent_of(&mut self, id: Id, at: usize, fd: RawFd) -> Option<OwnedFd> {
        let unnamed = self.called(id, at).is_none();
        for _ in 0..16 {
            let live = self.live(id, fd)?;
            let folder = if unnamed {
                live.parent(&self.any(id, fd)?, None)
            } else {
                let (path, seen) = self.find_by(id, at, fd)?;
                live.parent(&path, Some(&seen))
            };
            if folder.is_some() {
                return folder;
            }
        }
        None
    }

    /// [MS-FSA] 第 48 类从 Open.Link 起算，不能换成另一个硬链接。
    /// 打开时没记名字的，核对这一项当时就有。后来新加了链接又删了原名的，如今也只有一个名字。
    pub(super) fn for_query(&mut self, id: Id, at: usize, fd: RawFd) -> Option<PathBuf> {
        if !matches!(self.link_mut(id, at)?.1.kept, Kept::Unnamed(_)) {
            return self.find(id, at);
        }
        let opened = self.proof(id, at)?;
        let live = self.live(id, fd)?;
        let path = fd_path(fd).ok()?;
        let seen = live.look(&path)?;
        (live.folder || opened.same(&seen.proof(&path, live.steady))).then_some(path)
    }

    /// [`Table::find`]，谁都不知道开到了哪个的（`untold`，[`super::moves`] 的规矩 5）：打开时看过的就算，不再看一眼。
    /// DeleteFile、MoveFileEx 从开到关只有几十微秒，每看一眼两微秒，要看三四眼
    pub(super) fn find_untold(&mut self, (id, at, fd): (Id, usize, RawFd), untold: &Untold) -> Option<(PathBuf, Seen)> {
        // 没有固定文件号的盘上，账上的号不是文件现在的号
        if untold.still() && self.files.get(&id)?.steady {
            self.drain();
            if let Kept::Named(name) = &self.link_mut(id, at)?.1.kept {
                if let Some(seen) = name.untouched(id) {
                    return Some((name.path.clone(), seen));
                }
            }
        }
        self.find_by(id, at, fd)
    }

    fn find_by(&mut self, id: Id, at: usize, fd: RawFd) -> Option<(PathBuf, Seen)> {
        let known = |table: &mut Table| match table.link_mut(id, at)?.1 {
            Link { kept: Kept::Named(name), gone: false, .. } => Some(name.clone()),
            _ => None,
        };
        // 问 Mac 的两样：文件上回变动的时间（改名也算，HFS+、exFAT 上不算）、现在叫什么。前后不一样就是正在被改名
        let standing = |fd| (stat(fd).map(|stat| (stat.st_ctime, stat.st_ctime_nsec)), fd_path(fd).ok());
        let (mut missed, most) = (0, misses());
        for _ in 0..64 {
            let before = (missed > 0 || most == 1).then(|| standing(fd));
            self.drain();
            self.catch_up(id, at);
            let watched = self.files.get(&id)?.watching != 0;
            let name = known(self)?;
            let live = self.live(id, fd)?;
            // 开着的文件夹没有第二个名字：它现在在哪，名字就在哪。上层改了名、没盯着它的，HFS+ 上凭据都对不上。
            // 只能对开着的这样认：别的进程留下的只有一个号，号会给重新用（[`others`] 的 `find_left`）
            let only = || {
                let path = fd_path(live.fd).ok().filter(|_| live.folder)?;
                live.look(&path).map(|seen| (path, seen))
            };
            let found = name.find(&live).or_else(only);
            // 找的时候名字又变了的，凭据可能已经不算数：重来
            self.drain();
            if known(self)?.since != name.since {
                continue;
            }
            let Some((path, seen)) = found else {
                // 还有名字却没找到：刚改了名、Mac 的 NOTE_RENAME 还在路上的也这样（本机量过），再认两回。
                // 认的时候名字正好又被改了的不算这一回：问到它在哪、去看的时候已经走了，不等于它不在。别人来回改的时候，
                // 慢的机器上三回里回回碰上（GitHub 的机器上六千回里一回），真 Windows 都答得上
                if live.names == 0 {
                    return None;
                }
                if before.is_none_or(|before| before == standing(fd)) {
                    missed += 1;
                    if missed == most {
                        return None;
                    }
                }
                continue;
            };
            let fresh = Live::stamp(path.clone(), &seen, watched, Some(&name));
            let changed = fresh.proof(live.steady) != name.proof(live.steady);
            let old = if changed { self.going(id, at, None) } else { None };
            self.link_mut(id, at)?.1.kept = Kept::Named(fresh);
            if let Some(old) = old {
                self.follow(id, at, &old);
            }
            return Some((path, seen));
        }
        None
    }

    /// 要动经第 `at` 条开的那个名字了：先不让别的底座进程动它在的文件夹和 `also`（设备号、inode），再认它在哪、把别的几条认一遍。
    /// 名字没了的、认不准的 None
    pub(super) fn ready(
        &mut self,
        (id, at, fd): (Id, usize, RawFd),
        also: Option<(u64, u64)>,
        untold: Option<&Untold>,
    ) -> Option<Ready> {
        let folder = |table: &mut Table| match &table.link_mut(id, at)?.1.kept {
            Kept::Named(name) => Some((id.0, name.folder)),
            _ => None,
        };
        for _ in 0..16 {
            let here = folder(self)?;
            let lock = crate::shared::shared().and_then(|shared| shared.lock_names([Some(here), also]));
            let others = self.settle(id, Some(at), None);
            let (path, seen) = match untold {
                Some(untold) => self.find_untold((id, at, fd), untold)?,
                None => self.find_by(id, at, fd)?,
            };
            if folder(self)? == here {
                // 记的可能是打开时程序写的（几个名字的 Mac 答哪个说不准，不照它答的）：换成盘上的写法
                let on_disk = if seen.spelled { None } else { super::spelled(&path) };
                let path = on_disk.map_or(path.clone(), |name| path.with_file_name(name));
                return Some(Ready { path, seen, others, _lock: lock });
            }
        }
        None
    }

    /// 从上回认准第 `at` 条起，Mac 说没说过这个文件给改了名；没盯着的不知道，答 None
    pub(super) fn moved(&mut self, id: Id, at: usize) -> Option<bool> {
        self.drain();
        match &self.link_mut(id, at)?.1.kept {
            Kept::Named(name) => name.since.map(|since| since & libc::NOTE_RENAME != 0),
            _ => None,
        }
    }

    /// 经第 `at` 条开的叫过什么，只给看的；没记名字的 None
    pub(super) fn called(&mut self, id: Id, at: usize) -> Option<PathBuf> {
        match &self.link_mut(id, at)?.1.kept {
            Kept::Unnamed(_) => None,
            Kept::Lost(path) | Kept::Named(Name { path, .. }) => Some(path.clone()),
        }
    }

    /// 账上的 `id` 现在有的一个名字，哪个都行（[`any_name`]）
    pub(super) fn any(&self, id: Id, fd: RawFd) -> Option<PathBuf> {
        any_of(self.live(id, fd)?)
    }

    /// 第 `at` 条的凭据，交给别的进程
    pub(super) fn hand(&mut self, id: Id, at: usize) -> Option<Handed> {
        let fd = self.files.get(&id)?.fds.first?;
        self.find_by(id, at, fd)?;
        match &self.link_mut(id, at)?.1.kept {
            Kept::Named(name) => Some(Handed::of(name)),
            _ => None,
        }
    }

    /// 刚把第 `at` 条的名字改成了 `to`：以后认的是它。`to` 上已经不是它的（马上又给别人动了）留着原来的凭据：
    /// 改过名的，没动过那一样不算了，别的几样照样认得出
    pub(super) fn renamed(&mut self, id: Id, at: usize, to: Spot) {
        self.again(id, at, to.path.to_path_buf(), |live, _| {
            let seen = live.look(to)?;
            Some((seen.folder_of(to), to.path.to_path_buf(), seen))
        });
    }

    /// 重新记第 `at` 条，`look` 说它在哪个文件夹里、现在的路径、看到的样子；看不到的只把路径换成 `to`
    fn again(
        &mut self,
        id: Id,
        at: usize,
        to: PathBuf,
        look: impl FnOnce(&Live, Option<&Name>) -> Option<(u64, PathBuf, Seen)>,
    ) {
        // 自己改名惹出来的先收下，别算到新名字头上
        self.drain();
        let Some(opens) = self.files.get(&id) else { return };
        let watched = opens.watching != 0;
        let live = opens.fds.first.and_then(|fd| self.live(id, fd));
        let before = self.link_mut(id, at).and_then(|(_, link)| match &link.kept {
            Kept::Named(name) => Some(name.clone()),
            _ => None,
        });
        let fresh = live.and_then(|live| look(&live, before.as_ref()));
        let fresh = fresh.map(|(folder, path, seen)| Kept::Named(Live::stamp_in(folder, path, &seen, watched, None)));
        let old = self.going(id, at, None);
        let Some((_, link)) = self.link_mut(id, at) else { return };
        match (fresh, &mut link.kept) {
            (Some(kept), _) => link.kept = kept,
            (None, Kept::Named(name)) => name.path = to,
            (None, _) => link.kept = Kept::Lost(to),
        }
        match old {
            Some(old) => self.follow(id, at, &old),
            None => {
                self.mark(id, at);
            }
        }
    }

    /// 要动这个文件的一个名字了：别的几条（`skip` 除外）先认一遍，动完照 [`Table::resettle`] 重新记。Mac 说名字变了不说是哪个，
    /// 不这样，自己动的会算到别的名字头上。`only` 是文件现在唯一的名字，马上要加第二个：没记名字的几条就是经它开的，以后问 Mac 不准了
    pub(super) fn settle(&mut self, id: Id, skip: Option<usize>, only: Option<&Path>) -> Vec<(usize, PathBuf)> {
        let steady = self.files.get(&id).is_some_and(|opens| opens.steady);
        let only = only.and_then(|path| Some((path, glance(path)?.proof(path, steady))));
        let mut found = Vec::new();
        for at in 0..self.files.get(&id).map_or(0, |opens| opens.links.len()) {
            let link = self.files.get(&id).and_then(|opens| opens.links.get(at));
            let Some(link) = link.filter(|link| Some(at) != skip && !link.gone && link.into.is_none()) else {
                continue;
            };
            let path = if matches!(link.kept, Kept::Unnamed(_)) {
                let mine = self.proof(id, at).unwrap_or_default();
                only.as_ref().filter(|(_, only)| mine.same(only)).map(|(path, _)| path.to_path_buf())
            } else {
                self.find(id, at)
            };
            found.extend(path.map(|path| (at, path)));
        }
        found
    }

    /// 动完了：[`Table::settle`] 认过的还在原来的地方，重新记一遍。它在的文件夹这一会儿给人改了名的，到那个文件夹里看：
    /// 这一眼没看到，刚才惹出来的就会算到它头上，HFS+ 上再也认不出（`swap.c`）
    ///
    /// Server 2025 的 link_then_rename、dispose2_link_a。建链接时源的目录还开着，
    /// 连原先没记名的单名句柄也能从这里认回原名。其余名字要查目录号，不能只查文件号。
    pub(super) fn resettle(&mut self, id: Id, found: Vec<(usize, PathBuf)>, source: Option<Spot>) {
        for (at, path) in found {
            self.again(id, at, path.clone(), |live, before| {
                let name = before.filter(|name| name.path == path);
                let spot = source.filter(|at| at.path == path).unwrap_or_else(|| Spot::from(&path));
                let there = |name: &Name| Some((name.folder, name.in_its_folder(live)?));
                // 只在有固定文件号的盘比目录号。不能按号找的盘仍按原来的路径认。
                let same_folder = |old: &Name, seen: &Seen| {
                    seen.told_folder().is_some_and(|folder| !live.steady || folder == old.folder)
                };
                match (live.look(spot), name) {
                    (Some(seen), name) if name.is_none_or(|old| same_folder(old, &seen)) => {
                        Some((seen.folder_of(spot), path, seen))
                    }
                    (_, name) => name.and_then(there).map(|(folder, (path, seen))| (folder, path, seen)),
                }
            });
        }
    }

    /// 哪一条的名字就是 `path` 上的这一项
    pub(super) fn at<'a>(&mut self, id: Id, path: impl Into<Spot<'a>>) -> Option<usize> {
        let path = path.into();
        let opens = self.files.get(&id)?;
        let fd = opens.fds.first?;
        let links = opens.links.iter().enumerate().filter(|(_, link)| !link.gone && link.into.is_none());
        let links: Vec<usize> = links.map(|(at, _)| at).collect();
        links.into_iter().find(|&at| {
            let found = self.find_by(id, at, fd);
            let seen = self.live(id, fd).and_then(|live| live.look(path));
            found.zip(seen).is_some_and(|((there, a), b)| Live::same_entry((&there, &a), (path, &b)) == Some(true))
        })
    }

    /// 两个名字变成了一个：经第 `from` 条开的以后都算第 `into` 条的，它设过的删除、带的 FILE_DELETE_ON_CLOSE 都不算了，
    /// 第 `into` 条自己的照旧（真 Windows Server 2025：关了以后文件还在）
    pub(super) fn merge(&mut self, id: Id, from: usize, into: usize) {
        let Some((into, _)) = self.link_mut(id, into) else { return };
        if self.link_mut(id, from).is_none_or(|(from, _)| from == into) {
            return;
        }
        self.untell(id, from);
        let Some((_, link)) = self.link_mut(id, from) else { return };
        set_doomed(link, false);
        let (count, leaving) = (std::mem::take(&mut link.count), std::mem::take(&mut link.leaving));
        leaving.into_iter().filter_map(|one| one.loan).for_each(|loan| {
            super::lent::end(loan);
        });
        // 共用的表里开着的那一项先擦掉，以后查到的都是第 `into` 条
        self.mark(id, from);
        if let Some((_, link)) = self.link_mut(id, from) {
            link.into = Some(into);
        }
        if let Some((_, link)) = self.link_mut(id, into) {
            link.count += count;
            link.shared |= count != 0;
        }
        self.mark(id, into);
    }

    /// 两条路径上的（都是账上的 `id`）是不是同一项；说不准的 None
    pub(super) fn one_entry(&self, id: Id, a: &Path, b: Spot) -> Option<bool> {
        let live = self.live(id, self.files.get(&id)?.fds.first?)?;
        // 两眼中间别人动了另一个名字的，再看一次
        (0..3).find_map(|_| Live::same_entry((a, &live.look(a)?), (b, &live.look(b)?)))
    }

    /// `path` 上的就是账上的 `id`；`there` 是刚在上面看到的（设备号、inode），有固定文件号的盘上比它就行
    pub(super) fn holds(&self, id: Id, path: Spot, there: (u64, u64)) -> bool {
        if self.files.get(&id).is_some_and(|opens| opens.steady) {
            return there == id;
        }
        self.holds_now(id, path)
    }

    fn holds_now(&self, id: Id, path: Spot) -> bool {
        let fd = self.files.get(&id).and_then(|opens| opens.fds.first);
        fd.and_then(|fd| self.live(id, fd)).is_some_and(|live| live.holds(path))
    }

    /// 收下 Mac 说过的，记到各个名字上
    fn drain(&mut self) {
        let Some(queue) = self.ears.queue() else { return };
        // 哪几个盘上有文件夹改了名：里面的文件路径都变了
        let mut moved = Vec::new();
        loop {
            // 安全：全是整数，清零是合法的
            let mut events: [libc::kevent64_s; 16] = unsafe { std::mem::zeroed() };
            // 安全：queue 是打开的，events 是自己的内存；IMMEDIATE 不等
            let count = unsafe {
                let room = events.len() as libc::c_int;
                let at = events.as_mut_ptr();
                let now = libc::KEVENT_FLAG_IMMEDIATE;
                libc::kevent64(queue, std::ptr::null(), 0, at, room, now, std::ptr::null())
            };
            let events = events.get(..usize::try_from(count).unwrap_or(0)).unwrap_or_default();
            for event in events {
                let Ok(fd) = RawFd::try_from(event.ident) else { continue };
                let id = self.watched.get(&fd).copied();
                let Some((id, opens)) = id.and_then(|id| Some((id, self.files.get_mut(&id)?))) else {
                    *self.early.entry(fd).or_default() |= event.fflags;
                    continue;
                };
                opens.deleted |= !opens.steady && event.fflags & libc::NOTE_DELETE != 0;
                if !opens.steady && event.fflags & libc::NOTE_RENAME != 0 {
                    opens.astray = true;
                    moved.extend(opens.folder.then_some(id.0));
                }
                for link in opens.links.iter_mut() {
                    if let Kept::Named(Name { since: Some(since), .. }) = &mut link.kept {
                        *since |= event.fflags;
                    }
                }
            }
            if events.len() < 16 {
                break;
            }
        }
        for device in moved {
            self.files.range_mut((device, 0)..=(device, u64::MAX)).for_each(|(_, opens)| opens.astray = true);
        }
    }
}

/// 改名、换掉别的文件以前要问账的
impl Table {
    /// `path` 上现在的文件在几个进程共用的表里、这个进程的几张表里用的号：开着的是账上的那个，没开着的是一开就会记的那个
    pub(super) fn id_at<'a>(&mut self, path: impl Into<Spot<'a>>, steady: bool) -> Option<Id> {
        let path = path.into();
        let file = look(path)?.file;
        if let Some(id) = self.known(path, file) {
            return Some(id);
        }
        if steady {
            return Some(file);
        }
        Some((file.0, number_at(path)?))
    }

    /// 这个进程开着的有没有在 `folder` 里头的（子文件夹里的也算，`own` 是它自己）：有的话文件夹改不了名
    /// （[MS-FSA] 2.1.5.15 的 FileRenameInformation 和 2.1.4.2；Window/watch_rename_over_open）。
    /// 2.1.4.2 看的是经里头哪个名字开的（Open.Link）：文件在外头还有名字、经外头那个开的不算，名字已经没了的也不算。
    /// 没记名字的看它现在有的那个；别的底座进程开着的看不到
    pub(super) fn anything_in(&mut self, own: Id, folder: &Path) -> bool {
        // 路径里可能有链接：上层都解开了再比
        let real = |path: &Path| Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?));
        let Some(folder) = real(folder) else { return false };
        let mut open = Vec::new();
        for (&id, opens) in self.files.range((own.0, 0)..=(own.0, u64::MAX)).filter(|(id, _)| **id != own) {
            let links = opens.links.iter().enumerate();
            let through = links.filter(|(_, link)| link.count != 0 && !link.gone && link.into.is_none());
            open.extend(
                through.filter_map(|(at, link)| Some((id, at, opens.fds.first?, matches!(link.kept, Kept::Named(_))))),
            );
        }
        open.into_iter().any(|(id, at, fd, named)| {
            let found = if named { self.find_by(id, at, fd).map(|(path, _)| path) } else { None };
            // 没要 DELETE 权限的在 HFS+ 上没有凭据可认：只有一个名字的，看那个名字在哪
            let only = |table: &Table| table.live(id, fd).is_some_and(|live| live.names <= 1);
            let path = found.or_else(|| self.any(id, fd).filter(|_| !named || only(self)));
            path.and_then(|path| real(&path)).is_some_and(|path| path.starts_with(&folder))
        })
    }
}

/// [`open_files`]，最多等到 `until`
pub(super) fn open_files_until(until: std::time::Instant) -> Option<MutexGuard<'static, Table>> {
    use std::sync::TryLockError;
    loop {
        match OPEN_FILES.try_lock() {
            Ok(open) => return Some(open),
            Err(TryLockError::Poisoned(open)) => return Some(open.into_inner()),
            Err(TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                // 别的线程一直在开关文件的，锁空着的那一下很短：问得勤才碰得上
                std::thread::sleep(std::time::Duration::from_micros(50));
            }
            Err(TryLockError::WouldBlock) => return None,
        }
    }
}

/// 听名字变化的 kqueue（`man kqueue` 的 EVFILT_VNODE：哪个程序改的都说，改名、删除的系统调用返回以前就放好了；
/// fd 关了自己撤掉）。一份账一个，头一回要时建
#[derive(Debug)]
pub(super) struct Ears(OnceLock<Option<OwnedFd>>);

pub(super) static EARS: Ears = Ears(OnceLock::new());

impl Ears {
    fn queue(&self) -> Option<RawFd> {
        let queue = self.0.get_or_init(|| {
            // 安全：没有前提；建出来的只有这里拿着
            let fd = unsafe { libc::kqueue() };
            // kqueue 不给子进程（`man kqueue`：fork 不继承），exec 的那份要自己关
            (fd >= 0).then(|| unsafe {
                libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                OwnedFd::from_raw_fd(fd)
            })
        });
        queue.as_ref().map(AsRawFd::as_raw_fd)
    }

    /// 起头盯 `fd` 的名字
    fn watch(&self, fd: RawFd) -> bool {
        let Some(queue) = self.queue() else { return false };
        let change = libc::kevent64_s {
            ident: fd as u64,
            filter: libc::EVFILT_VNODE,
            flags: libc::EV_ADD | libc::EV_CLEAR,
            fflags: libc::NOTE_DELETE | libc::NOTE_LINK | libc::NOTE_RENAME,
            data: 0,
            udata: 0,
            ext: [0; 2],
        };
        // 安全：queue、fd 是打开的，change 是自己的；不收东西，也就不等
        unsafe { libc::kevent64(queue, &change, 1, std::ptr::null_mut(), 0, 0, std::ptr::null()) == 0 }
    }
}

/// 盘有没有固定的文件号（`man getattrlist` 的 VOL_CAP_FMT_PERSISTENTOBJECTIDS）；问不出来的当没有，只是比得勤一点。
/// 系统盘拔不掉，问一次记着；别的盘设备号会换给下一个插上的，每次都问（约 1 微秒）
pub(super) fn steady(fd: RawFd, device: u64) -> bool {
    static BOOT: OnceLock<[Option<u64>; 2]> = OnceLock::new();
    let ask = |at: &str| {
        let folder = std::fs::File::open(at).ok()?;
        persistent(folder.as_raw_fd()).then_some(folder.metadata().ok()?.dev())
    };
    let boot = BOOT.get_or_init(|| {
        // 只在单测里按需略过系统卷缓存，照 getattrlist(2) 直接问手上这一个 fd。
        #[cfg(test)]
        if std::env::var_os("KEAINIE_BASE_TEST_LOCAL_VOLUME").is_some() {
            return [None; 2];
        }
        ["/", "/System/Volumes/Data"].map(ask)
    });
    boot.contains(&Some(device)) || persistent(fd)
}

fn persistent(fd: RawFd) -> bool {
    capable(fd, libc::VOL_CAPABILITIES_FORMAT, libc::VOL_CAP_FMT_PERSISTENTOBJECTIDS)
}

/// `fd` 所在的盘有没有这一样（`man getattrlist` 的 ATTR_VOL_CAPABILITIES）；问不出来的当没有
pub(super) fn capable(fd: RawFd, group: usize, bit: u32) -> bool {
    // 答的是 4 个字节的长度，挨着 vol_capabilities_attr_t：4 组有什么、4 组答得出什么
    let mut out = [0u32; 9];
    // 安全：attrlist 清零后只填要的，out 是自己的内存
    let done = unsafe {
        let mut list: libc::attrlist = std::mem::zeroed();
        list.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        list.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_CAPABILITIES;
        libc::fgetattrlist(fd, (&raw mut list).cast(), out.as_mut_ptr().cast(), std::mem::size_of_val(&out), 0)
    };
    let at = 1 + group;
    done == 0 && out[at] & bit != 0 && out[at + 4] & bit != 0
}

/// `path` 上现在的是什么（不跟符号链接，规矩 8）。没有的 None。名字自己的号还要核对（[`Live::sure`]）
fn look<'a>(path: impl Into<Spot<'a>>) -> Option<Seen> {
    const NEED: u32 = libc::ATTR_CMN_DEVID | libc::ATTR_CMN_OBJTYPE | libc::ATTR_CMN_FILEID | libc::ATTR_CMN_PARENTID;
    /// `sys/vnode.h` 的 VLNK
    const LINK: u32 = 5;
    /// 同上，VDIR
    const FOLDER: u32 = 2;
    let at = path.into();
    let c = at.c().ok()?;
    // 长度、答了哪几样（五组），再照位的次序：名字在哪（从这一格算起）和多长、设备号、种类、inode、文件夹、加进来的时间（16 个字节）、
    // 有几个名字、名字自己的号，最后是名字（最多 255 个字、一个字 3 个字节，以 0 结尾）。
    // 文件夹没有「几个名字」，不答也不空着：后面的往前挪 4 个字节（本机量过）
    let mut out = [0u32; 21 + 192];
    // 安全：attrlist 清零后只填要的；c 以 0 结尾，out 是自己的内存
    let done = unsafe {
        let mut list: libc::attrlist = std::mem::zeroed();
        list.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        list.commonattr = libc::ATTR_CMN_RETURNED_ATTRS | NEED | libc::ATTR_CMN_NAME | libc::ATTR_CMN_ADDEDTIME;
        list.fileattr = libc::ATTR_FILE_LINKCOUNT;
        list.forkattr = libc::ATTR_CMNEXT_LINKID;
        let options = libc::FSOPT_NOFOLLOW_ANY | libc::FSOPT_ATTR_CMN_EXTENDED | libc::FSOPT_PACK_INVAL_ATTRS;
        let size = std::mem::size_of_val(&out);
        libc::getattrlistat(
            at.folder,
            c.as_ptr(),
            (&raw mut list).cast(),
            out.as_mut_ptr().cast(),
            size,
            options.into(),
        )
    };
    if done != 0 && !matches!(io::Error::last_os_error().raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
        return None;
    }
    let (common, file, fork) = (out[1], out[4], out[5]);
    let counted = file & libc::ATTR_FILE_LINKCOUNT != 0;
    let own_at = if out[9] == FOLDER && !counted { 18 } else { 19 };
    let whole = (6 * 4 + out[6]) as usize == (own_at + 2) * 4 && common & NEED == NEED;
    if done != 0 || !whole || !counted && out[9] != FOLDER {
        // 不答这些的盘：没有号、没有时间
        let there = Metadata::direct(at).ok()?;
        let folder = at.parent().unwrap_or(0);
        let (file, names) = (there.file(), names(there.mode(), there.nlink()));
        return Some(Seen { file, symlink: there.is_symlink(), folder, own: None, added: None, names, spelled: false });
    }
    let wide = |at: usize| u64::from(out[at]) | u64::from(out[at + 1]) << 32;
    let inode = wide(10);
    let name = out[own_at + 2..].iter().flat_map(|four| four.to_ne_bytes()).take_while(|&byte| byte != 0);
    let own = Some(wide(own_at)).filter(|own| fork & libc::ATTR_CMNEXT_LINKID != 0 && *own != 0 && *own != inode);
    let added = (wide(14) as i64, wide(16) as i64);
    Some(Seen {
        file: (out[8] as i32 as u64, inode),
        symlink: out[9] == LINK,
        folder: wide(12),
        own,
        added: Some(added).filter(|added| common & libc::ATTR_CMN_ADDEDTIME != 0 && *added != (0, 0)),
        names: if out[9] == FOLDER { 1 } else { out[18].into() },
        spelled: common & libc::ATTR_CMN_NAME != 0
            && at.path.file_name().is_some_and(|end| name.eq(end.as_bytes().iter().copied())),
    })
}

/// [`look`]，手里没有它的 fd、没法核对号的：只有时间精确到纳秒的盘才信它的号（[`Live::sure`]）
fn glance<'a>(path: impl Into<Spot<'a>>) -> Option<Seen> {
    look(path).map(|seen| Seen { own: seen.own.filter(|_| seen.telling().is_some()), ..seen })
}

#[cfg(test)]
pub(crate) fn proof_at(path: &Path) -> Proof {
    glance(path).map_or(Proof::default(), |seen| seen.proof(path, true))
}

/// 两个 fd 是不是 Mac 里的同一个文件，不靠号（规矩 7）：经一个锁住，经另一个就锁不上，放开以后又锁得上（`man 2 flock`：锁跟着文件走，
/// 不同的打开互相挡）。FAT32、exFAT、APFS、HFS+ 上都对，文件夹也行（本机量过）。别的程序正锁着的说不准，答 None
fn same_vnode(a: RawFd, b: RawFd) -> Option<bool> {
    // 安全：两个 fd 都是打开的；都不等
    let lock = |fd| unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) == 0 };
    let unlock = |fd| unsafe { libc::flock(fd, libc::LOCK_UN) };
    if !lock(a) {
        return None;
    }
    let blocked = !lock(b);
    unlock(a);
    if !blocked {
        unlock(b);
        return Some(false);
    }
    lock(b).then(|| {
        unlock(b);
        true
    })
}

/// [`same_vnode`]，另一个是 `at` 上现在的（不跟符号链接）
fn same_open(fd: RawFd, at: Spot) -> Option<bool> {
    same_vnode(fd, nolinks::open_file(at).ok()?.as_raw_fd())
}

/// 两个 fd 此刻的号一样，就是同一个文件（规矩 7）。号随时会变：`b` 的前后各问一次，一样才算数。`was` 是刚才问到的 `b` 的号，
/// 头一回不用再问（这里拿着账的锁，几条线程一起开文件时都在等）
fn same_number(a: RawFd, b: RawFd, was: (u64, u64)) -> bool {
    let number = |fd| Live::of(fd, false).map(|live| live.file);
    let mut before = Some(was);
    for _ in 0..4 {
        let there = number(a);
        let now = number(b);
        if now == before {
            return now.is_some() && there == now;
        }
        before = now;
    }
    false
}

/// 照路径和建立的时间算一个号（FNV-1a，公开的算法），不分大小写：几个进程、几次开算出来的一样。原来那个还开着、改名走了，
/// 同一条路径上新建的是另一个文件：FAT32、exFAT 上只有建立的时间分得出（本机量过：改名、写、存盘都不变），不然会当成那一个、答 C0000043
fn number_of(path: &Path, born: Time) -> u64 {
    let add = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    let start = [born.0, born.1].iter().flat_map(|part| part.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325, add);
    let bytes = path.as_os_str().as_bytes();
    if bytes.is_ascii() {
        return bytes.iter().fold(start, |hash, byte| add(hash, byte.to_ascii_lowercase()));
    }
    path.to_string_lossy().to_lowercase().bytes().fold(start, add)
}

/// 没有固定文件号的盘 `device` 上，在 `path`、`born` 建立的文件是哪个号：底座动过名字、改过建立时间的跟着文件走
/// （[`crate::shared::Shared::place_now`]），别的照着算
fn now_at(device: u64, path: &Path, born: Time) -> u64 {
    let number = number_of(path, born);
    crate::shared::shared().map_or(number, |shared| shared.place_now(device, number))
}

/// 没有固定文件号的盘上，现在打开 `path` 会记在账上的哪个位置（[`now_at`]）
fn number_at(at: Spot) -> Option<u64> {
    // Apple fstatat(2)、fcntl(2) 的 F_GETPATH。已经打开父目录的，建立时间和路径
    // 都从这个目录取。没有固定文件号的盘仍照原来的规矩用路径和建立时间算号。
    if at.is_inside() {
        let there = Metadata::direct(at).ok()?;
        let path = fd_path(at.folder).ok()?.join(at.path.file_name()?);
        return Some(now_at(there.dev(), &path, (there.0.st_birthtime, there.0.st_birthtime_nsec)));
    }
    let path = at.path;
    let there = path.symlink_metadata().ok()?;
    let path = path.parent()?.canonicalize().ok()?.join(path.file_name()?);
    Some(now_at(there.dev(), &path, (there.st_birthtime(), there.st_birthtime_nsec())))
}

/// 这个 fd 现在在 Mac 上叫什么（`man fcntl` 的 F_GETPATH）。文件有几个名字时答的是最近查过的那个，
/// 不一定是经它开的（量过：开 x、查一次 y，就一直答 y）；名字被删了、换掉了的，还答原来的路径，那上面可能是后来的文件。
/// 所以要按路径动手的用 [`Table::find`]，见 [`super::MacFile::mac_path`]
pub(crate) fn fd_path(fd: RawFd) -> Result<PathBuf, Status> {
    let mut path = vec![0u8; libc::PATH_MAX as usize];
    // 安全：fd 是打开的，F_GETPATH 要的是 MAXPATHLEN 那么大的地方
    if unsafe { libc::fcntl(fd, libc::F_GETPATH, path.as_mut_ptr()) } != 0 {
        return Err(status_of(&io::Error::last_os_error()));
    }
    let len = path.iter().position(|&b| b == 0).unwrap_or(path.len());
    Ok(std::ffi::OsStr::from_bytes(&path[..len]).into())
}

/// 和 `fd` 同一个卷上，号是 `id` 的（inode，或者名字自己的号）现在在哪（`man 2 fsgetpath`，公开的）；给 inode 的硬链接答其中一个名字。
/// 已经删掉的是 ENOENT（量过，还开着也是），不会答的卷是别的错
pub(crate) fn path_by_id(fd: RawFd, id: u64) -> io::Result<PathBuf> {
    extern "C" {
        fn fsgetpath(into: *mut libc::c_char, size: usize, fsid: *mut libc::fsid_t, id: u64) -> isize;
    }
    let mut path = [0u8; libc::PATH_MAX as usize];
    // 安全：fd 是打开的，statfs、path 是自己的内存
    let len = unsafe {
        let mut fs: libc::statfs = std::mem::zeroed();
        if libc::fstatfs(fd, &mut fs) != 0 {
            return Err(io::Error::last_os_error());
        }
        fsgetpath(path.as_mut_ptr().cast(), path.len(), &mut fs.f_fsid, id)
    };
    if len <= 0 {
        return Err(io::Error::last_os_error());
    }
    // 长度连着最后的 0
    let path = path.get(..len as usize - 1).ok_or(io::ErrorKind::InvalidData)?;
    Ok(std::ffi::OsStr::from_bytes(path).into())
}

/// 开着的 `fd` 的一个名字，哪个都行，核对过是这个文件；一个名字都没有了的是 None。只能拿来看、当建硬链接的源，不能照它删、改名
pub(crate) fn any_name(fd: RawFd) -> Option<PathBuf> {
    // 没有固定文件号的盘上多比两回也不会错
    any_of(Live::of(fd, false)?)
}

fn any_of(live: Live) -> Option<PathBuf> {
    let mine = |path: &PathBuf| live.holds(path);
    fd_path(live.fd).ok().filter(mine).or_else(|| path_by_id(live.fd, live.file.1).ok().filter(mine))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::moves::{self, Mover, Onto};

    fn folder(name: &str) -> PathBuf {
        crate::files::tests::empty_folder(&format!("names-{name}"))
    }

    /// 文件夹没有「几个名字」可答，时间照样答得出：认它靠这个
    #[test]
    fn a_folder_says_when_it_was_added() {
        let folder = folder("look");
        let seen = look(&folder).unwrap();
        assert_eq!((seen.names, seen.symlink, seen.own), (1, false, None));
        assert!(seen.telling().is_some());
        let there = folder.metadata().unwrap();
        assert_eq!(seen.file, (there.dev(), there.ino()));
        std::fs::remove_dir(&folder).unwrap();
    }

    /// 文件在的文件夹不停地和旁边的对换，名字一样、文件不一样：每回都在它里面找得到，不会当成没了
    #[test]
    fn a_name_is_found_while_its_folder_moves() {
        let root = folder("swapped");
        let (a, b, spare) = (root.join("a"), root.join("b"), root.join("spare"));
        for at in [&a, &b] {
            std::fs::create_dir(at).unwrap();
            std::fs::write(at.join("doc"), "x").unwrap();
        }
        let file = std::fs::File::open(a.join("doc")).unwrap();
        let live = Live::of(file.as_raw_fd(), true).unwrap();
        let name = Live::stamp(a.join("doc"), &live.look(&a.join("doc")).unwrap(), true, None);
        let done = std::sync::atomic::AtomicBool::new(false);
        let missed = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    for (from, to) in [(&a, &spare), (&b, &a), (&spare, &b)] {
                        std::fs::rename(from, to).unwrap();
                    }
                }
            });
            let missed = (0..20_000).filter(|_| name.in_its_folder(&live).is_none()).count();
            done.store(true, Ordering::Relaxed);
            missed
        });
        assert_eq!(missed, 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 路上有链接的，看名字、比打开的都当没有
    #[test]
    fn nothing_is_seen_through_a_link() {
        let root = folder("through-link");
        std::fs::create_dir(root.join("real")).unwrap();
        std::os::unix::fs::symlink("real", root.join("link")).unwrap();
        let (real, link) = (root.join("real/doc"), root.join("link/doc"));
        std::fs::write(&real, "x").unwrap();
        let file = std::fs::File::open(&real).unwrap();
        assert!(look(&real).is_some() && look(&link).is_none());
        assert_eq!(
            (same_open(file.as_raw_fd(), (&real).into()), same_open(file.as_raw_fd(), (&link).into())),
            (Some(true), None)
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 名字是不是照盘上写的，看一眼就知道：文件、文件夹、链接、第二个硬链接、最长的名字都一样，别的几样照旧答得对
    #[test]
    fn a_look_tells_how_the_name_is_written() {
        let root = folder("written");
        let long = "长".repeat(80) + "Long";
        for name in ["Abc.txt", "D", "Link", "Second", &long] {
            let path = root.join(name);
            match name {
                "D" => std::fs::create_dir(&path).unwrap(),
                "Link" => std::os::unix::fs::symlink("Abc.txt", &path).unwrap(),
                "Second" => std::fs::hard_link(root.join("Abc.txt"), &path).unwrap(),
                _ => std::fs::write(&path, "x").unwrap(),
            }
            let there = path.symlink_metadata().unwrap();
            let seen = look(&path).unwrap();
            assert!(seen.spelled, "{name}");
            assert_eq!((seen.file, seen.folder), ((there.dev(), there.ino()), root.metadata().unwrap().ino()));
            assert_eq!((seen.names, seen.symlink), (names(there.mode(), there.nlink()), there.is_symlink()));
            // 分大小写的盘上没有这一项
            let other = root.join(name.to_lowercase());
            assert!(look(&other).is_none_or(|other| !other.spelled && other.file == seen.file), "{name}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 谁都不知道开到了哪个的，照打开时看到的；Mac 说过改了名的不照，原来的地方放了别的也认得出
    #[test]
    fn an_untold_open_still_hears_of_renames() {
        let root = folder("untold");
        let (mut here, mut there, other) = (root.join("a"), root.join("b"), root.join("c"));
        std::fs::write(&here, "a").unwrap();
        let mut table = table();
        let (file, id, at) = add(&mut table, &here, true);
        let who = (id, at, file.as_raw_fd());
        let known = || Untold::new(Some(base_nt::file::DELETE | base_nt::file::SYNCHRONIZE));
        // 一回当刚打开的问，一回当早就开着的问：两条路答得要一样
        for soon in [true, false].into_iter().cycle().take(200) {
            let known = || if soon { known().given(std::time::Duration::from_secs(60)) } else { Untold::new(None) };
            let untold = known();
            let (path, seen) = table.find_untold(who, &untold).unwrap();
            assert_eq!(untold.still(), soon);
            assert!(path == here && look(&here).unwrap().same(&seen));
            std::fs::rename(&here, &there).unwrap();
            std::fs::write(&other, "c").unwrap();
            std::fs::rename(&other, &here).unwrap();
            let untold = known();
            let (path, _) = table.find_untold(who, &untold).unwrap();
            assert_eq!((untold.still(), path), (soon, there.clone()));
            std::fs::remove_file(&here).unwrap();
            std::mem::swap(&mut here, &mut there);
        }
        // 搬到别的文件夹里的，说的是现在这个文件夹：动手前要锁它
        let inside = root.join("d");
        std::fs::create_dir(&inside).unwrap();
        for folder in [&inside, &root].into_iter().cycle().take(100) {
            let to = folder.join("moved");
            std::fs::rename(&here, &to).unwrap();
            here = to;
            let (path, seen) = table.find_untold(who, &known()).unwrap();
            assert_eq!((path, seen.folder), (here.clone(), folder.metadata().unwrap().ino()));
        }
        close(&mut table, (id, at), &file, false);
        // 大小写和盘上不一样的，照盘上的答（分大小写的盘上没有这回事）
        let other_case = root.join(here.file_name().unwrap().to_ascii_uppercase());
        if other_case.exists() {
            let (file, id, at) = add(&mut table, &other_case, true);
            assert_eq!(table.find_untold((id, at, file.as_raw_fd()), &known()).unwrap().0, here);
            close(&mut table, (id, at), &file, false);
            std::fs::hard_link(&here, &other).unwrap();
            let (file, id, at) = add(&mut table, &other_case, true);
            assert_eq!(table.ready((id, at, file.as_raw_fd()), None, None).unwrap().path, here);
            close(&mut table, (id, at), &file, false);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn take_place_of(
        live: &Live,
        (from, seen): (&Path, &Seen),
        there: (&Path, &Seen),
        moved: &mut dyn FnMut() -> Option<bool>,
    ) -> Option<()> {
        let who = Mover { live, seen, untold: &Untold::new(None), moved };
        moves::take_place_of(who, from, there, there.0, &mut None).unwrap()
    }

    fn table() -> Table {
        Table {
            ears: Box::leak(Box::new(Ears(OnceLock::new()))),
            files: Default::default(),
            watched: Default::default(),
            early: Default::default(),
        }
    }

    fn add(table: &mut Table, path: &Path, steady: bool) -> (std::fs::File, Id, usize) {
        register(table, path, steady, std::fs::File::open(path).unwrap())
    }

    fn register(table: &mut Table, path: &Path, steady: bool, file: std::fs::File) -> (std::fs::File, Id, usize) {
        let fd = file.as_raw_fd();
        let through = Through::Path { path: path.to_path_buf(), direct: false };
        let noted = note(table.ears, fd, (&stat(fd).unwrap(), now()), steady, &through, true).unwrap();
        let (id, at) = table.enter(noted, &through).unwrap().unwrap();
        (file, id, at)
    }

    fn close(table: &mut Table, (id, at): (Id, usize), file: &std::fs::File, on_close: bool) {
        if on_close {
            table.leaves(id, at, file.as_raw_fd(), None);
        }
        table.close(id, at, file.as_raw_fd(), false, None);
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Delete {
        BeforeCopy,
        AfterCopy,
        OnClose,
    }

    /// DuplicateHandle 的两头指着同一个打开。照 chromium/xgone.c，先让另一槽拿住名字和借号，再关原件。
    /// 不起子进程：等本地这份账退干净，用复制的 fd 接手，接好才撤掉代管的槽。两头只能靠共用的表传删除标记。
    fn pass_and_close(
        table: &mut Table,
        path: &Path,
        (file, id, at): (std::fs::File, Id, usize),
        delete: Delete,
    ) -> (std::fs::File, Id, usize) {
        use crate::shared::Kind::Lent;
        let peer = crate::shared::shared().unwrap().another();
        if delete == Delete::BeforeCopy {
            table.doom(id, at, true).unwrap();
        }
        let copy = file.try_clone().unwrap();
        let loan = table.lend(id, at, file.as_raw_fd());
        assert_eq!(loan.is_some(), delete == Delete::OnClose);
        let open = peer.opens_put(id, table.proof(id, at).unwrap()).unwrap();
        if let Some(loan) = loan {
            assert_ne!(loan, crate::files::lent::NOBODY);
            assert!(peer.record_add(loan, Lent));
        }
        if delete == Delete::AfterCopy {
            table.doom(id, at, true).unwrap();
        }
        close(table, (id, at), &file, false);
        drop(file);
        assert!(table.files.is_empty() && table.watched.is_empty());
        assert_eq!(std::fs::read(path).unwrap(), b"abc", "原件先关，副本还在");
        assert_eq!(table.doomed_at(path), delete != Delete::OnClose, "设了删除才挡住按名打开");

        let (copy, same, next) = register(table, path, true, copy);
        assert_eq!(same, id);
        if let Some(loan) = loan {
            assert!(table.leaves(id, next, copy.as_raw_fd(), Some(loan)));
            peer.record_remove(loan, Lent);
        }
        peer.opens_take(open);
        (copy, id, next)
    }

    /// Server 2025 两种位数的 XO/marked_before、marked_here、unmarked_there。原件关了，副本能读，
    /// 不取消的最后关掉才删。取消的连内容一起保留，不能只看取消那一步答成功。
    #[test]
    fn xgone_cancel_after_the_sender_closed() {
        use std::os::unix::fs::FileExt;
        let root = folder("xgone-mark");
        let mut table = table();
        for (case, delete, cancel) in [
            ("marked_before", Delete::BeforeCopy, false),
            ("marked_here", Delete::AfterCopy, false),
            ("unmarked_there", Delete::BeforeCopy, true),
        ] {
            let path = root.join(case);
            std::fs::write(&path, b"abc").unwrap();
            let original = add(&mut table, &path, true);
            let (copy, id, at) = pass_and_close(&mut table, &path, original, delete);
            let mut data = [0; 3];
            copy.read_exact_at(&mut data, 0).unwrap();
            assert_eq!(&data, b"abc", "{case}");
            // 接手以后直接取消或关掉。先查待删状态会顺手把别人的标记抄进本地。
            if cancel {
                table.doom(id, at, false).unwrap();
                assert!(!table.doomed_at(&path), "{case}");
            }
            close(&mut table, (id, at), &copy, false);
            assert!(crate::shared::shared().unwrap().going_of(id).is_empty(), "{case}");
            if cancel {
                assert_eq!(std::fs::read(&path).unwrap(), b"abc");
            } else {
                assert!(!path.try_exists().unwrap(), "{case}");
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// 另一槽先关，这边还拿着。照 Table::quit 和 left_to_others 交出收尾责任。
    fn leave_mark(peer: &crate::shared::Shared, open: usize, name: &crate::shared::Going) {
        let claimed = peer.opens_quit(Some(open), name).unwrap();
        peer.going_leave(claimed, name.id);
    }

    /// XO/marked_there：接收方设删除再先关，原方的账还在，下一次看要认出对方留下的标记。
    #[test]
    fn xgone_receiver_marked_and_closed_first() {
        let root = folder("xgone-peer");
        let path = root.join("marked_there");
        std::fs::write(&path, b"abc").unwrap();
        let mut table = table();
        let (file, id, at) = add(&mut table, &path, true);
        let peer = crate::shared::shared().unwrap().another();
        let name = table.going(id, at, None).unwrap();
        let open = peer.opens_put(id, name.name).unwrap();
        assert!(peer.going_put(&name));
        leave_mark(&peer, open, &name);
        assert_eq!(table.dooms(id, at), (true, 1));
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        close(&mut table, (id, at), &file, false);
        assert!(!path.try_exists().unwrap() && peer.going_of(id).is_empty());
        std::fs::remove_dir(root).unwrap();
    }

    /// XO/unmarked_on_close、back：打开时带的 FILE_DELETE_ON_CLOSE 跟着文件对象走，
    /// 普通 FileDispositionInfo 取消不了，交还给原方也要等最后一份关了才删。
    #[test]
    fn xgone_on_close_survives_unmark_and_round_trip() {
        let root = folder("xgone-close");
        let mut table = table();
        for (case, back) in [("unmarked_on_close", false), ("back", true)] {
            let path = root.join(case);
            std::fs::write(&path, b"abc").unwrap();
            let (file, id, at) = add(&mut table, &path, true);
            assert!(table.leaves(id, at, file.as_raw_fd(), None));
            let copy = pass_and_close(&mut table, &path, (file, id, at), Delete::OnClose);
            let (last, id, at) = if back {
                pass_and_close(&mut table, &path, copy, Delete::OnClose)
            } else {
                table.doom(copy.1, copy.2, false).unwrap();
                copy
            };
            assert!(!table.doomed_at(&path), "{case}");
            assert_eq!(std::fs::read(&path).unwrap(), b"abc", "{case}");
            close(&mut table, (id, at), &last, false);
            assert!(!path.try_exists().unwrap(), "{case}");
        }
        std::fs::remove_dir(root).unwrap();
    }

    /// Apple fstatat(2)、F_GETPATH。只验按路径和建立时间算号这一步，模拟没有固定号的盘。
    /// 已开目录换了名字，算出来的号要和从新位置查的一样，不能取到旧位置的新文件。
    #[test]
    fn number_in_moved_parent() -> io::Result<()> {
        use std::fs;
        let root = folder("number-parent");
        let [old, moved] = ["old", "moved"].map(|n| root.join(n));
        fs::create_dir(&old)?;
        let path = old.join("doc");
        fs::write(&path, "first")?;
        let dir = fs::File::open(&old)?;
        let at = Spot { folder: dir.as_raw_fd(), path: &path };
        let mut table = table();
        assert_eq!(table.id_at(at, false), table.id_at(&path, false));
        fs::rename(&old, &moved)?;
        fs::create_dir(&old)?;
        fs::write(&path, "second")?;
        let expected = table.id_at(&moved.join("doc"), false).ok_or(io::ErrorKind::NotFound)?;
        assert_ne!(Some(expected), table.id_at(&path, false));
        assert_eq!(Some(expected), table.id_at(at, false));
        fs::remove_dir_all(root)
    }

    /// 没有固定文件号的盘，账不按号记：同一个文件改了名、从别处再开还是那一条，原处后来的文件是另一条，删也只删自己的。
    /// 真的 FAT32、exFAT 见 tests/symlinks.rs 的 on_a_disk_without_lasting_file_numbers
    #[test]
    fn a_disk_without_lasting_numbers_is_kept_by_path() {
        let root = folder("moving");
        let (x, y) = (root.join("x"), root.join("y"));
        std::fs::write(&x, "x").unwrap();
        let mut table = table();
        let (a, first, at) = add(&mut table, &x, false);
        assert_ne!(first.1, x.metadata().unwrap().ino());
        assert_eq!(table.known_at(&x), Some(first));
        std::fs::rename(&x, &y).unwrap();
        std::fs::write(&x, "new").unwrap();
        assert_eq!((table.known_at(&x), table.known_at(&y)), (None, Some(first)));
        let (b, again, same) = add(&mut table, &y, false);
        assert_eq!((again, same), (first, at));
        let (c, other, own) = add(&mut table, &x, false);
        assert_ne!(other, first);
        assert_eq!((table.known_at(&x), table.known_at(&y)), (Some(other), Some(first)));
        close(&mut table, (first, at), &a, true);
        assert!(y.exists());
        close(&mut table, (again, same), &b, false);
        assert!(!y.exists() && x.exists());
        close(&mut table, (other, own), &c, false);
        assert!(x.exists() && table.files.is_empty() && table.watched.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 设了删除、几个打开都关了，正好别的进程来看它（每次打开、盖掉别的文件都看）：不会当成没人管的擦掉，该删的删了
    #[test]
    fn looking_at_the_last_close_does_not_undo_a_delete() {
        let root = folder("looked");
        let x = root.join("x");
        let dev = root.metadata().unwrap().dev();
        let shared = crate::shared::shared().unwrap();
        // 盘上所有没有固定文件号的都看
        let look = || {
            std::thread::yield_now();
            !shared.going_here((dev, 0)).is_empty()
        };
        let mut left = 0;
        crate::files::tests::while_looking(look, || {
            for _ in 0..200 {
                std::fs::write(&x, "x").unwrap();
                let mut table = table();
                let (a, id, at) = add(&mut table, &x, false);
                let (b, again, same) = add(&mut table, &x, false);
                close(&mut table, (id, at), &a, true);
                close(&mut table, (again, same), &b, false);
                left += usize::from(x.exists());
            }
        });
        assert_eq!(left, 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 最后关的收尾以前再问一次：别的进程取消了的不删，那边也关了、关得比这边晚的归那边，还开着的留给那边，不再算这边的
    #[test]
    fn the_last_to_close_asks_again_before_deleting() {
        let Some(shared) = crate::shared::shared() else { return };
        let (root, there) = (folder("asks"), shared.another());
        let x = root.join("x");
        for what in ["", "cancelled", "closed", "open"] {
            std::fs::write(&x, "x").unwrap();
            let mut table = table();
            let (file, id, at) = add(&mut table, &x, true);
            table.doom(id, at, true).unwrap();
            let going = shared.going_of(id).pop().unwrap();
            let open = there.opens_put(id, going.name);
            table.link_mut(id, at).unwrap().1.count = 0;
            table.quit(id, at);
            match what {
                "cancelled" => there.going_drop(&going),
                "closed" => assert!(there.opens_quit(open, &going).is_some()),
                _ => {}
            }
            if !matches!(what, "open" | "closed") {
                there.opens_take(open.unwrap());
            }
            table.go(id, at, file.as_raw_fd(), false, None);
            assert_eq!(x.exists(), !what.is_empty(), "{what}");
            if what == "open" {
                there.opens_take(open.unwrap());
                assert_eq!(there.going_claim(id).len(), 1, "谁都可以接着收");
            }
            shared.going_drop(&going);
            close(&mut table, (id, at), &file, false);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Server 2025 的 chromium/xgone.c：marked_there 最后删，unmarked_there 取消后留。
    /// 同时占完另一槽留给删除的所有位置。打开记录能复用时，原来的待删名还得留给最后关的人。
    #[test]
    fn reusing_a_reserved_open_keeps_both_deletions_separate() {
        use crate::shared::KEEP;
        let root = folder("reserved");
        let mut table = table();
        let shared = crate::shared::shared().unwrap();
        let peer = shared.another();
        let fillers = peer.fill_regular_opens();
        let mut held: Vec<(_, _, _, Option<usize>)> = Vec::new();
        for n in 0..KEEP + 2 {
            let path = root.join(n.to_string());
            std::fs::write(&path, [n as u8]).unwrap();
            let (file, id, at) = add(&mut table, &path, true);
            let name = table.going(id, at, None).unwrap();
            // 续表还有空位。普通打开应去续表，只有设了删除的才能复用槽内刚空出的那一格。
            let extra = fillers.len() + KEEP;
            let expected = if n >= KEEP {
                let spill = peer.opens_add(id, name.name, true).unwrap();
                assert!(spill >= extra);
                peer.opens_take(spill);
                let (_, _, first, open) = &mut held[n - KEEP];
                let released = open.take().unwrap();
                leave_mark(&peer, released, first);
                assert!(table.doomed_at(&first.path));
                released
            } else {
                fillers.len() + n
            };
            let regular = peer.opens_put(id, name.name).unwrap();
            assert!(regular >= extra);
            peer.opens_take(regular);
            let open = peer.opens_add(id, name.name, true).unwrap();
            assert_eq!(open, expected);
            assert!(peer.going_put(&name));
            assert!(shared.opened_elsewhere(id, Some(&name.name)));
            held.push((file, at, name, Some(open)));
        }
        // 倒着关。第一对旧删新留，第二对旧留新删。光数剩几份查不出删错了谁。
        for (n, (file, at, name, open)) in held.into_iter().enumerate().rev() {
            let id = name.id;
            if let Some(open) = open {
                leave_mark(&peer, open, &name);
            }
            assert!(!shared.opened_elsewhere(id, None));
            assert!(peer.going_claim(id).is_empty());
            assert_eq!(peer.going_of(id).as_slice(), std::slice::from_ref(&name));
            assert_eq!(std::fs::read(&name.path).unwrap(), [n as u8]);
            let cancel = if n >= KEEP { n == KEEP } else { n % 2 == 1 };
            if cancel {
                table.doom(id, at, false).unwrap();
            }
            close(&mut table, (id, at), &file, false);
            assert!(peer.going_of(id).is_empty());
            assert_eq!(name.path.try_exists().unwrap(), cancel, "第 {n} 号");
            if cancel {
                assert_eq!(std::fs::read(&name.path).unwrap(), [n as u8]);
            }
        }
        assert!(table.files.is_empty() && table.watched.is_empty());
        fillers.into_iter().for_each(|open| peer.opens_take(open));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// writing_7_MoveFileEx、other_open_name_covered：已打开的名字和另一名分开记。
    /// 反复开另一名失败不能堆积本地记录，不能影响原来的 fd、监看和登记。
    #[test]
    fn failed_alias_does_not_keep_a_local_name() -> io::Result<()> {
        let shared = crate::shared::shared().ok_or(io::ErrorKind::NotFound)?;
        let there = shared.another();
        let root = folder("failed-alias");
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::write(&a, "original")?;
        std::fs::hard_link(&a, &b)?;
        let mut table = table();
        let (file, id, at) = add(&mut table, &a, true);
        let through = Through::real(b.clone());
        let watch = table.watched.len();
        for _ in 0..8 {
            let other = std::fs::File::open(&b)?;
            let fd = other.as_raw_fd();
            let noted = note(table.ears, fd, (&stat(fd).unwrap(), now()), true, &through, true).unwrap();
            let old = crate::shared::ROOM_LEFT.replace(0);
            let result = table.enter(noted, &through);
            crate::shared::ROOM_LEFT.set(old);
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::OutOfMemory);
            let opens = &table.files[&id];
            assert_eq!((opens.links.len(), opens.fds.len(), table.watched.len()), (1, 1, watch));
            assert!(there.opened_elsewhere(id, Some(&proof_at(&a))));
            assert!(!there.opened_elsewhere(id, Some(&proof_at(&b))));
        }
        let (again, _, alias) = add(&mut table, &b, true);
        assert!(there.opened_elsewhere(id, Some(&proof_at(&b))));
        close(&mut table, (id, alias), &again, false);
        close(&mut table, (id, at), &file, false);
        assert!(table.files.is_empty() && table.watched.is_empty());
        std::fs::remove_dir_all(root)
    }

    /// 一个进程开得太多、共用的表里放不下的：设了删除，别的进程就看得到它拿着，不替它删，谁都取消得了
    /// （真 Windows Server 2025：开着一千一百个文件，再设一个删除）
    #[test]
    fn a_delete_in_a_crowded_process_is_seen_by_others() {
        let Some(shared) = crate::shared::shared() else { return };
        let (root, there) = (folder("crowded-seen"), shared.another());
        let x = root.join("x");
        for who in ["自己取消", "别人取消", "没人取消"] {
            std::fs::write(&x, "precious").unwrap();
            let mut table = table();
            let (file, id, at) = add(&mut table, &x, true);
            table.unlist_for_test(id, at);
            crate::shared::ROOM_LEFT.set(crate::shared::KEEP);
            assert!(!there.opened_elsewhere(id, None));
            table.doom(id, at, true).unwrap();
            crate::shared::ROOM_LEFT.set(usize::MAX);
            assert!(there.opened_elsewhere(id, None) && there.going_claim(id).is_empty());
            // 来看过的擦掉没人拿着的，这个还记着
            there.going_here(id);
            assert_eq!(there.going_of(id).len(), 1, "{who}");
            match who {
                "自己取消" => table.doom(id, at, false).unwrap(),
                "别人取消" => there.going_drop(&there.going_of(id)[0]),
                _ => {}
            }
            close(&mut table, (id, at), &file, false);
            assert_eq!((x.exists(), there.going_of(id).len()), (who != "没人取消", 0), "{who}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 预留的打开名也满了，不能留下别人取消不了的删除。等到有空位再设，取消和交给最后关的人都照常。
    #[test]
    fn a_delete_can_be_retried_when_a_reserved_open_is_free() {
        let Some(shared) = crate::shared::shared() else { return };
        let (root, there) = (folder("crowded"), shared.another());
        let x = root.join("x");
        for (cancelled, still_there) in [(true, false), (false, false), (false, true)] {
            std::fs::write(&x, "precious").unwrap();
            let mut table = table();
            let (file, id, at) = add(&mut table, &x, true);
            let (again, _, same) = add(&mut table, &x, true);
            assert_eq!(same, at);
            table.unlist_for_test(id, at);
            let open = there.opens_put(id, proof_at(&x)).unwrap();
            crate::shared::ROOM_LEFT.set(0);
            assert_eq!(table.doom(id, at, true), Err(Status::INSUFFICIENT_RESOURCES));
            assert_eq!(table.dooms(id, at), (false, 0));
            assert!(there.going_of(id).is_empty());
            // 带关时删的那一个先关
            close(&mut table, (id, at), &again, true);
            assert!(x.exists() && there.going_of(id).is_empty());
            if !still_there {
                there.opens_take(open);
            }
            assert!(there.going_claim(id).is_empty(), "那边关了，不替这边删");
            assert_eq!(table.dooms(id, at), (false, 0));
            crate::shared::ROOM_LEFT.set(1);
            table.doom(id, at, true).unwrap();
            assert_eq!(there.going_of(id).len(), 1);
            if cancelled {
                table.doom(id, at, false).unwrap();
            }
            close(&mut table, (id, at), &file, false);
            assert_eq!(x.exists(), cancelled || still_there);
            // 那边还开着的，归那边删
            assert_eq!(shared.going_of(id).len(), usize::from(still_there));
            if still_there {
                there.opens_take(open);
                assert_eq!(there.going_claim(id).len(), 1);
                there.going_drop(&there.going_of(id)[0]);
            }
            crate::shared::ROOM_LEFT.set(usize::MAX);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 设了删除的名字已经给别的程序删了，文件经另一个名字还给别的进程开着：关的时候不留给它，不然那边一直当有一个名字正在删。
    /// 自己还有别的打开的也不说，说了会认到剩下的那个名字头上
    #[test]
    fn a_name_already_gone_is_not_left_to_others() {
        let Some(shared) = crate::shared::shared() else { return };
        let (root, there) = (folder("gone"), shared.another());
        let (s, k) = (root.join("s"), root.join("k"));
        for (still_open, doomed) in [(false, true), (false, false), (true, false)] {
            let _ = std::fs::remove_file(&s);
            std::fs::write(&s, "x").unwrap();
            std::fs::hard_link(&s, &k).unwrap();
            let mut table = table();
            let (file, id, at) = add(&mut table, &k, true);
            let rest = still_open.then(|| add(&mut table, &k, true));
            if doomed {
                table.doom(id, at, true).unwrap();
            }
            std::fs::remove_file(&k).unwrap();
            assert_eq!(table.dooms(id, at).1, 0, "没了的不算在正在删的里头");
            // 没在共用的表里说成的（满了）也一样
            table.link_mut(id, at).unwrap().1.doomed = true;
            assert_eq!(table.dooms(id, at).1, 0, "没说成的也不算");
            table.link_mut(id, at).unwrap().1.doomed = doomed;
            for name in [proof_at(&s), Proof::default(), unnamed(true, now())] {
                let open = there.opens_put(id, name).unwrap();
                assert!(!table.elsewhere(id, at));
                there.opens_take(open);
            }
            let open = there.opens_put(id, proof_at(&s)).unwrap();
            close(&mut table, (id, at), &file, !doomed);
            assert!(there.going_of(id).is_empty() && s.exists() && !table.doomed_at(&s));
            if let Some((file, id, at)) = rest {
                close(&mut table, (id, at), &file, false);
                assert!(there.going_of(id).is_empty() && s.exists());
            }
            there.opens_take(open);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 设了删除以后凭据换了的（文件多了、少了名字，给别人搬到别的文件夹里）：共用的表里还是那一笔，跟着换，删完擦得掉。
    /// 攒下来擦不掉的，满了以后别的进程设的删除就没人看得到
    #[test]
    fn a_name_that_changed_is_still_one_record() {
        let Some(shared) = crate::shared::shared() else { return };
        let (root, there) = (folder("changed"), shared.another());
        let (x, y, d) = (root.join("x"), root.join("y"), root.join("d"));
        std::fs::create_dir(&d).unwrap();
        for what in ["more", "fewer", "away", "renamed"] {
            std::fs::write(&x, "x").unwrap();
            if what != "more" {
                std::fs::hard_link(&x, &y).unwrap();
            }
            let mut table = table();
            let (file, id, at) = add(&mut table, &x, true);
            let open = there.opens_put(id, proof_at(&x)).unwrap();
            table.doom(id, at, true).unwrap();
            let now = match what {
                "more" => std::fs::hard_link(&x, &y).map(|()| x.clone()),
                "fewer" => std::fs::remove_file(&y).map(|()| x.clone()),
                "away" => std::fs::rename(&x, d.join("x")).map(|()| d.join("x")),
                _ => std::fs::rename(&x, root.join("z")).map(|()| root.join("z")),
            };
            let now = now.unwrap();
            // 给别人搬走了的，时间换了：没盯着只剩一个名字的，认不准就不删
            let found = table.find(id, at);
            assert_eq!(found.is_some(), what != "away", "{what}");
            assert_eq!(shared.going_of(id).len(), 1, "{what}");
            assert_eq!(table.doomed_at(&now), what != "away", "{what}");
            there.opens_take(open);
            close(&mut table, (id, at), &file, false);
            assert_eq!((now.exists(), shared.going_of(id).len()), (what == "away", 0), "{what}");
            let _ = (std::fs::remove_file(&now), std::fs::remove_file(&y));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 别的底座进程把文件搬到别的文件夹里，名字加进文件夹的时间就换了：它替大家把共用的表里的换过来，这边照样认得出、删得掉
    /// （真 Windows Server 2025：有两个硬链接名的，别的进程搬走以后，拿着的照样改得了名、删得掉）；没记名字的也认得出，盖不掉
    #[test]
    fn a_name_moved_by_another_process_is_still_known() {
        let Some(shared) = crate::shared::shared() else { return };
        let (root, there) = (folder("moved-away"), shared.another());
        let (x, y, d) = (root.join("x"), root.join("y"), root.join("d"));
        std::fs::create_dir(&d).unwrap();
        let to = d.join("x");
        for deletes in [true, false] {
            std::fs::write(&x, "x").unwrap();
            let mut table = table();
            let file = std::fs::File::open(&x).unwrap();
            let (fd, through) = (file.as_raw_fd(), Through::Path { path: x.clone(), direct: false });
            let noted = note(table.ears, fd, (&stat(fd).unwrap(), now()), true, &through, deletes).unwrap();
            let (id, at) = table.enter(noted, &through).unwrap().unwrap();
            std::fs::hard_link(&x, &y).unwrap();
            let going = |path: &Path| crate::shared::Going {
                id,
                steady: true,
                loan: None,
                kept: false,
                folder: path.parent().unwrap().metadata().unwrap().ino(),
                name: proof_at(path),
                path: path.to_path_buf(),
            };
            let old = going(&x);
            std::fs::rename(&x, &to).unwrap();
            assert!(!table.open_at(&to, true, id), "那边还没说");
            // 还有一个进程设了删除的，那一笔也跟着换
            let another = shared.another();
            assert!(another.going_put(&old));
            there.name_follow(&old, &going(&to));
            assert_eq!(shared.going_of(id), [going(&to)]);
            another.going_drop(&going(&to));
            // Mac 答的多半是后加、刚找过的这个
            std::fs::hard_link(&to, d.join("later")).unwrap();
            std::fs::File::open(d.join("later")).unwrap();
            assert!(table.open_at(&to, true, id) && !table.open_at(&y, true, id));
            if deletes {
                assert_eq!(table.find(id, at).unwrap(), to);
                table.doom(id, at, true).unwrap();
                assert!(table.doomed_at(&to) && !table.doomed_at(&y));
            }
            close(&mut table, (id, at), &file, false);
            assert_eq!((to.exists(), shared.going_of(id).len()), (!deletes, 0));
            let _ = [&to, &y, &d.join("later")].map(std::fs::remove_file);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 几个进程抢着删一个名字时，Mac 按它的号偶尔答回文件的另一个名字，偶尔把一个名字的号答成另一个的（本机都量到过）：
    /// 加进来的时间对不上的不是它，照着删就删掉了最后一份
    #[test]
    fn a_number_that_leads_to_another_name_is_not_believed() {
        let root = folder("another");
        let (q, s) = (root.join("q"), root.join("s"));
        std::fs::write(&q, "x").unwrap();
        std::fs::hard_link(&q, &s).unwrap();
        let file = std::fs::File::open(&s).unwrap();
        let live = Live::of(file.as_raw_fd(), true).unwrap();
        let name = Live::stamp(s.clone(), &live.look(&s).unwrap(), false, None);
        assert_eq!(name.find(&live).unwrap().0, s);
        let other = look(&q).unwrap().own;
        // 记着的是 s，号却问到 q
        let mixed = Name { own: other, ..name.clone() };
        std::fs::remove_file(&s).unwrap();
        std::fs::hard_link(&q, &s).unwrap();
        assert!(mixed.find(&live).is_none() && name.find(&live).is_none(), "同名的是后来的另一个");
        std::fs::remove_file(&s).unwrap();
        let live = Live::of(file.as_raw_fd(), true).unwrap();
        assert!(Name { own: other, ..name.clone() }.find(&live).is_none() && name.find(&live).is_none());
        // 刚开的也一样：号一样、时间不一样的是两个名字
        let fresh = Live::stamp(q.clone(), &live.look(&q).unwrap(), false, None);
        assert_ne!(Name { own: Some(1), ..name.clone() }.same(&Name { own: Some(1), ..fresh.clone() }), Some(true));
        let handed = Handed { own: other, ..Handed::of(&name) };
        assert!(handed.find(file.as_raw_fd()).is_none());
        assert_eq!(Handed::of(&fresh).find(file.as_raw_fd()), Some(q));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 没记名字的打开记着是几时开的：以后加的名字不是它。钟往回拨过的，按文件最后一次改状态的时候算，还认得出开着的那个
    #[test]
    fn an_open_remembers_when_it_was_the_only_name() {
        let root = folder("clock");
        let (x, y) = (root.join("x"), root.join("y"));
        std::fs::write(&x, "x").unwrap();
        let file = std::fs::File::open(&x).unwrap();
        let (fd, ears) = (file.as_raw_fd(), table().ears);
        let through = Through::Path { path: x.clone(), direct: false };
        let opened = |stat: &libc::stat, then| match note(ears, fd, (stat, then), true, &through, false).unwrap().kept {
            Kept::Unnamed(then) => unnamed(true, then),
            kept => panic!("{kept:?}"),
        };
        let first = opened(&stat(fd).unwrap(), now());
        assert!(first.same(&proof_at(&x)));
        // 钟拨回到 1970 年：开的那一刻比名字加进来还早
        assert!(opened(&stat(fd).unwrap(), 5).same(&proof_at(&x)));
        std::fs::hard_link(&x, &y).unwrap();
        assert!(first.same(&proof_at(&x)) && !first.same(&proof_at(&y)));
        // 时间只到秒的盘（HFS+）：几时开的说明不了什么，记名字
        let whole = libc::stat { st_nlink: 1, st_ctime_nsec: 0, ..stat(fd).unwrap() };
        assert!(matches!(note(ears, fd, (&whole, now()), true, &through, false).unwrap().kept, Kept::Named(_)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 没有固定文件号的盘，位置和路径对不上的也认得出：来的时候位置给删了还开着的占着、那个又先关了的，上层文件夹改了名的
    #[test]
    fn a_file_away_from_its_place_is_still_known() {
        let root = folder("astray");
        let (d, e) = (root.join("d"), root.join("e"));
        std::fs::create_dir(&d).unwrap();
        let x = d.join("X");
        std::fs::write(&x, "old").unwrap();
        let mut table = table();
        let (a, gone, at) = add(&mut table, &x, false);
        std::fs::remove_file(&x).unwrap();
        std::fs::write(&x, "new").unwrap();
        let (b, id, first) = add(&mut table, &x, false);
        assert_ne!(id, gone);
        close(&mut table, (gone, at), &a, false);
        assert_eq!(table.known_at(&x), Some(id));
        let (c, again, second) = add(&mut table, &x, false);
        assert_eq!((again, second), (id, first));
        let (f, up, one) = add(&mut table, &d, false);
        let (y, z) = (d.join("y"), e.join("y"));
        std::fs::write(&y, "y").unwrap();
        let (g, inside, two) = add(&mut table, &y, false);
        std::fs::rename(&d, &e).unwrap();
        assert_eq!(table.known_at(&z), Some(inside));
        let (h, same, three) = add(&mut table, &z, false);
        assert_eq!((same, three), (inside, two));
        for (id, at, file) in [(id, first, &b), (id, first, &c), (up, one, &f), (inside, two, &g), (inside, two, &h)] {
            close(&mut table, (id, at), file, false);
        }
        assert!(table.files.is_empty() && table.watched.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 加进文件夹的时间，只到秒的（HFS+）不算凭据：新加的硬链接把原来那个的时间抄过去，一秒里加的也都一样
    #[test]
    fn times_in_whole_seconds_tell_nothing() {
        let seen = |names, own, added| {
            Seen { file: (1, 2), symlink: false, folder: 3, own, added: Some(added), names, spelled: true }.telling()
        };
        assert_eq!(seen(1, None, (924, 0)), None);
        assert_eq!(seen(1, None, (924, 7)), Some((924, 7)));
        assert_eq!(seen(2, Some(9), (924, 7)), Some((924, 7)));
        // 几个名字又分不出号的（符号链接），Mac 答的不知道是哪个的
        assert_eq!(seen(2, None, (924, 7)), None);
    }

    /// 号要核对过才算：答的是另一个名字的号（HFS+ 偶尔这样）、别的文件夹里同名的，都不能信
    #[test]
    fn a_number_of_another_name_is_not_trusted() {
        let root = folder("sure");
        std::fs::create_dir(root.join("d")).unwrap();
        let (s, k, same) = (root.join("s"), root.join("k"), root.join("d").join("s"));
        std::fs::write(&s, "old").unwrap();
        std::fs::hard_link(&s, &k).unwrap();
        std::fs::hard_link(&s, &same).unwrap();
        let file = std::fs::File::open(&s).unwrap();
        let live = Live::of(file.as_raw_fd(), true).unwrap();
        let mine = look(&s).unwrap();
        assert!(mine.own.is_some());
        assert_eq!(live.sure((&s).into(), mine), mine);
        // 只有时间到秒的盘（HFS+）要核对
        let whole = |seen: Seen| Seen { added: seen.added.map(|(second, _)| (second, 0)), ..seen };
        for other in [&k, &same] {
            let wrong = look(other).unwrap();
            assert_ne!(wrong.own, mine.own);
            assert_eq!(live.sure((&s).into(), whole(wrong)), mine);
        }
        // 核对时名字没了：答没有，不说上面还是它
        std::fs::remove_file(&s).unwrap();
        assert_eq!(live.sure((&s).into(), whole(mine)).own, None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 开到以后、记进账以前，名字给别人动了（规矩 4）：路径上不是它了的要重新打开；还是它、只是另一个名字没了的，
    /// 照样认得出是经哪个名字开的（真 Windows Server 2025：一边开一边改名 4000 回、一边开一边删另一个名字 2000 回，
    /// 开成了的都删得掉）。自己刚建的不能重新打开，跟着改过的名字
    #[test]
    fn a_name_changed_while_opening_is_opened_again() {
        let root = folder("opening");
        let (s, k, z) = (root.join("s"), root.join("k"), root.join("z"));
        let mut table = table();
        let ears = table.ears;
        let through = Through::Path { path: s.clone(), direct: false };
        let open = |path: &Path| std::fs::File::open(path).unwrap();
        let noted = |file: &std::fs::File, stat: &libc::stat, through| {
            note(ears, file.as_raw_fd(), (stat, now()), true, through, true)
        };
        let stat = |file: &std::fs::File| super::stat(file.as_raw_fd()).unwrap();
        for before_looking in [true, false] {
            std::fs::write(&s, "old").unwrap();
            let file = open(&s);
            let seen = stat(&file);
            if before_looking {
                std::fs::rename(&s, &z).unwrap();
                assert!(noted(&file, &seen, &through).is_none());
            } else {
                let noted = noted(&file, &seen, &through).unwrap();
                std::fs::rename(&s, &z).unwrap();
                assert!(table.enter(noted, &through).unwrap().is_none());
            }
        }
        for step in 0..3 {
            let _ = std::fs::remove_file(&z);
            std::fs::write(&s, "old").unwrap();
            std::fs::hard_link(&s, &k).unwrap();
            let file = open(&s);
            let seen = stat(&file);
            let gone = || std::fs::remove_file(&k).unwrap();
            if step == 0 {
                gone();
            }
            let noted = noted(&file, &seen, &through).unwrap();
            if step == 1 {
                gone();
            }
            let (id, at) = table.enter(noted, &through).unwrap().unwrap();
            if step == 2 {
                gone();
            }
            assert_eq!(table.find(id, at), Some(s.clone()), "第 {step} 步");
            std::fs::rename(&s, &z).unwrap();
            assert_eq!(table.find(id, at), Some(z.clone()), "第 {step} 步");
            close(&mut table, (id, at), &file, true);
            assert!(!z.exists(), "第 {step} 步");
        }
        // 自己刚建的
        let through = Through::Made { path: s.clone(), direct: false };
        std::fs::write(&s, "new").unwrap();
        let file = open(&s);
        let seen = stat(&file);
        std::fs::rename(&s, &z).unwrap();
        let (id, at) = table.enter(noted(&file, &seen, &through).unwrap(), &through).unwrap().unwrap();
        assert_eq!(table.find(id, at), Some(z.clone()));
        close(&mut table, (id, at), &file, false);
        // 剩下的是后来加的硬链接：不是建的那个名字
        let file = open(&z);
        std::fs::hard_link(&z, &k).unwrap();
        std::fs::remove_file(&z).unwrap();
        // Mac 从此当它叫 k
        assert!(look(&k).is_some_and(|seen| seen.names == 1) && fd_path(file.as_raw_fd()) == Ok(k.clone()));
        let (id, at) = table.enter(noted(&file, &stat(&file), &through).unwrap(), &through).unwrap().unwrap();
        assert_eq!(table.find(id, at), None);
        close(&mut table, (id, at), &file, true);
        assert!(k.exists() && table.files.is_empty() && table.watched.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 没有固定文件号的盘上听到过名字被删的，比的是 Mac 里的同一个文件，号一样不算（规矩 7；FAT32 真的把号给了别人的见
    /// tests/symlinks.rs 的 on_a_disk_without_lasting_file_numbers）
    #[test]
    fn a_number_used_again_is_not_trusted() {
        let root = folder("again");
        let (d, e) = (root.join("d"), root.join("e"));
        std::fs::create_dir(&d).unwrap();
        std::fs::create_dir(&e).unwrap();
        let open = |path: &Path| std::fs::File::open(path).unwrap();
        let (a, b, c) = (open(&d), open(&d), open(&e));
        let same = |a: &std::fs::File, b: &std::fs::File| same_vnode(a.as_raw_fd(), b.as_raw_fd());
        assert_eq!((same(&a, &b), same(&a, &c)), (Some(true), Some(false)));
        // 别的程序正锁着的说不准
        let other = open(&d);
        // 安全：other 是打开的
        assert_eq!(unsafe { libc::flock(other.as_raw_fd(), libc::LOCK_EX) }, 0);
        assert_eq!((same(&a, &b), same(&c, &b)), (None, None));
        drop(other);
        let mut live = Live::of(a.as_raw_fd(), false).unwrap();
        // 号对得上，可不是同一个：拿 c 的 fd 冒充
        live.doubt = true;
        assert!(live.holds(&d));
        std::fs::rename(&d, root.join("f")).unwrap();
        assert!(live.holds(&root.join("f")) && !live.holds(&e));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 两个底座进程各有各的账，同时把一个文件的两个名字互相改成对方：剩下的正好一个，内容还在（真 Windows Server 2025 上 2000 回
    /// 都是剩一个）。一个删、一个把别的文件改过去盖上的，新文件都在
    #[test]
    fn two_processes_never_lose_the_file() {
        use crate::files::moves;
        let root = folder("two");
        let (s, k, t) = (root.join("s"), root.join("k"), root.join("t"));
        let left = || {
            let mut left: Vec<_> = root.read_dir().unwrap().flatten().map(|entry| entry.file_name()).collect();
            left.sort();
            left
        };
        let swap = |from: &Path, to: &Path| {
            let mut table = table();
            let through = Through::Path { path: from.to_path_buf(), direct: false };
            let Ok(file) = std::fs::File::open(from) else { return };
            let fd = file.as_raw_fd();
            let Some(noted) = note(table.ears, fd, (&stat(fd).unwrap(), now()), true, &through, true) else { return };
            let Some((id, at)) = table.enter(noted, &through).unwrap() else { return };
            for _ in 0..16 {
                let Some(ready) = table.ready((id, at, fd), None, None) else { break };
                let live = table.live(id, fd).unwrap();
                let Some(there) = live.look(to) else { break };
                let mut moved = || table.moved(id, at);
                if take_place_of(&live, (&ready.path, &ready.seen), (to, &there), &mut moved).is_some() {
                    break;
                }
            }
            table.close(id, at, fd, false, None);
        };
        // 走到一半发现不对的，拿走的放回去：原来的名字没了、换成别的文件了，另一个名字上的不是它了
        for turn in 0..3 {
            std::fs::write(&s, "DATA").unwrap();
            std::fs::hard_link(&s, &k).unwrap();
            let file = std::fs::File::open(&s).unwrap();
            let live = Live::of(file.as_raw_fd(), true).unwrap();
            let (from, there) = (live.look(&s).unwrap(), live.look(&k).unwrap());
            let changed = [&s, &s, &k][turn];
            std::fs::remove_file(changed).unwrap();
            if turn != 0 {
                std::fs::write(changed, "NEW").unwrap();
            }
            assert!(take_place_of(&live, (&s, &from), (&k, &there), &mut || Some(false)).is_none());
            let text = |path: &Path| std::fs::read_to_string(path).unwrap_or_default();
            assert_eq!((text(&s).as_str(), text(&k).as_str()), [("", "DATA"), ("NEW", "DATA"), ("DATA", "NEW")][turn]);
            left().iter().for_each(|name| std::fs::remove_file(root.join(name)).unwrap());
        }
        // 建硬链接的当口，源换成了别的文件：多建的收回，那个别的原样
        for replaces in [false, true] {
            std::fs::write(&s, "OLD").unwrap();
            let file = std::fs::File::open(&s).unwrap();
            let live = Live::of(file.as_raw_fd(), true).unwrap();
            std::fs::write(&t, "NEW").unwrap();
            let target = replaces.then(|| {
                std::fs::write(&k, "KEEP").unwrap();
                moves::Target::of(Metadata::direct(&k).unwrap())
            });
            std::fs::rename(&t, &s).unwrap();
            assert!(moves::link(&live, &s, &k, target, false).unwrap().is_none());
            if replaces {
                assert_eq!(std::fs::read(&k).unwrap(), b"KEEP");
                std::fs::remove_file(&k).unwrap();
            }
            assert_eq!((left(), std::fs::read_to_string(&s).unwrap()), (vec!["s".into()], "NEW".into()));
            std::fs::remove_file(&s).unwrap();
        }
        for turn in 0..400 {
            std::fs::write(&s, "DATA").unwrap();
            std::fs::hard_link(&s, &k).unwrap();
            std::thread::scope(|scope| {
                scope.spawn(|| swap(&s, &k));
                swap(&k, &s);
            });
            let left = left();
            assert!(left == ["s"] || left == ["k"], "第 {turn} 回 {left:?}");
            assert_eq!(std::fs::read_to_string(root.join(&left[0])).unwrap(), "DATA");
            std::fs::remove_file(root.join(&left[0])).unwrap();
        }
        for turn in 0..400u64 {
            std::fs::write(&s, "OLD").unwrap();
            std::fs::write(&t, "NEW").unwrap();
            let mut table = table();
            let (file, id, at) = add(&mut table, &s, true);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let until = std::time::Instant::now() + std::time::Duration::from_nanos(turn * 250 % 90_000);
                    while std::time::Instant::now() < until {}
                    std::fs::rename(&t, &s).unwrap();
                });
                table.leaves(id, at, file.as_raw_fd(), None);
                table.close(id, at, file.as_raw_fd(), false, None);
            });
            assert_eq!(
                (left(), std::fs::read_to_string(&s).unwrap()),
                (vec!["s".into()], "NEW".into()),
                "第 {turn} 回"
            );
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 几个名字的符号链接，名字没有号、时间也分不出：没要 DELETE 的打开自己不盯，别的打开盯着的，一样认得出再开的是同一个名字
    #[test]
    fn a_name_is_known_while_another_open_is_listening() {
        use std::os::unix::fs::OpenOptionsExt;
        let root = folder("listening");
        let (s, k) = (root.join("s"), root.join("k"));
        std::os::unix::fs::symlink("nowhere", &s).unwrap();
        std::fs::hard_link(&s, &k).unwrap();
        let mut table = table();
        let mut open = |path: &Path, deletes: bool| {
            let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_SYMLINK).open(path).unwrap();
            let through = Through::Path { path: path.to_path_buf(), direct: false };
            let fd = file.as_raw_fd();
            let noted = note(table.ears, fd, (&stat(fd).unwrap(), now()), true, &through, deletes).unwrap();
            let (id, at) = table.enter(noted, &through).unwrap().unwrap();
            (file, id, at)
        };
        let (watching, reading, again) = (open(&s, true), open(&k, false), open(&k, true));
        assert_eq!(reading.2, again.2);
        assert_ne!(watching.2, again.2);
        // 别的进程把 k 改成它自己、给它加硬链接：什么都没动，这边不该听到改名
        let live = table.live(again.1, again.0.as_raw_fd()).unwrap();
        let (known, seen) = (Untold::new(None), live.look(&k).unwrap());
        let who = Mover { live: &live, seen: &seen, untold: &known, moved: &mut || None };
        assert_eq!(crate::files::moves::rename(who, &k, &k, Onto::Itself).unwrap(), Some(()));
        assert_eq!(crate::files::moves::link(&live, &k, &root.join("z"), None, false).unwrap(), Some(()));
        assert_eq!(table.find(watching.1, watching.2), Some(s.clone()));
        // 经 k 开的还有一个，最后一个关了才删
        close(&mut table, (again.1, again.2), &again.0, true);
        assert!(k.symlink_metadata().is_ok());
        close(&mut table, (reading.1, reading.2), &reading.0, false);
        assert!(k.symlink_metadata().is_err() && s.symlink_metadata().is_ok());
        close(&mut table, (watching.1, watching.2), &watching.0, false);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
