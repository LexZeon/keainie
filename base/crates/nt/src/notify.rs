// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盯着一个文件夹（`NtNotifyChangeDirectoryFile`，文档「ReadDirectoryChangesW」「FILE_NOTIFY_INFORMATION」，[MS-FSA] 2.1.5.11）：
//! Mac 说「这个名字上出过这些事」（[`Happened`]，一个名字上的几件事合在一起说，次序不全），这里换成 Windows 的一条条
//! 「加了、没了、改了、改名以前、改名以后」，照程序要的种类挑，攒着等程序来拿（[`Watcher::take`]）。
//!
//! 分清「新的」和「本来就有的」：盯着的文件夹这一层，开始的时候列一遍名字（[`Watcher::has`]，只列名字，不看里面）；子文件夹里头的
//! 不去走（可能很大，还会碰到 Mac 要问用户的地方），看建的时间在不在开始盯以后。复制、解压会把建的时间抄成以前的，
//! 所以盘上给文件的号只增不减的，看号比开始盯那一刻的大不大（[`Watcher::numbered_from`]）；别的盘再看 Mac 说没说「建过」、
//! 是不是底座自己刚建的（[`Watcher::made`]）。硬链接的新名字沿用旧文件的号和时间，另记建成的名字和号（[`Watcher::linked`]）。
//!
//! 依据：上面的文档和 tools/nt-answers/w_watch.h 的题（题目名写在规则旁边）。

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::Status;
use std::time::Duration;

mod arrivals;

/// 文档「ReadDirectoryChangesW」的 dwNotifyFilter
pub const FILE_NAME: u32 = 0x1;
pub const DIR_NAME: u32 = 0x2;
pub const ATTRIBUTES: u32 = 0x4;
pub const SIZE: u32 = 0x8;
pub const LAST_WRITE: u32 = 0x10;
pub const LAST_ACCESS: u32 = 0x20;
pub const CREATION: u32 = 0x40;
pub const SECURITY: u32 = 0x100;
/// 文档「ZwNotifyChangeDirectoryFile」的 CompletionFilter 一共这几位（FILE_NOTIFY_VALID_MASK）
pub const VALID: u32 = 0xFFF;
/// 每条记录都要带上时间、大小、编号（文档「FILE_NOTIFY_EXTENDED_INFORMATION」）。我们的 ntdll 把 NtNotifyChangeDirectoryFileEx 的种类
/// 放在 CompletionFilter 的最高位里交下来，不另开一个系统调用
pub const EXTENDED: u32 = 0x8000_0000;
/// 短记录、长记录里名字以前占几个字节
const SHORT: usize = 12;
const LONG: usize = 84;
/// 长记录里从第 8 个字节起、上级的号以前的那一段：建、写、改、读四个时间，占多少、多大，属性、重解析标记，编号
pub type Details = [u8; 64];
/// 记着的名字最多这么多个，再多就从头记
const MOST_KNOWN: usize = 50_000;
/// 记着刚说过走了的几个
const MOST_GONE: usize = 64;
/// 留着等新名字的最多几个
const MOST_HALVES: usize = 4096;
/// 开始的时候最多记这一层的这么多个名字，再多当没列过
pub const MOST_LISTED: usize = 20_000;
/// 共用队列上复查一次要列完这一层；大目录留给原流按变动的名字查。
pub const MOST_RECHECKED: usize = 1024;
/// Mac 说的「建过」会在后来的事上接着挂一会儿：量过，建好 5 秒以后改它还带着，20 秒以后就没有了。
/// 开始盯了这么久，再听到的「建过」就不会是盯以前的
pub const FLAGS_LAST: Duration = Duration::from_secs(20);
/// 带着「建过」、建的时间却比开始盯早这么多（纳秒）：时间是抄来的，文件是新的
const COPIED: i128 = 30_000_000_000;

/// 文档「FILE_NOTIFY_INFORMATION」的 Action
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Added = 1,
    Removed = 2,
    Modified = 3,
    RenamedOld = 4,
    RenamedNew = 5,
}

/// 一个名字现在的样子。时间是 1970 年起的纳秒
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub id: u64,
    pub size: u64,
    pub written: i128,
    pub accessed: i128,
    pub created: i128,
    /// 状态（名字、权限、内容）最近一次改动
    pub changed: i128,
    pub mode: u32,
    /// 有几个硬链接名。文件夹的是里头有几项，不算
    pub links: u64,
}

/// 一个名字上出过的事
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Happened {
    /// 从盯着的文件夹算起，`\` 隔开
    pub name: Vec<u16>,
    /// 说的是哪个文件：名字上换过人的，旧的、新的各是一件。不知道的 None
    pub file: Option<u64>,
    /// 改名走了，可还在盯着的地方里：新名字 Mac 会在后面的一批里说
    pub around: bool,
    pub folder: bool,
    pub created: bool,
    pub removed: bool,
    pub renamed: bool,
    /// 内容改过
    pub written: bool,
    /// 属性、权限改过
    pub described: bool,
    /// 现在在不在、什么样
    pub now: Option<Now>,
}

impl Happened {
    /// 号是临时的（最高位是 1）：FAT32、exFAT 上的空文件没有自己的号，每改一次名换一个（本机量过）
    fn passing(&self) -> bool {
        self.file.is_some_and(|file| file >> 63 != 0)
    }

    /// 说的那个文件不在这个名字上了：没了、改走了，名字空着，或者已经是别的文件
    fn left(&self) -> bool {
        match (self.now, self.file) {
            (None, _) => true,
            (Some(now), Some(file)) => (self.renamed || self.removed) && !self.passing() && now.id != file,
            _ => false,
        }
    }

    /// 从这个名字改名走了，没说删了
    pub fn leaves(&self) -> bool {
        self.renamed && !self.removed && self.left()
    }
}

/// 一批里的一次改名：从第几件到第几件
#[derive(Debug, Clone, Copy)]
struct Rename {
    from: usize,
    to: usize,
    file: u64,
}

/// 一批里的改名。Mac 上一次改名是同一个文件在两个名字上的两件事，靠号配对，中间夹着别的不要紧。同一个文件改了几次的照先后串起来；
/// 两个名字对换的，来了的那件说在走了的前面。同一个文件的几次挨在一起、照先后排
fn renames_in(batch: &[Happened]) -> Vec<Rename> {
    let mut files: HashMap<u64, Vec<usize>> = HashMap::new();
    for (at, one) in batch.iter().enumerate().filter(|(_, one)| one.renamed) {
        if let Some(file) = one.file {
            files.entry(file).or_default().push(at);
        }
    }
    let mut all = Vec::new();
    for (file, events) in files {
        let (mut last, mut early) = (None, None);
        for at in events {
            let one = &batch[at];
            match last.take() {
                Some(from) => all.push(Rename { from, to: at, file }),
                None if !one.left() => early = Some(at),
                None => {}
            }
            last = (one.left() && !one.removed).then_some(at);
        }
        if let Some((from, to)) = last.zip(early) {
            all.push(Rename { from, to, file });
        }
    }
    all
}

/// 见过的一个名字：是哪一个文件，看过它的样子没有（开始列的只有名字和号）
#[derive(Debug, Clone, Copy)]
struct Known {
    id: u64,
    folder: bool,
    looked: Option<Now>,
    /// 当成本来就有的，没报过「加了」，可是说不准
    unsure: bool,
    /// 说过它来了，还没说过写了东西：Mac 说「写过」可能晚一批，那时名字都走了
    fresh: bool,
}

impl Known {
    /// Window/watch_write、watch_attributes_tree。和上回看到的比，记下这次的样子，答需不需要报修改。
    fn update(&mut self, one: &Happened, now: Now, since: i128, filter: u32) -> bool {
        let (written, described) = match self.looked {
            Some(was) => {
                let described = one.described && was.changed != now.changed;
                ((was.size, was.written) != (now.size, now.written), described || was.mode != now.mode)
            }
            // 没看过以前的样子：信 Mac 说的，开始盯以前的事说晚了的不算
            None if now.changed < since => (false, false),
            // 底座刷盘以后照原样再设一次改的时间（host 的 `MacFile::flush`），Mac 只说属性改过。
            // 说写过，改的时间却比开始盯还早：以前写的，这回只是改了名；写完又把时间设回去的，属性也说改过
            None if now.written < since => (one.written && one.described, one.described),
            None => (one.written || one.described && !one.folder, one.described),
        };
        let modified = written && filter & (SIZE | LAST_WRITE) != 0
            || described && filter & (ATTRIBUTES | SECURITY) != 0
            || self.retimed(one, now, since, filter);
        self.id = now.id;
        self.folder = one.folder;
        self.looked = Some(now);
        self.fresh &= !written;
        modified
    }

    /// 本来就在的，建立时间、看过的时间改过没有，程序又要听（tools/nt-answers/firefox/watchtime.c 的 `creation_*`、`access_*`：
    /// 别的时间、内容、属性改了不算）。没看过以前的样子的不知道改了哪一样，同属性一样信 Mac 说的，宁可多报
    fn retimed(&self, one: &Happened, now: Now, since: i128, filter: u32) -> bool {
        let (created, accessed) = match self.looked {
            Some(was) => (was.created != now.created, was.accessed != now.accessed),
            None => {
                let told = one.described && now.changed >= since;
                (told, told)
            }
        };
        filter & CREATION != 0 && created || filter & LAST_ACCESS != 0 && accessed
    }
}

fn known(id: u64, folder: bool, looked: Option<Now>) -> Known {
    Known { id, folder, looked, unsure: false, fresh: false }
}

/// Window/watch_case。仍按整串转大写的结果比，碰到不同就停，不另存两份名字。
fn differ_in_case(a: &[u16], b: &[u16]) -> bool {
    fn upper(name: &[u16]) -> impl Iterator<Item = char> + '_ {
        char::decode_utf16(name.iter().copied()).flat_map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER).to_uppercase())
    }
    a != b && upper(a).eq(upper(b))
}

/// 列出来的一个名字：名字、号、是不是文件夹
pub type Listed = (Vec<u16>, u64, bool);

/// Window/watch_replace、WD/save_over。宿主在这一层成功把普通文件改名盖到另一件上。
/// 名单本身分不出改名、删除再建链接，只有两边都对上这次操作才能提前交付。
#[derive(Debug, Clone)]
pub struct Saved {
    pub from: Vec<u16>,
    to: Vec<u16>,
    pub file: u64,
    replaced: u64,
}

impl Saved {
    pub fn new(from: Vec<u16>, to: Vec<u16>, file: u64, replaced: u64) -> Self {
        Self { from, to, file, replaced }
    }

    /// WD/save_over、Window/watch_between。同一正名可以每次另取临时名。不同正名不能借用彼此的名字。
    /// 上一稿的文件号可以是这次被盖掉的号，不能又当成新稿。
    fn follows(&self, earlier: &[Self]) -> bool {
        if earlier.len() >= MOST_GONE || self.from == self.to || self.file == self.replaced || self.file >> 63 != 0 {
            return false;
        }
        let mut previous = None;
        for old in earlier {
            if self.file == old.file || self.file == old.replaced {
                return false;
            }
            if self.to == old.to {
                previous = Some(old.file);
            } else if old.conflicts(self) || old.file == self.replaced || old.replaced == self.replaced {
                return false;
            }
        }
        previous.is_none_or(|file| self.replaced == file)
    }

    fn conflicts(&self, other: &Self) -> bool {
        self.from == other.from || self.from == other.to || self.to == other.from || self.to == other.to
    }
}

/// Window/watch_create、watch_between。记录本次复查前同层独占新建的名字、文件号，
/// 以及建成前已完成几次覆盖。文件号只认身份，不能拿它或改名顺序排新增。
#[derive(Default)]
pub struct Drafts(Vec<(Vec<u16>, u64, usize)>);

impl Drafts {
    pub fn record(&mut self, name: Vec<u16>, file: u64, after: usize) {
        if self.0.len() < MOST_GONE {
            self.0.push((name, file, after));
        }
    }

    pub fn includes(&self, name: &[u16], file: u64) -> bool {
        self.0.iter().any(|(draft, id, _)| *id == file && draft == name)
    }

    /// WD/save_over。要把新增提到别稿的改名前，夹在其间的每份新稿都得知道先后。
    /// 名单已见过的只略过第一次，临时名再用时必须先改走前稿。
    fn additions<'a>(&self, watcher: &Watcher, saves: &'a [Saved]) -> Option<Vec<(usize, &'a Saved)>> {
        // 每稿都在上一次覆盖后才新建时，仍交给 moved 在改名前补新增。
        let crosses = self.0.iter().any(|(name, file, after)| {
            saves.iter().skip(after.saturating_add(1)).any(|s| s.file == *file && s.from == *name)
        });
        if !crosses {
            return Some(Vec::new());
        }
        let unseen = |s: &Saved| watcher.known.get(&s.from).is_none_or(|old| old.id != s.file);
        let mut additions = Vec::new();
        let mut seen = HashSet::new();
        for (name, file, after) in &self.0 {
            let i = saves.iter().position(|s| s.file == *file && s.from == *name)?;
            if !seen.insert(*file)
                || *after > i
                || saves[*after..i].iter().any(|s| s.from == *name)
                || additions.last().is_some_and(|(step, _)| step > after)
            {
                return None;
            }
            if unseen(&saves[i]) {
                additions.push((*after, &saves[i]));
            }
        }
        if saves.iter().any(|s| unseen(s) && !seen.contains(&s.file)) {
            return None;
        }
        Some(additions)
    }
}

/// 名字在哪个文件夹里，和最后一段之前的部分
fn folder_of(name: &[u16]) -> &[u16] {
    &name[..name.iter().rposition(|&unit| unit == u16::from(b'\\')).unwrap_or(0)]
}

/// `name` 在文件夹 `folder` 里头，隔几层都算
fn is_inside(name: &[u16], folder: &[u16]) -> bool {
    name.strip_prefix(folder).is_some_and(|rest| rest.first() == Some(&u16::from(b'\\')))
}

/// Window/watch_rename、watch_between。名单先报过同一个文件的几次改名，
/// 原流才从第一个名字说起。只留一串不重复的名字，最多留到刚走的名字还能查到的数量。
#[derive(Debug)]
struct EarlyRenames {
    /// WD/save_over。原流还没确认的连续覆盖次数。普通改名是 0。
    saves: usize,
    file: u64,
    names: VecDeque<Vec<u16>>,
}

/// 一次盯：头一回要时给的条件一直用到句柄关掉（文档「ReadDirectoryChangesW」）
#[derive(Debug)]
pub struct Watcher {
    filter: u32,
    subtree: bool,
    /// 从什么时候开始盯
    since: i128,
    /// 开始盯那一刻盘上的号给到几了
    first: Option<u64>,
    /// 没人来拿时最多攒多少字节（头一回给的地方多大），超过就只记「变得太多」
    most: usize,
    /// 照名字排着：一个文件夹里头的挨在一起（[`Watcher::inside`]）
    known: BTreeMap<Vec<u16>, Known>,
    /// 起始时借打开的句柄补看了多少个原件。沿用单次复查的上限。
    opened_count: usize,
    /// Window/watch_delete_tree。程序列目录时顺带见到的，不能用掉为删除而打开的名额。
    scanned_count: usize,
    /// Window/watch_delete_tree。只读打开和按名查属性另外计数。同一单名原件不必再向盘问名字。
    looked_up: HashSet<u64>,
    /// 这一层开始的时候有什么都在 `known` 里：不在的就是新来的
    listed: bool,
    /// Window/watch_between。各正名单独等确认，普通改名仍只跟一串。
    early: Vec<EarlyRenames>,
    /// WD/save_over。已报过、又确实被下一稿覆盖的文件。只认那两个名字，沿用 gone 的上限。
    retired: VecDeque<EarlyRenames>,
    /// 底座自己在子文件夹里刚建的，还没听 Mac 说到。硬链接还要对上文件号
    made: HashMap<Vec<u16>, Option<u64>>,
    /// 刚说过没了的（走了的）：哪个名字上的哪个文件。Mac 同一件会再说一遍（本机量过），不说两次
    gone: VecDeque<(Vec<u16>, u64)>,
    /// 跟着文件夹走了的，开始盯以后才建的：哪个文件，原来在哪个文件夹里头、里头的哪儿。文件夹回来了，说到它不算新来的
    away: HashMap<u64, (u64, Vec<u16>)>,
    /// 改名走了、新名字还没说到的（[`Happened::around`]）
    halves: Vec<Happened>,
    /// Window/watch_rename。反过来，先听到新名、还在等旧名的。
    arrivals: Vec<arrivals::Arrival>,
    /// 说完一批，记着的在不在和刚才看的不一样的名字，和等过一回收拾没有（[`Watcher::tidy`]）
    doubts: HashMap<Vec<u16>, (Happened, bool)>,
    /// 开始盯过了 [`FLAGS_LAST`]
    settled: bool,
    /// FILE_NOTIFY_INFORMATION 串。下一条来了才补齐上一条的尾巴。
    changes: Vec<u8>,
    /// 末条的起点，交给程序时把这里的 NextEntryOffset 清零
    last: usize,
    lost: bool,
    /// 一条记录里名字以前占几个字节：[`SHORT`] 或 [`LONG`]
    header: usize,
    /// 长记录用：见过的名字那时候的样子，没了的那一条照它写
    details: HashMap<Vec<u16>, Details>,
}

/// 给程序的：状态码和写进它的地方的字节
#[derive(Debug, PartialEq, Eq)]
pub struct Taken {
    pub status: Status,
    pub bytes: Vec<u8>,
}

/// 一条记录占几个字节（文档「FILE_NOTIFY_INFORMATION」：三个 DWORD、名字，对齐到 4 个字节；长记录也是 4，twenty/dirchange.c）
fn record_size(header: usize, name: &[u16]) -> usize {
    (header + name.len() * 2).next_multiple_of(4)
}

fn word_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..)?.first_chunk().map(|word| u32::from_le_bytes(*word))
}

impl Watcher {
    pub fn new(filter: u32, subtree: bool, since: i128, most: usize) -> Watcher {
        Watcher {
            filter,
            subtree,
            since,
            first: None,
            most,
            known: BTreeMap::new(),
            opened_count: 0,
            scanned_count: 0,
            looked_up: HashSet::new(),
            listed: false,
            early: Vec::new(),
            retired: VecDeque::new(),
            made: HashMap::new(),
            gone: VecDeque::new(),
            away: HashMap::new(),
            halves: Vec::new(),
            arrivals: Vec::new(),
            doubts: HashMap::new(),
            settled: false,
            changes: Vec::new(),
            last: 0,
            lost: false,
            header: SHORT,
            details: HashMap::new(),
        }
    }

    /// 从头就要长记录（[`EXTENDED`]）
    pub fn extended(mut self) -> Watcher {
        self.header = LONG;
        self
    }

    pub fn is_extended(&self) -> bool {
        self.header == LONG
    }

    /// 长记录用：开始盯的时候 `name` 什么样
    pub fn remember_details(&mut self, name: Vec<u16>, details: Details) {
        if self.details.len() >= MOST_KNOWN {
            self.details.clear();
        }
        self.details.insert(name, details);
    }

    /// 长记录用：给程序以前，把攒着的每一条的时间、大小、编号填上（twenty/dirchange.c 的 each、deep）。还在的照现在的样子，没了的照最后一回
    /// 见到的；没见过的只有编号。`look` 答从盯着的文件夹算起的一个名字现在什么样，空名字是那个文件夹自己
    pub fn describe(&mut self, look: impl Fn(&[u16]) -> Option<Details>) {
        let mut at = 0;
        let mut renamed: Option<Details> = None;
        while let (Some(size), Some(action), Some(bytes)) =
            (word_at(&self.changes, at), word_at(&self.changes, at + 4), word_at(&self.changes, at + LONG - 4))
        {
            let end = at + LONG + bytes as usize;
            let Some(name) = self.changes.get(at + LONG..end) else { return };
            let name: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&unit| u16::from_le_bytes(unit)).collect();
            let here = action == Action::Added as u32 || action == Action::Modified as u32;
            let details = if here || action == Action::RenamedNew as u32 {
                let details = look(&name).or(renamed.take());
                if let Some(details) = details {
                    self.remember_details(name.clone(), details);
                }
                details
            } else {
                self.details.remove(&name).or_else(|| {
                    let (_, id) = self.gone.iter().rev().find(|(gone, _)| *gone == name)?;
                    let mut details = [0; 64];
                    details[56..].copy_from_slice(&id.to_le_bytes());
                    Some(details)
                })
            };
            renamed = details.filter(|_| action == Action::RenamedOld as u32);
            let parent = look(folder_of(&name));
            if let Some(room) = self.changes.get_mut(at + 8..at + 72) {
                room.copy_from_slice(&details.unwrap_or([0; 64]));
            }
            if let (Some(room), Some(parent)) = (self.changes.get_mut(at + 72..at + 80), parent) {
                room.copy_from_slice(&parent[56..]);
            }
            if at == self.last {
                return;
            }
            at += size as usize;
        }
    }

    /// 开始的时候这一层有什么
    pub fn has(&mut self, names: impl IntoIterator<Item = Listed>) {
        let known = |(name, id, folder)| (name, known(id, folder, None));
        self.known.extend(names.into_iter().map(known));
        self.listed = true;
    }

    /// 又列了一遍这一层（盯着的文件夹搬了家，中间可能漏听）：答和记着的对不上的名字，不在了的是几号文件、是不是文件夹，不在的排前面。
    /// 照它去看一眼再交给 [`Watcher::saw`]。开始没列过的比不了，从现在起算列过
    pub fn differs(&mut self, names: Vec<Listed>) -> Vec<(Vec<u16>, Option<u64>, bool)> {
        if !self.listed {
            self.has(names);
            return Vec::new();
        }
        let now: HashMap<&[u16], u64> = names.iter().map(|(name, id, _)| (name.as_slice(), *id)).collect();
        let top = self.known.iter().filter(|(name, _)| folder_of(name).is_empty());
        let mut gone: Vec<_> = top
            .filter(|(name, _)| !now.contains_key(name.as_slice()))
            .map(|(name, known)| (name.clone(), Some(known.id), known.folder))
            .collect();
        gone.sort();
        let new = names.iter().filter(|(name, id, _)| self.known.get(name).is_none_or(|known| known.id != *id));
        gone.extend(new.map(|(name, _, folder)| (name.clone(), None, *folder)));
        gone
    }

    /// Window/watch_write_names_only、watch_inside。只看这一层的名字，且起初列全、
    /// 文件号能认出原件的盘才补报。子目录、写入和时间都不能靠这一层的名单判断。
    pub fn can_check_names(&self) -> bool {
        !self.subtree
            && self.filter != 0
            && self.filter & !(FILE_NAME | DIR_NAME) == 0
            && self.listed
            && self.first.is_some()
            && self.early.iter().all(|early| early.names.len() <= MOST_GONE)
            && self.known.len() <= MOST_RECHECKED
    }

    /// 原流还欠名单报过的改名。旧事到达时不能撤掉下一次改名的 vnode 提示。
    pub fn waiting_for_rename(&self) -> bool {
        !self.early.is_empty()
    }

    /// Window/watch_between、WD/save_over。换临时名时要有新建次序的凭据，
    /// 或者名单已经见过这份稿，不用再补新增。
    pub fn can_queue_save(&self, earlier: &[Saved], save: &Saved, creation_known: bool) -> bool {
        if !save.follows(earlier) {
            return false;
        }
        if !creation_known
            && earlier.last().is_some_and(|old| old.from != save.from)
            && !self.known.get(&save.from).is_some_and(|old| old.id == save.file && !old.folder)
        {
            return false;
        }
        earlier.iter().any(|old| old.to == save.to)
            || self.known.get(&save.to).is_some_and(|old| old.id == save.replaced && !old.folder)
    }

    /// Window/watch_replace、watch_write_names_only。已经收到的改名不能再报；
    /// 唯一可消解的疑点是见过临时稿建成，去看时已经改名。
    pub fn can_check_saves(&self, saves: &[Saved]) -> bool {
        !saves.is_empty()
            && self.can_check_names()
            && self.names(false)
            && self.halves.is_empty()
            && !self.lost
            && self.early.iter().map(|early| early.saves).sum::<usize>() + saves.len() <= MOST_GONE
            && self.doubts.len() <= saves.len()
            && self.doubts.iter().all(|(name, (one, _))| {
                one.created
                    && one.now.is_none()
                    && !one.renamed
                    && !one.removed
                    && saves.iter().any(|save| save.from == *name && Some(save.file) == one.file)
            })
    }

    /// WD/save_over、Window/watch_between。先核每次改名的前身，再核整层末稿。
    /// 名单只能证实结果，次序来自宿主交来的成功操作。任一件存疑，整批等原流。
    fn matches_saves(&self, saves: &[Saved], names: &[Listed]) -> bool {
        let mut last = HashMap::new();
        let mut drafts = HashSet::new();
        let mut ids = HashSet::new();
        let mut known_drafts = 0;
        for (i, save) in saves.iter().enumerate() {
            let Saved { from, to, file, replaced } = save;
            if !save.follows(&saves[..i]) || !self.covers(from) || !self.covers(to) {
                return false;
            }
            // WD/save_over。旧号换了临时名，原流里的正名仍会撞号。这次等原流确认。
            if self.retired.iter().any(|old| old.file == *file) {
                return false;
            }
            ids.insert(*file);
            ids.insert(*replaced);
            let first = last.insert(to, *file).is_none();
            if first && !self.known.get(to).is_some_and(|old| !old.folder && old.id == *replaced) {
                return false;
            }
            // WD/save_over。各稿都要避开别件尚未确认的名字和文件号。
            // 接上上一批的末稿时，第一步须盖掉它，以后各步已由 follows 逐一核过。
            for early in &self.early {
                if early.saves == 0 || early.file == *file {
                    return false;
                }
                if early.names.back() == Some(to) {
                    if first && early.file != *replaced {
                        return false;
                    }
                } else if early.file == *replaced || early.names.contains(from) || early.names.contains(to) {
                    return false;
                }
            }
            // Window/watch_between。正名第一次出现和临时名第一次出现不一定是同一步。
            // 名单里的临时名只消耗一次，再用这个名字须核对新号。
            if drafts.insert(from) {
                if let Some(old) = self.known.get(from) {
                    if old.folder || old.id != *file {
                        return false;
                    }
                    known_drafts += 1;
                    continue;
                }
            }
            if self.first.is_none_or(|start| *file <= start)
                || self.gone.iter().any(|(name, id)| name == from && id == file)
            {
                return false;
            }
        }
        if names.len() + known_drafts != self.known.len() {
            return false;
        }
        let mut seen = HashSet::new();
        for (name, id, folder) in names {
            if !seen.insert(name) || drafts.contains(name) {
                return false;
            }
            if let Some(end) = last.remove(name) {
                if *id != end || *folder {
                    return false;
                }
            } else if ids.contains(id)
                || !self.known.get(name).is_some_and(|old| (old.id, old.folder) == (*id, *folder))
            {
                return false;
            }
        }
        last.is_empty()
    }

    /// Window/watch_replace、WD/save_over。临时稿还没报过就先报新增，再删旧稿、报改名。
    pub fn check_saves(&mut self, saves: &[Saved], names: &[Listed]) {
        self.check_prepared(saves, names, &Drafts::default());
    }

    /// Window/watch_between、watch_replace。新增和覆盖各按成功操作的次序交，核不全就一条也不交。
    pub fn check_prepared(&mut self, saves: &[Saved], names: &[Listed], drafts: &Drafts) {
        if !self.can_check_saves(saves) || !self.matches_saves(saves, names) {
            return;
        }
        let Some(additions) = drafts.additions(self, saves) else { return };
        let mut additions = additions.into_iter().peekable();
        // Window/watch_room_1。中途溢出会清空待确认的改名，仍要把后续中间稿记全，
        // 否则取走重扫通知后，迟到的旧稿会再次占住正名。
        let mut waiting = std::mem::take(&mut self.early);
        for (i, Saved { from, to, file, replaced }) in saves.iter().enumerate() {
            while let Some((_, draft)) = additions.next_if(|(step, _)| *step == i) {
                self.push(Action::Added, &draft.from);
                self.remember(&draft.from, Known { fresh: true, ..known(draft.file, false, None) });
            }
            self.doubts.remove(from);
            let mut count = 1;
            if let Some(index) = waiting.iter().position(|early| early.file == *replaced) {
                // WD/save_over。迟到的改名从上一稿自己的临时名出发，不能套用这一稿的名字。
                let previous = waiting.swap_remove(index);
                count += previous.saves;
                if self.retired.len() == MOST_GONE {
                    self.retired.pop_front();
                }
                self.retired.push_back(previous);
            }
            // Window/watch_room_1。写不下就交重扫，仍把名单推进到末稿。
            let left = Happened {
                name: from.clone(),
                file: Some(*file),
                created: !self.known.contains_key(from),
                ..Default::default()
            };
            let came = Happened { name: to.clone(), file: Some(*file), ..Default::default() };
            self.moved(&left, &came, *file, None);
            waiting.push(EarlyRenames { saves: count, file: *file, names: VecDeque::from([from.clone(), to.clone()]) });
        }
        if !self.lost {
            self.early = waiting;
        }
    }

    /// Window/watch_create、watch_delete、watch_rename、watch_case。事件流迟到时再列一次，
    /// 只认单个名字进出或同一文件的一对改名。没有改名凭据的替换和多步操作等原流说。
    /// 和原流共用 known、gone，后来收到同一件时不再报。
    pub fn check_names(&mut self, names: Vec<Listed>) {
        if !self.can_check_names() || self.has_doubts() || self.lost || self.known.len().abs_diff(names.len()) > 1 {
            return;
        }
        let mut came = None;
        let mut seen = HashSet::new();
        for (name, id, folder) in &names {
            if !seen.insert(name) || !self.covers(name) {
                return;
            }
            match self.known.get(name) {
                Some(old) if (old.id, old.folder) == (*id, *folder) => {}
                None if came.is_none() => came = Some((name, *id, *folder)),
                _ => return,
            }
        }
        let mut missing = self.known.iter().filter(|(name, _)| !seen.contains(*name));
        let left = missing.next().map(|(name, old)| Happened {
            name: name.clone(),
            file: Some(old.id),
            folder: old.folder,
            ..Default::default()
        });
        if missing.next().is_some() {
            return;
        }
        match (left, came) {
            (None, Some((name, id, folder))) if self.early.is_empty() => {
                self.remember(name, known(id, folder, None));
                if self.names(folder) {
                    self.push(Action::Added, name);
                }
            }
            (Some(old), None) if self.early.is_empty() => self.unpaired(&Happened { removed: true, ..old }),
            (Some(old), Some((name, id, folder))) if old.file == Some(id) && old.folder == folder => {
                // 留在原地的其他硬链接名也有这个号，光看号配不准。
                if names.iter().filter(|(_, file, _)| *file == id).count() != 1 {
                    return;
                }
                // 只续上一次的新名字。折回旧名、另一个文件和同时进出几件都等原流定序。
                let new = Happened { name: name.clone(), file: Some(id), folder, ..Default::default() };
                match self.early.as_mut_slice() {
                    [] => self.early.push(EarlyRenames {
                        saves: 0,
                        file: id,
                        names: VecDeque::from([old.name.clone(), name.clone()]),
                    }),
                    [early]
                        if early.file == id && early.names.back() == Some(&old.name) && !early.names.contains(name) =>
                    {
                        early.saves = 0;
                        early.names.push_back(name.clone());
                    }
                    _ => return,
                }
                // 缓冲不足时 moved 里的 lose 会一并清掉这串名字。
                self.moved(&old, &new, id, None);
            }
            _ => {}
        }
    }

    /// 这个盘给文件的号只增不减，开始盯那一刻给到 `id`：比它大的都是后来建的
    pub fn numbered_from(&mut self, id: u64) {
        self.first = Some(id);
    }

    /// Window/watch_delete_tree、watch_move_tree。只查还没见过的旧号，不能抢掉新建通知，
    /// 也不能用打开或列目录时的大小和时间盖掉尚未交付的写入。
    fn learning(&self) -> bool {
        self.subtree && self.names(false) && !self.lost && !self.settled && self.first.is_some()
    }

    fn old_number(&self, id: u64) -> bool {
        self.first.is_some_and(|first| id != 0 && id >> 63 == 0 && id <= first)
    }

    fn can_be_original(&self, name: &[u16], id: u64) -> bool {
        self.old_number(id)
            && !folder_of(name).is_empty()
            && !self.made.contains_key(name)
            && !self.gone.iter().any(|(gone, _)| gone == name)
            && !self.doubts.contains_key(name)
    }

    pub fn needs_original(&self, name: &[u16], id: u64) -> bool {
        self.learning()
            && self.opened_count < MOST_RECHECKED
            && self.known.len() < MOST_KNOWN
            && !self.known.contains_key(name)
            && self.can_be_original(name, id)
    }

    fn predates_watch(&self, now: Now) -> bool {
        now.links == 1 && now.changed > 0 && now.changed < self.since
    }

    /// Window/watch_delete_tree、watch_rename。子目录不预先列。开始盯以后，底座为改名或删除
    /// 打开了老文件，且状态从起始前就没变过，才当作在原处见过它。打开本身不报。
    pub fn opened(&mut self, name: Vec<u16>, now: Now) {
        if self.predates_watch(now) && self.needs_original(&name, now.id) {
            self.known.insert(name, known(now.id, false, Some(now)));
            self.opened_count += 1;
        }
    }

    /// Window/watch_stale、watch_rename。按名查得很勤，先用文件号和改动时间筛一遍。
    /// 名单还要装得下列目录和带删除权打开的两批原件，才接新的查名。
    pub fn needs_lookup(&self, id: u64, changed: i128) -> bool {
        self.learning()
            && self.old_number(id)
            && changed > 0
            && changed < self.since
            && self.known.len() < MOST_HALVES - 2 * MOST_RECHECKED
            && self.looked_up.len() < MOST_RECHECKED
            && !self.looked_up.contains(&id)
    }

    /// Window/watch_delete_tree、watch_move_tree。查到路径后再核一次，不能盖掉期间到的消息。
    pub fn saw_lookup(&mut self, name: Vec<u16>, now: Now) {
        if now.links != 1 || !self.needs_lookup(now.id, now.changed) || !self.can_be_original(&name, now.id) {
            return;
        }
        if let std::collections::btree_map::Entry::Vacant(slot) = self.known.entry(name) {
            slot.insert(known(now.id, false, Some(now)));
            self.looked_up.insert(now.id);
        }
    }

    /// Window/watch_rename。新名先到时要在名单里找原件，给带删除权的打开留出一批位置。
    pub fn can_learn_from_listing(&self) -> bool {
        self.learning() && self.scanned_count < MOST_RECHECKED && self.known.len() < MOST_HALVES - MOST_RECHECKED
    }

    /// Window/watch_stale、watch_delete_tree。只记程序实际查到的老文件，不能把未命中的当作不存在。
    pub fn saw_listed_file(&mut self, name: &[u16], now: Now) {
        if !self.can_learn_from_listing() || !self.predates_watch(now) || !self.can_be_original(name, now.id) {
            return;
        }
        // 一次可能有上千项，查到空位就在原处记，不按同一个名字走两遍树。
        if let std::collections::btree_map::Entry::Vacant(slot) = self.known.entry(name.to_vec()) {
            slot.insert(known(now.id, false, Some(now)));
            self.scanned_count += 1;
        }
    }

    /// 底座自己刚建了这个名字：在没列过的地方，Mac 说到它时知道是新的
    pub fn made(&mut self, name: Vec<u16>) {
        if self.covers(&name) && !self.surely_new(&name) {
            self.note_made(name, None);
        }
    }

    /// 文档「CreateHardLinkW」「ReadDirectoryChangesW」：给已有文件加的是新名字。等 Mac 按次序说到它，
    /// 不把源名也报成新来的。Mac 抢先说过、当时认不准的，现在补上。答是不是有新通知要交。
    pub fn linked(&mut self, name: Vec<u16>, id: u64) -> bool {
        if !self.names(false) || !self.covers(&name) || self.surely_new(&name) {
            return false;
        }
        if let Some(seen) = self.known.get_mut(&name).filter(|seen| seen.id == id) {
            if !seen.unsure {
                return false;
            }
            seen.unsure = false;
            self.push(Action::Added, &name);
            return true;
        }
        self.note_made(name, Some(id));
        false
    }

    fn note_made(&mut self, name: Vec<u16>, link: Option<u64>) {
        if self.made.len() >= MOST_KNOWN {
            self.made.clear();
        }
        self.made.insert(name, link);
    }

    /// 同名旧文件的消息不能用掉新链接的记号。
    fn made_here(&self, name: &[u16], file: Option<u64>) -> bool {
        self.made.get(name).is_some_and(|link| link.is_none() || *link == file)
    }

    fn linked_here(&self, name: &[u16], id: u64) -> bool {
        self.made.get(name) == Some(&Some(id))
    }

    fn forget_made(&mut self, name: &[u16], file: Option<u64>) {
        if self.made_here(name, file) {
            self.made.remove(name);
        }
    }

    /// 开始盯过了 [`FLAGS_LAST`]
    pub fn settle(&mut self) {
        self.settled = true;
        if !self.looked_up.is_empty() {
            self.looked_up = HashSet::new();
        }
    }

    /// Window/watch_rename、watch_move_tree、watch_case_names。起始记号编号偏大时，
    /// 只放回能对上原件的一对改名。按文件号记住旧处的大小和写入时间，免得再报旧的写入。
    fn marked_moves(&self, held: &[(u64, Happened)], cut: u64) -> HashMap<u64, (u64, i128)> {
        #[derive(Default)]
        struct Ends<'a> {
            from: Option<&'a Happened>,
            to: Option<&'a Happened>,
            uncertain: bool,
        }
        impl Ends<'_> {
            fn original(self, seen: &HashMap<&[u16], Option<(Now, bool)>>, since: i128) -> Option<Now> {
                let old = self.from.filter(|_| !self.uncertain)?;
                let (was, folder) = (*seen.get(&old.name[..])?)?;
                if old.file != Some(was.id) || old.folder != folder || !folder && was.links != 1 {
                    return None;
                }
                // 只有旧名时先由宿主核对原件仍在树里，再沿用等另一头的期限。
                let Some(new) = self.to else { return old.around.then_some(was) };
                let now = new.now?;
                (new.name != old.name
                    && new.folder == folder
                    && now.id == was.id
                    && (folder || now.links == 1)
                    && now.changed >= since.max(was.changed))
                .then_some(was)
            }
        }
        let mut moves = HashMap::new();
        let mut keep = HashMap::new();
        if !self.subtree {
            return keep;
        }
        for (id, one) in held {
            if *id <= cut && one.renamed && !one.passing() {
                if let Some(file) = one.file.filter(|&file| file != 0) {
                    moves.insert(file, Ends::default());
                    if moves.len() > MOST_HALVES {
                        return keep;
                    }
                }
            }
        }
        if moves.is_empty() {
            return keep;
        }
        // 上一批留下的旧名也算。只认一头空了，另一头查到了同号同类的原件。多次改名不猜次序。
        let events = self.halves.iter().chain(held.iter().map(|(_, one)| one));
        for one in events.clone().filter(|one| one.renamed) {
            let Some(ends) = one.file.and_then(|file| moves.get_mut(&file)) else { continue };
            if one.leaves() && one.now.is_none() && !folder_of(&one.name).is_empty() {
                ends.uncertain |= ends.from.replace(one).is_some();
            } else if !one.removed && !one.left() {
                ends.uncertain |= ends.to.replace(one).is_some();
            } else {
                ends.uncertain = true;
            }
        }
        // 只记这些旧名。等记号时攒下的现状也算，但必须在两头中先到的那条以前看到。
        let mut seen = HashMap::new();
        for old in moves.values().filter(|ends| !ends.uncertain).filter_map(|ends| ends.from) {
            let prior = self.known.get(&old.name).and_then(|k| k.looked.map(|now| (now, k.folder)));
            seen.insert(&old.name[..], prior);
        }
        for one in events {
            let pair = one.file.filter(|_| one.renamed).and_then(|id| moves.remove(&id));
            if let Some(was) = pair.and_then(|ends| ends.original(&seen, self.since)) {
                keep.insert(was.id, (was.size, was.written));
            }
            if let Some(last) = seen.get_mut(&one.name[..]) {
                if let Some(now) = one.now {
                    *last = Some((now, one.folder));
                } else if (one.removed || one.renamed) && last.is_some_and(|(now, _)| Some(now.id) == one.file) {
                    *last = None;
                }
            }
        }
        keep
    }

    /// Window/watch_write_tree、watch_delete_tree。等起始记号时攒下的也按听到的次序看。
    /// 子目录没有起始名单，但盯上后见过原件，再听到同名同号的删除，就知道它是在盯着时没的。
    /// 只给编号颠倒的删除记上次看到了谁，不遍历子目录。改名先核对两头，临时号和已经换人的留给原来的判断。
    pub fn after_mark(&self, held: Vec<(u64, Happened)>, cut: u64) -> Vec<Happened> {
        if held.iter().all(|(id, _)| *id > cut) {
            return held.into_iter().map(|(_, one)| one).collect();
        }
        let moves = self.marked_moves(&held, cut);
        let candidate = |id: u64, one: &Happened| {
            id <= cut
                && one.removed
                && !one.renamed
                && one.now.is_none()
                && one.file.is_some_and(|file| file != 0)
                && !one.passing()
                && !folder_of(&one.name).is_empty()
        };
        let mut seen = HashMap::new();
        if self.subtree {
            for (id, one) in &held {
                if seen.len() == MOST_KNOWN {
                    break;
                }
                if candidate(*id, one) {
                    let before = self.known.get(&one.name).and_then(|k| k.looked.map(|now| (now.id, k.folder)));
                    seen.insert(one.name.clone(), before);
                }
            }
        }
        let after = |(id, mut one): (u64, Happened)| {
            if let Some(last) = seen.get_mut(&one.name) {
                if let Some(now) = one.now {
                    *last = Some((now.id, one.folder));
                } else if (one.removed || one.renamed)
                    && last.is_some()
                    && *last == one.file.map(|file| (file, one.folder))
                {
                    // 同名旧号迟到，不能用掉现有的记录。对上号也只能证明删除，不能拿旧标志再报一次新增。
                    *last = None;
                    if candidate(id, &one) {
                        one.created &= self.is_later(&one) || self.made_here(&one.name, one.file);
                        return Some(one);
                    }
                }
            }
            if let Some(was) = one.file.filter(|_| one.renamed).and_then(|file| moves.get(&file)) {
                // Window/watch_move_tree。原流可能还带着上一次写入、创建的标志。
                if let Some(now) = one.now {
                    one.written &= (now.size, now.written) != *was;
                    one.created = false;
                }
                Some(one)
            } else if id > cut {
                Some(one)
            } else {
                self.after_all(&one)
            }
        };
        held.into_iter().filter_map(after).collect()
    }

    /// Mac 说的一件，编号不比开始盯时放的记号大：看盘上，看得出是开始以后的，答该怎么说；看不出才信编号，答 None。
    /// 编号不一定照先后：忙的时候先放记号、马上写一个文件，四万六千对里反过来二十二对，差着几十到一千多号（本机量过）。
    /// 子目录没见过的旧名不猜，免得把开始以前删的也说出来。
    pub fn after_all(&self, one: &Happened) -> Option<Happened> {
        // 开始以后才建的文件或硬链接名
        if self.is_later(one) || one.file.is_some_and(|id| self.linked_here(&one.name, id)) {
            return Some(one.clone());
        }
        let listed = self.surely_new(&one.name).then(|| self.known.get(&one.name).map(|known| known.id));
        match one.now.filter(|now| one.file.is_none_or(|file| file == now.id)) {
            Some(now) if now.changed < self.since => None,
            // 名单里没有这个名字，或者那时候是别的文件
            Some(now) if listed.is_some_and(|id| id != Some(now.id)) => Some(one.clone()),
            // 本来就有，以后动过：以前的那些标志不算
            Some(now) => {
                let written = now.written >= self.since;
                let described = !written;
                Some(Happened { created: false, removed: false, renamed: false, written, described, ..one.clone() })
            }
            // 名单里有，现在没了
            None => {
                let gone = listed.flatten().is_some_and(|id| one.file.is_none_or(|file| file == id));
                gone.then(|| one.clone())
            }
        }
    }

    /// 名单里没有的话就一定是新来的：在列过的那一层。别的地方说不准
    fn surely_new(&self, name: &[u16]) -> bool {
        self.listed && folder_of(name).is_empty()
    }

    /// 看号就知道是开始盯以后才建的文件
    fn is_later(&self, one: &Happened) -> bool {
        !one.passing() && one.file.zip(self.first).is_some_and(|(file, first)| file > first)
    }

    /// 没记着 `name` 的话，它就一定不在：列过的那一层，刚说过没了的
    fn known_gone(&self, name: &[u16]) -> bool {
        self.surely_new(name) || self.gone.iter().any(|(gone, _)| gone == name)
    }

    /// 该看的名字：不看子文件夹里头的只看一层
    pub fn covers(&self, name: &[u16]) -> bool {
        !name.is_empty() && (self.subtree || !name.contains(&u16::from(b'\\')))
    }

    fn push(&mut self, action: Action, name: &[u16]) {
        if self.lost {
            return;
        }
        // Server 2025 Window/watch_between、watch_pending：记录按 DWORD 排，末条只交到名字末尾。
        // 放不放得下也只算到名字末尾（watchroom.c：26 字节的一条，给 26 字节就收得到）。只给实际收到的记录扩容。
        let start = self.changes.len().next_multiple_of(4);
        let size = record_size(self.header, name);
        if self.header + name.len() * 2 > self.most.saturating_sub(start) {
            self.lose();
            return;
        }
        let end = start + size;
        let capacity = self.changes.capacity();
        if end > capacity {
            let target = (capacity * 2).min(self.most).max(end);
            if self.changes.try_reserve_exact(target - self.changes.len()).is_err() {
                self.lose();
                return;
            }
        }
        self.changes.resize(start, 0);
        self.last = start;
        for word in [size as u32, action as u32] {
            self.changes.extend_from_slice(&word.to_le_bytes());
        }
        self.changes.resize(start + self.header - 4, 0);
        self.changes.extend_from_slice(&((name.len() * 2) as u32).to_le_bytes());
        self.changes.extend(name.iter().flat_map(|unit| unit.to_le_bytes()));
    }

    /// 变得太多、Mac 那边说漏了：以前攒的也不要了，程序自己从头看（[`Status::NOTIFY_ENUM_DIR`]）
    pub fn lose(&mut self) {
        self.lost = true;
        self.early.clear();
        self.arrivals.clear();
        self.changes = Vec::new();
    }

    /// 名字出现、没了、改名，程序要不要听
    fn names(&self, folder: bool) -> bool {
        self.filter & if folder { DIR_NAME } else { FILE_NAME } != 0
    }

    /// Mac 说的一批，照先后
    pub fn saw(&mut self, batch: &[Happened]) {
        // WD/save_over、Window/watch_between。补报后又被覆盖的中间稿，原流可能只剩
        // 临时名、正名其中一头。配对前剔除，免得旧号重新占住正名。看见原件仍在则交原规则。
        let retired = |one: &Happened| {
            let Some(id) = one.file else { return false };
            !one.folder
                && one.now.is_none_or(|now| now.id != id)
                && self.retired.iter().any(|old| old.file == id && old.names.contains(&one.name))
        };
        let filtered;
        let batch = if !self.retired.is_empty() && batch.iter().any(retired) {
            filtered = batch.iter().filter(|one| !retired(one)).cloned().collect::<Vec<_>>();
            &filtered[..]
        } else {
            batch
        };
        // 真机 Window/watch_rename 和 watch_write。没有改名也没有等另一头的，直接用原来那批，
        // 不复制名字、不按文件号配对。有上批留下的一头时，普通写入也可能改变同一文件最后一件事。
        if !self.halves.is_empty() || batch.iter().any(|one| one.renamed) {
            self.saw_renames(batch);
        } else {
            for one in batch {
                self.unpaired(one);
            }
            self.check_batch(batch);
        }
    }

    fn saw_renames(&mut self, batch: &[Happened]) {
        // WD/two_folders_renaming。两头都在这一批时借原件，只有拼上批旧名、合并重报才要自己的一份。
        let replayed = self.halves.len();
        let mut batch = if replayed == 0 {
            Cow::Borrowed(batch)
        } else {
            Cow::Owned(self.halves.drain(..).chain(batch.iter().cloned()).collect())
        };
        // 同一个文件的同一个名字接连说了两遍（留下的那一头这一批又说了），现状照后一遍。
        // watched.c 的 contents_save_over：只听写入也要收到临时稿改过。前一遍的「建过、写过」
        // 都要留下，交给 came 照是否已经报过决定要不要说。
        let (renames, again): (Vec<Rename>, Vec<Rename>) =
            renames_in(&batch).into_iter().partition(|one| batch[one.from].name != batch[one.to].name);
        for one in &again {
            let batch = batch.to_mut();
            batch[one.to].created |= batch[one.from].created;
            batch[one.to].written |= batch[one.from].written;
        }
        let batch = batch.as_ref();
        // 两个名字对换过，换到旧名字上的那个又没了：是别的程序用对换来盖掉人（Windows 没有对换），不是它自己改过名。
        // 两个名字都空了的分不出给盖掉的是哪个，各说各的没了
        let (swapped, renames): (Vec<Rename>, Vec<Rename>) = if renames.iter().any(|one| batch[one.to].left()) {
            let crossed: HashSet<(&[u16], &[u16])> =
                renames.iter().map(|one| (&batch[one.from].name[..], &batch[one.to].name[..])).collect();
            renames.into_iter().partition(|one| {
                batch[one.to].left() && crossed.contains(&(&batch[one.to].name[..], &batch[one.from].name[..]))
            })
        } else {
            (Vec::new(), renames)
        };
        let mut paired = vec![false; batch.len()];
        for one in renames.iter().chain(&again) {
            paired[one.from] = true;
        }
        // 另一头还没说到的，这一批先不说它走了。只在有这种旧名时倒查，
        // 同一文件最后一件也可能是写入，仍要算进去。超上限时照旧留最早的。
        let mut halves = Vec::new();
        if batch.iter().any(|one| one.around && one.leaves()) {
            let mut seen = HashSet::new();
            for (at, one) in batch.iter().enumerate().rev() {
                if one.file.is_some_and(|id| seen.insert(id)) && !paired[at] && one.around && one.leaves() {
                    halves.push(at);
                }
            }
            halves.reverse();
            halves.truncate(MOST_HALVES);
        }
        self.halves = halves.iter().map(|&at| batch[at].clone()).collect();
        // 每件是第几次改名的走了那一头；名字上现在的是第几次改名来的
        let mut leaving = HashMap::with_capacity(renames.len());
        let mut arrived: HashMap<&[u16], usize> = HashMap::with_capacity(renames.len());
        for (at, one) in renames.iter().enumerate() {
            leaving.insert(one.from, at);
            if !batch[one.to].left() {
                arrived.insert(&batch[one.to].name, at);
            }
        }
        // 走了、又不是改名的：给改名过来的盖掉了
        let mut over: HashMap<&[u16], Vec<usize>> = HashMap::new();
        for (at, one) in batch.iter().enumerate().filter(|_| !renames.is_empty()) {
            if one.renamed && one.left() && !paired[at] {
                over.entry(&one.name).or_default().push(at);
            }
        }
        let (mut done, mut told) = (vec![false; batch.len()], vec![false; renames.len()]);
        let past = again.iter().map(|one| one.from).chain(swapped.iter().map(|one| one.to));
        halves.iter().copied().chain(past).for_each(|at| done[at] = true);
        // 文件夹走了又回来，一批里合着说的，中间那个名字底下出过事：走的那一下也要说，不然里头的对不上
        let trip = |one: &&Rename| {
            let is = |at: usize| self.known.get(&batch[at].name).is_some_and(|known| known.id == one.file);
            batch[one.to].folder && is(one.to) && !is(one.from)
        };
        let mut trips: Vec<Rename> = renames.iter().filter(trip).copied().collect();
        for (at, one) in batch.iter().enumerate() {
            let gone = |trip: &mut Rename| {
                let left = &batch[trip.from];
                is_inside(&one.name, &left.name) || [trip.from, trip.to].contains(&at) && !self.told_gone(left)
            };
            for Rename { from, to, file } in trips.extract_if(.., gone).collect::<Vec<_>>() {
                self.moved(&batch[to], &batch[from], file, None);
            }
            // 名字上现在的是改名过来的：先说改名，再说别的
            let came = arrived.get(&one.name[..]).filter(|_| !one.left());
            if let Some(&last) = came.or_else(|| leaving.get(&at)).filter(|&&rename| !told[rename]) {
                // 同一个文件以前的几次先说
                let before = (0..last).rev().take_while(|&n| renames[n].file == renames[last].file && !told[n]);
                for n in before.collect::<Vec<_>>().into_iter().rev().chain([last]) {
                    let Rename { from, to, file } = renames[n];
                    told[n] = true;
                    done[from] = true;
                    done[to] |= !batch[to].left();
                    let mut old = over.get(&batch[to].name[..]).into_iter().flatten().copied();
                    let old = old.find(|&old| !done[old] && batch[old].file != Some(file)).map(|old| {
                        done[old] = true;
                        &batch[old]
                    });
                    self.stream_move(&batch[from], &batch[to], file, old);
                }
            }
            if std::mem::replace(&mut done[at], true) {
                continue;
            }
            self.unpaired(one);
        }
        self.check_batch(&batch[replayed..]);
    }

    /// 一件没有配成改名对的事，普通批次和改名中夹着的都照同一套规则。
    fn unpaired(&mut self, one: &Happened) {
        if let Some(now) = one.now.filter(|_| !one.left()) {
            // Window/watch_write、watch_write_tree。认准是原件时直接改记录，满表也不占新位置。
            // 改名可能还要核对子目录，换号和来历没定的也交回 here 判。
            // 搬家后补列的名字可能让名单暂时超限，此时仍由 remember 清掉旧名单。
            let within_limit = self.known.len() <= MOST_KNOWN;
            let before = match self.known.get_mut(&one.name) {
                Some(seen) if within_limit && !seen.unsure && seen.id == now.id && !one.renamed => {
                    if seen.update(one, now, self.since, self.filter) {
                        self.push(Action::Modified, &one.name);
                    }
                    self.forget_notices(&one.name, now.id);
                    return;
                }
                Some(_) => self.known.remove(&one.name),
                None => None,
            };
            let known = self.here(one, now, before);
            self.remember(&one.name, known);
            return;
        }
        let before = self.take_known(one);
        // 名字上已经是后来的那个了，换人的时候说过
        if before.is_none() && self.known.contains_key(&one.name) {
            return;
        }
        if before.is_none() && !one.removed && !one.renamed && self.awaited(one) {
            return;
        }
        // 后面才走的，走的那一下 Mac 会另说
        if let Some(file) = one.file.filter(|_| !one.removed && !one.renamed) {
            // 说建过、又说不准是不是盯以前的事
            let unsure = one.created && !self.surely_made(one);
            let fresh = self.came(one, before);
            let new = Known { unsure, ..known(file, one.folder, None) };
            self.remember(&one.name, Known { fresh, ..before.unwrap_or(new) });
        } else {
            self.gone(one, before);
        }
    }

    /// 要等这一批全处理完再比，后面的事可能又换了同一个名字上的文件。
    fn check_batch(&mut self, batch: &[Happened]) {
        // WD/renamed_then_gone。最后的名字已经没了或换人，不能一直等原件的改名。
        self.early.retain(|early| {
            early.names.back().and_then(|name| self.known.get(name)).is_some_and(|known| known.id == early.file)
        });
        for one in batch {
            if self.doubts.contains_key(&one.name) || self.is_off(one) {
                self.doubts.entry(one.name.clone()).or_default().0 = one.clone();
            }
        }
        if self.doubts.is_empty() && self.halves.is_empty() {
            return;
        }
        let mut doubts = std::mem::take(&mut self.doubts);
        // 留着等的那一头，是那时看的：名字后来又说到的，记的是后来看的
        let halves: HashSet<&[u16]> = self.halves.iter().map(|one| &one.name[..]).collect();
        doubts.retain(|name, (one, _)| halves.contains(&name[..]) || self.is_off(one));
        for one in &self.halves {
            doubts.entry(one.name.clone()).or_insert_with(|| (one.clone(), false));
        }
        self.doubts = doubts;
    }

    /// 记着的在不在，和看 `one` 那时的不一样。没记着、也说不准在不在的不算
    fn is_off(&self, one: &Happened) -> bool {
        match self.known.get(&one.name) {
            Some(known) => one.now.is_none_or(|now| now.id != known.id || known.unsure && self.is_new(one, now)),
            None => one.now.is_some() && self.known_gone(&one.name),
        }
    }

    /// 还有说不准、等着下文的
    pub fn has_doubts(&self) -> bool {
        !self.doubts.is_empty() || !self.arrivals.is_empty()
    }

    /// 过一会儿来收拾一次。一批在哪里断开、去看的时候又过了几下都不一定，照先后猜的会猜错：上回就说不准、到现在还没有下文的，
    /// 用 `look` 再看一眼现在什么样，照看见的补上。不照说到时看见的：上面的文件夹动了，Mac 不单说里头的，
    /// 那时正好搬走、现在又回来了的，看见的早就不对了
    pub fn tidy(&mut self, look: impl Fn(&[u16]) -> Option<Now>) {
        self.tidy_arrivals();
        let late = |_: &Vec<u16>, (_, waited): &mut (Happened, bool)| std::mem::replace(waited, true);
        let mut late: Vec<Happened> = self.doubts.extract_if(late).map(|(_, (one, _))| one).collect();
        late.iter_mut().for_each(|one| one.now = look(&one.name));
        late.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        let names: HashSet<&[u16]> = late.iter().map(|one| &one.name[..]).collect();
        // 等不到新名字的：来过、走了都说。名字上已经是别的文件的，换人的时候说过
        for one in self.halves.extract_if(.., |one| names.contains(&one.name[..])).collect::<Vec<_>>() {
            if self.known.get(&one.name).is_none_or(|known| Some(known.id) == one.file) {
                let before = self.known.remove(&one.name);
                self.gone(&one, before);
            }
        }
        for one in &late {
            let before = self.known.remove(&one.name);
            match one.now {
                Some(now) if before.is_some() || self.known_gone(&one.name) => {
                    let known = self.here(one, now, before.filter(|before| !before.unsure));
                    self.remember(&one.name, known);
                }
                None if before.is_some() => self.gone(one, before),
                _ => {}
            }
        }
    }

    /// Window/watch_rename、watch_case_names。原流可能合并中间名，也可能分批送来。
    /// 对上时不再把中间名写回 known，否则会把后一次改名再报一遍。
    fn stream_move(&mut self, left: &Happened, came: &Happened, file: u64, over: Option<&Happened>) {
        let Some(index) = self.early.iter().position(|early| early.file == file) else {
            return self.moved(left, came, file, over);
        };
        let mut early = self.early.swap_remove(index);
        if let Some(start) = early.names.iter().position(|name| *name == left.name) {
            // 名单已报 a → b → c，原流只说 a → d，或折回 b 后只说 a → b。
            // 和宿主 is_around 一样，只在新名确是原件且没有另一硬链接名时，才能从 c 接上。
            let end = early.names.iter().position(|name| *name == came.name);
            let only = came.now.is_some_and(|now| now.id == file && (came.folder || now.links == 1));
            if only && early.names.back() != Some(&came.name) {
                if let Some(name) = early.names.pop_back().filter(|name| *name != left.name) {
                    let last = Happened { name, file: Some(file), folder: left.folder, ..Default::default() };
                    return self.moved(&last, came, file, over);
                }
            } else if let Some(end) = end.filter(|&end| end > start) {
                early.names.drain(..end);
                if early.names.len() > 1 {
                    self.early.push(early);
                }
                return;
            }
        }
        self.moved(left, came, file, over);
    }

    /// `file` 从 `left` 改名成 `came`，那以后可能又走了；`over` 是原来叫这个名字、给盖掉的
    fn moved(&mut self, left: &Happened, came: &Happened, file: u64, over: Option<&Happened>) {
        let now = came.now.filter(|_| !came.left());
        let id = now.map_or(file, |now| now.id);
        let was = self.take_known(left);
        let before = self.known.remove(&came.name);
        let stayed = before.is_some_and(|before| before.id == id);
        // 列的时候已经是新名字，旧名字没见过：开始盯以前就改完了，说晚了；或者说过了，Mac 又说一遍
        let old_news = stayed && was.is_none() && (self.surely_new(&left.name) || self.told_gone(left));
        let renamed = left.folder == came.folder && folder_of(&left.name) == folder_of(&came.name);
        // 旧名字上记着的已经是别的文件，换人的时候说过了：只说新名字来了
        let taken = was.is_none() && self.known.contains_key(&left.name);
        let renamed = renamed && !taken;
        // 文件夹带着里头的走，Mac 不单说
        if came.folder && !old_news && !taken {
            self.forget_gone_inside(&came.name);
            self.forget_gone_inside(&left.name);
            self.carry(&left.name, &came.name);
        } else if let Some(now) = now.filter(|_| came.folder) {
            self.doubt_gone_inside(&came.name, now);
        }
        // 搬到别的文件夹里的不算改名：旧的没了、新的来了（Window/watch_move_tree）
        if !renamed && !taken {
            self.gone(left, was);
        }
        if let (false, Some(now)) = (renamed, now) {
            let before = before.or_else(|| over.map(|over| known(over.file.unwrap_or_default(), over.folder, None)));
            let known = self.here(came, now, before);
            self.remember(&came.name, known);
            return;
        }
        let fresh = renamed && !old_news && self.came(left, was);
        if self.names(came.folder) && !old_news {
            // 盖掉了原来叫这个名字的（Window/watch_replace）
            match over {
                _ if before.is_some() && !stayed => self.push(Action::Removed, &came.name),
                Some(over) if before.is_none() => self.gone(over, None),
                _ => {}
            }
            match renamed {
                true => {
                    // 只改大小写的，真 Windows 先说旧名字没了，再说改名（Window/watch_case）
                    if differ_in_case(&left.name, &came.name) {
                        self.push(Action::Removed, &left.name);
                    }
                    self.push(Action::RenamedOld, &left.name);
                    self.push(Action::RenamedNew, &came.name);
                }
                false => self.push(Action::Added, &came.name),
            }
        }
        self.remember(&came.name, Known { fresh, ..known(id, came.folder, now) });
        self.note_gone(left);
    }

    /// 记着的在 `folder` 里头的
    fn inside(&self, folder: &[u16]) -> Vec<Vec<u16>> {
        let all = self.known.range([folder, &[u16::from(b'\\')]].concat()..);
        all.map(|(name, _)| name).take_while(|name| is_inside(name, folder)).cloned().collect()
    }

    /// 文件夹从 `from` 搬到了 `to`：里头的名字跟着走。照新名字已经说到过的，照那个
    fn carry(&mut self, from: &[u16], to: &[u16]) {
        let moved = |name: &[u16]| [to, &name[from.len()..]].concat();
        for name in self.inside(from) {
            if let Some(known) = self.known.remove(&name) {
                self.known.entry(moved(&name)).or_insert(known);
            }
        }
        // 等着新名字的，其实是跟着文件夹走的：收拾的时候看一眼在不在
        let halves: Vec<_> = self.halves.extract_if(.., |half| is_inside(&half.name, from)).collect();
        for half in halves {
            let name = moved(&half.name);
            self.known
                .entry(name.clone())
                .or_insert(Known { unsure: true, ..known(half.file.unwrap_or_default(), half.folder, None) });
            self.doubts.insert(name.clone(), (Happened { name, ..half }, false));
        }
        let doubts: Vec<_> = self.doubts.extract_if(|name, _| is_inside(name, from)).collect();
        for (name, (one, waited)) in doubts {
            let name = moved(&name);
            self.doubts.entry(name.clone()).or_insert((Happened { name, ..one }, waited));
        }
    }

    /// 文件夹 `folder` 还在，可能走开过一下：里头刚说没了的，也许只是那时看不到，收拾的时候再看一眼
    fn doubt_gone_inside(&mut self, folder: &[u16], now: Now) {
        for (name, file) in self.gone.iter().filter(|(name, _)| is_inside(name, folder)) {
            let gone = Happened {
                name: name.clone(),
                file: Some(*file),
                renamed: true,
                now: Some(now),
                ..Happened::default()
            };
            self.doubts.entry(name.clone()).or_insert((gone, false));
        }
    }

    /// 文件夹 `folder` 换了人、搬了家：里头什么没了，不作数了。有的还没听 Mac 说到、去看的时候已经跟着走了，说不准，
    /// 宁可多说一遍没了，不能少说
    fn forget_gone_inside(&mut self, folder: &[u16]) {
        self.gone.retain(|(name, _)| !is_inside(name, folder));
    }

    /// 记着的 `one` 说的那个文件；名字上记着的是别的文件的，留着，答 None
    fn take_known(&mut self, one: &Happened) -> Option<Known> {
        let known = self.known.get(&one.name)?;
        if one.left() && !one.passing() && one.file.is_some_and(|file| file != known.id) {
            return None;
        }
        self.known.remove(&one.name)
    }

    /// `one` 说的那个文件已经不在这个名字上了：没说过它来的先说来了，没说过写了东西的说改了。答是不是说过来了、还没说写过
    fn came(&mut self, one: &Happened, before: Option<Known>) -> bool {
        let sure = self.surely_made(one);
        self.forget_made(&one.name, one.file);
        let fresh = match before {
            Some(before) => before.fresh,
            None => {
                let back = one.file.is_some_and(|file| self.is_back(one, file));
                let new = one.created && sure && !back && !self.told_gone(one);
                if new && self.names(one.folder) {
                    self.push(Action::Added, &one.name);
                }
                new
            }
        };
        let written = one.written && !one.folder;
        // 只听内容的程序靠这一条知道存过盘：写临时文件、改名盖上去，真 Windows 只说临时文件改了
        // （tools/nt-answers/two-files/watched.c）
        if fresh && written && self.filter & (SIZE | LAST_WRITE) != 0 {
            self.push(Action::Modified, &one.name);
        }
        fresh && !written
    }

    /// 名字已经空了的 `one` 说建过，是不是开始盯以后的事。没列过的地方，「建过」可能是盯以前的事还挂着（Window/watch_delete_tree）；
    /// 改名走的，Mac 把以前建它的那一件也合在里面（Window/watch_move_tree）：早知道不在的、底座自己刚建的、看号就知道的才说得准
    fn surely_made(&self, one: &Happened) -> bool {
        self.known_gone(&one.name)
            || self.made_here(&one.name, one.file)
            || self.is_later(one)
            || (one.removed || !one.renamed) && self.settled
    }

    /// 没见过的 `one`，知道不是本来就有的，不能当成在：早说过它走了，或者 Mac 先说了属性，建它的那件晚一批才说（本机量过，忙时有）
    fn awaited(&self, one: &Happened) -> bool {
        (self.known_gone(&one.name) || self.made_here(&one.name, one.file)) && (!one.created || self.told_gone(one))
    }

    /// 刚说过 `one` 走了
    fn told_gone(&self, one: &Happened) -> bool {
        let same = |(name, file): &(Vec<u16>, u64)| Some(*file) == one.file && *name == one.name;
        self.gone.iter().any(same)
    }

    fn note_gone(&mut self, one: &Happened) {
        let Some(file) = one.file else { return };
        if self.gone.len() == MOST_GONE {
            self.gone.pop_front();
        }
        self.gone.push_back((one.name.clone(), file));
    }

    fn forget_notices(&mut self, name: &[u16], id: u64) {
        self.forget_made(name, Some(id));
        self.gone.retain(|(gone, _)| gone != name);
    }

    fn remember(&mut self, name: &[u16], known: Known) {
        self.forget_notices(name, known.id);
        if self.known.len() >= MOST_KNOWN {
            self.known.clear();
            self.listed = false;
        }
        self.known.insert(name.to_vec(), known);
    }

    /// 现在不在的：没了；开始盯以后才建又没了的，两样都说。早就知道不在的，不再说一遍
    fn gone(&mut self, one: &Happened, before: Option<Known>) {
        let known_gone = before.is_none() && self.known_gone(&one.name);
        let new = one.created && !self.told_gone(one);
        self.came(one, before);
        if known_gone && !new {
            return;
        }
        self.note_gone(one);
        if self.names(one.folder) {
            self.push(Action::Removed, &one.name);
        }
        // 里头的跟着都不在了，不一个个说。刚说过没了的留着：Mac 会再说一遍
        if one.folder {
            for name in self.inside(&one.name) {
                let Some(known) = self.known.remove(&name) else { continue };
                if let Some(folder) = one.file.filter(|_| self.first.is_some_and(|first| known.id > first)) {
                    if self.away.len() >= MOST_KNOWN {
                        self.away.clear();
                    }
                    self.away.insert(known.id, (folder, name[one.name.len()..].to_vec()));
                }
            }
            self.doubts.retain(|name, _| !is_inside(name, &one.name));
        }
    }

    /// `one` 说的 `file` 跟着文件夹搬出去又回来了，还在原来那儿：早就说过它来了（真 Windows Server 2025：盯以后建的 a\n，a 搬到
    /// 外面再搬回来，给 a\n 添一笔只说改了，删它只说没了，改名只说改名；只听名字的，添一笔什么都不说）
    fn is_back(&self, one: &Happened, file: u64) -> bool {
        self.away.get(&file).is_some_and(|(folder, name)| {
            let up = one.name.strip_suffix(&name[..]).and_then(|up| self.known.get(up));
            up.is_some_and(|up| up.id == *folder)
        })
    }

    /// 没列过的地方，头一回见到的名字是不是新来的（Window/watch_copy_tree、watch_write_tree）。不知道号的盘上：建的时间在开始盯以后；
    /// 底座自己刚建的；说建过、建的时间却早得多，是抄来的。说建过、建的时间早不了多少的说不准，当成本来就有的
    fn is_new(&self, one: &Happened, now: Now) -> bool {
        if self.linked_here(&one.name, now.id) {
            return true;
        }
        if let Some(first) = self.first {
            // 说建过、又有别的硬链接名：在外面删了，回来以后在原来的名字上重新建的链接
            let linked = one.created && !one.folder && now.links > 1;
            return now.id > first && (linked || !self.is_back(one, now.id));
        }
        now.created >= self.since
            || self.made_here(&one.name, Some(now.id))
            || one.created && now.created < self.since - COPIED
    }

    /// 现在在的：新来的、换成了另一个、还是原来那个改过。答记成什么样
    fn here(&mut self, one: &Happened, now: Now, before: Option<Known>) -> Known {
        let known = |looked, unsure, fresh| Known { unsure, fresh, ..known(now.id, one.folder, looked) };
        let contents = self.filter & (SIZE | LAST_WRITE) != 0;
        let description = self.filter & (ATTRIBUTES | SECURITY) != 0;
        let was_here = match before {
            // 说不准的那些，后来才说到改名过来：就是那时来的，补上。没说建过、改名来过，号却换了：FAT32、exFAT 上清空重写的还是它
            // （号是照放在哪一格算的，本机量过）
            Some(before) => {
                let renumbered = one.file == Some(now.id) && !one.created && !one.renamed && !one.removed;
                (before.id == now.id || renumbered) && !(before.unsure && (one.renamed || self.is_new(one, now)))
            }
            None => !self.known_gone(&one.name) && !one.renamed && !self.is_new(one, now),
        };
        if was_here {
            let mut seen = before.unwrap_or_else(|| known(None, true, false));
            if seen.update(one, now, self.since, self.filter) {
                self.push(Action::Modified, &one.name);
            }
            if one.folder && one.renamed {
                self.doubt_gone_inside(&one.name, now);
            }
            return seen;
        }
        if one.folder {
            self.forget_gone_inside(&one.name);
        }
        let names = self.names(one.folder);
        if names {
            if before.is_some_and(|before| before.id != now.id) {
                self.push(Action::Removed, &one.name);
            }
            self.push(Action::Added, &one.name);
        }
        // 搬来的只说来了（Window/watch_move_in），写过东西的再说一声改了（Window/watch_create_full）。
        // 不听名字的，属性改过也说：Mac 把刚才的改名和这回的改属性合成一件说（Window/watch_attributes_tree）
        let written = contents && one.written && !one.folder && now.size > 0;
        // 刚建的，建立时间却比开始盯还早，是建好以后设的；搬来的带着自己的，不算
        let dated = self.filter & CREATION != 0 && one.described && !one.renamed && now.created < self.since;
        if written || !names && description && one.described || dated {
            self.push(Action::Modified, &one.name);
        }
        // 已经有内容了，Mac 还没说写过（写的那边开着没关，或者下一件才说）：算没看过，等它说写过、刷过盘再报
        let writing = !one.written && !one.renamed && !one.folder && now.size > 0;
        known((!writing).then_some(now), false, one.created && !(one.written && now.size > 0))
    }

    /// 有没有能给程序的
    pub fn is_ready(&self) -> bool {
        self.lost || !self.changes.is_empty()
    }

    /// 程序来拿：攒的都放进 `room` 个字节里；一条也没有答 None。放不下的，一个字节也不给，
    /// 答 [`Status::NOTIFY_ENUM_DIR`]（文档「ReadDirectoryChangesW」：程序要自己从头看一遍文件夹；Window/watch_room_*）
    pub fn take(&mut self, room: usize) -> Option<Taken> {
        if !self.is_ready() {
            return None;
        }
        let mut bytes = std::mem::take(&mut self.changes);
        if std::mem::take(&mut self.lost) || bytes.len() > room {
            return Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: Vec::new() });
        }
        // FILE_NOTIFY_INFORMATION：只有末条不指向下一条。直接交出这一串，不再逐条复制名字。
        bytes.get_mut(self.last..)?.first_chunk_mut::<4>()?.fill(0);
        Some(Taken { status: Status::SUCCESS, bytes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod chain;
    mod mark;
    mod save;
    mod watched;

    const ALL: u32 = FILE_NAME | DIR_NAME | ATTRIBUTES | SIZE | LAST_WRITE;
    const START: i128 = 1000;

    fn now(id: u64, size: u64, created: i128, changed: i128) -> Now {
        Now { id, size, written: changed, accessed: created, created, changed, mode: 0o644, links: 1 }
    }

    fn file(name: &str, id: u64) -> Listed {
        (name.encode_utf16().collect(), id, false)
    }

    fn event(name: &str, now: Option<Now>) -> Happened {
        Happened { name: name.encode_utf16().collect(), file: now.map(|now| now.id), now, ..Happened::default() }
    }
    /// `file` 号从 `name` 改名走了、改名来了
    fn left(name: &str, file: u64) -> Happened {
        Happened { renamed: true, file: Some(file), ..event(name, None) }
    }
    fn came(name: &str, file: u64) -> Happened {
        Happened { renamed: true, ..event(name, Some(now(file, 5, 900, 1002))) }
    }

    fn wrote_to(name: &str, file: u64) -> Happened {
        Happened { written: true, ..event(name, Some(now(file, 6, 1001, 1003))) }
    }

    /// 拿出来的打成「号:名字」
    fn read(watcher: &mut Watcher) -> Vec<String> {
        read_up_to(watcher, 4096)
    }

    fn read_up_to(watcher: &mut Watcher, room: usize) -> Vec<String> {
        let Some(taken) = watcher.take(room) else { return Vec::new() };
        assert_eq!(taken.status, Status::SUCCESS);
        unpack(&taken.bytes)
    }

    /// twenty/dirchange.c 的 each：长记录 84 字节再接名字，带着文件和文件夹的编号；没了的那条照见过的写
    #[test]
    fn long_records_carry_what_the_file_was_like() {
        let units = |name: &str| name.encode_utf16().collect::<Vec<u16>>();
        let about = |size: u64, id: u64| {
            let mut all: Details = [0; 64];
            all[40..48].copy_from_slice(&size.to_le_bytes());
            all[56..].copy_from_slice(&id.to_le_bytes());
            all
        };
        let mut watcher = Watcher::new(ALL, true, START, 4096).extended();
        watcher.remember_details(units("old.txt"), about(3, 31));
        watcher.has([file("old.txt", 31)]);
        watcher.saw(&[event("new.txt", Some(now(32, 5, 1001, 1001)))]);
        watcher.saw(&[Happened { removed: true, file: Some(31), ..event("old.txt", None) }]);
        watcher.settle();
        let (added, folder) = (units("new.txt"), about(0, 9));
        watcher.describe(|name| match name {
            [] => Some(folder),
            name => (name == added).then(|| about(5, 32)),
        });
        let bytes = watcher.take(4096).expect("有两条").bytes;
        let mut told = Vec::new();
        let mut at = 0;
        loop {
            let word = |i: usize| u32::from_le_bytes(bytes[at + i..at + i + 4].try_into().unwrap());
            let long = |i: usize| u64::from_le_bytes(bytes[at + i..at + i + 8].try_into().unwrap());
            told.push((word(4), long(8 + 40), long(64), long(72), word(80)));
            assert_eq!(word(0) % 4, 0);
            if word(0) == 0 {
                break;
            }
            assert_eq!(word(0), 84 + 14 + 2);
            at += word(0) as usize;
        }
        told.sort();
        assert_eq!(told.first(), Some(&(1, 5, 32, 9, 14)));
        assert!(told.contains(&(2, 3, 31, 9, 14)), "{told:?}");
    }

    fn unpack(bytes: &[u8]) -> Vec<String> {
        let (mut out, mut at) = (Vec::new(), 0);
        loop {
            let word = |i: usize| u32::from_le_bytes(bytes[at + i..at + i + 4].try_into().unwrap());
            let name = &bytes[at + 12..at + 12 + word(8) as usize];
            let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
            out.push(format!("{}:{}", word(4), String::from_utf16_lossy(&units)));
            if word(0) == 0 {
                assert_eq!(at + 12 + name.len(), bytes.len());
                return out;
            }
            assert_eq!(word(0) % 4, 0);
            at += word(0) as usize;
        }
    }

    /// 编号说是开始盯以前的，盘上看得出是以后的照样说；看不出的不说
    #[test]
    fn numbers_out_of_order_are_checked_against_the_disk() {
        let mut watcher = Watcher::new(ALL, true, START, 4096);
        watcher.has([file("kept", 10), file("gone", 11), file("taken", 12)]);
        watcher.numbered_from(50);
        let top = |one: &Happened| watcher.after_all(one);
        let made = |name: &str, now: Now| Happened { created: true, written: true, ..event(name, Some(now)) };
        let removed = |name: &str, file| Happened { removed: true, file: Some(file), ..event(name, None) };

        // 号比记号大：以后才建的，还在、又删了都算
        let first = made("first", now(51, 5, 1001, 1001));
        assert_eq!(top(&first), Some(first.clone()));
        let brief = Happened { created: true, ..removed("brief", 52) };
        assert_eq!(top(&brief), Some(brief.clone()));
        // 开始以前就没再动过；开始以前就删了的
        assert_eq!(top(&made("kept", now(10, 5, 900, 999))), None);
        assert_eq!(top(&removed("before", 13)), None);
        // 本来就有，以后写过、改过属性：以前建它、改名来的标志不算
        let mut again = Happened { renamed: true, ..made("kept", now(10, 6, 900, 1002)) };
        let changed = Happened { created: false, renamed: false, ..again.clone() };
        assert_eq!(top(&again), Some(changed.clone()));
        again.now = Some(Now { written: 950, ..now(10, 6, 900, 1002) });
        let described = Happened { written: false, described: true, now: again.now, ..changed };
        assert_eq!(top(&again), Some(described));
        // 名单里有、现在没了；名单里那个名字是别的文件的；换上来的是以前就有的文件
        let gone = removed("gone", 11);
        assert_eq!(top(&gone), Some(gone.clone()));
        assert_eq!(top(&removed("gone", 14)), None);
        let taken = came("taken", 15);
        assert_eq!(top(&taken), Some(taken.clone()));

        // 子文件夹里的没有名单：没了的不猜；还在的看得出动过，看不出是不是才来
        assert_eq!(top(&removed("in\\x", 16)), None);
        let inside = came("in\\y", 17);
        let touched = Happened { renamed: false, written: true, ..inside.clone() };
        assert_eq!(top(&inside), Some(touched));
        // 不知道号的盘照时间看
        let mut plain = Watcher::new(ALL, true, START, 4096);
        plain.has([]);
        assert_eq!(plain.after_all(&first), Some(first.clone()));
        assert_eq!(plain.after_all(&made("old", now(9, 5, 900, 999))), None);
    }

    #[test]
    fn new_files_are_told_from_old_ones() {
        let mut watcher = Watcher::new(ALL, false, START, 4096);
        assert_eq!(watcher.take(100), None);
        let created = Happened { created: true, ..event("a.txt", Some(now(7, 0, 1001, 1001))) };
        watcher.saw(std::slice::from_ref(&created));
        assert_eq!(read(&mut watcher), ["1:a.txt"]);
        // Mac 上「建过」这一条会一直带着：再来时已经见过，只看变没变
        let same = Happened { written: true, ..created.clone() };
        watcher.saw(&[same]);
        assert_eq!(read(&mut watcher), Vec::<String>::new());
        let longer = Happened { written: true, now: Some(now(7, 5, 1001, 1002)), ..created };
        watcher.saw(&[longer]);
        assert_eq!(read(&mut watcher), ["3:a.txt"]);
        // 开始盯以前就有的：建过那一条是以前的事
        let old = Happened { created: true, written: true, ..event("old.txt", Some(now(8, 5, 900, 1003))) };
        watcher.saw(&[old]);
        assert_eq!(read(&mut watcher), ["3:old.txt"]);
        let late = Happened { created: true, written: true, ..event("late.txt", Some(now(9, 5, 900, 950))) };
        watcher.saw(&[late]);
        assert!(!watcher.is_ready(), "开始盯以前的事说晚了");
    }

    #[test]
    fn renames_come_in_pairs() {
        let mut watcher = Watcher::new(ALL, false, START, 4096);
        watcher.saw(&[left("a.txt", 7), came("b.txt", 7)]);
        assert_eq!(read(&mut watcher), ["4:a.txt", "5:b.txt"]);
        watcher.saw(&[left("b.txt", 7)]);
        assert_eq!(read(&mut watcher), ["2:b.txt"], "搬到外面去了");
        watcher.saw(&[left("b.txt", 7)]);
        assert_eq!(read(&mut watcher), Vec::<String>::new(), "Mac 又说一遍的不再说");
        watcher.saw(&[came("c.txt", 7)]);
        assert_eq!(read(&mut watcher), ["1:c.txt"], "从外面搬来的");
        // 换了文件夹的不算改名；盖掉别的文件的先说那个没了
        let mut tree = Watcher::new(ALL, true, START, 4096);
        tree.has([file("a.txt", 7), file("b.txt", 8)]);
        tree.saw(&[left("a.txt", 7), came("in\\a.txt", 7)]);
        assert_eq!(read(&mut tree), ["2:a.txt", "1:in\\a.txt"]);
        tree.saw(&[left("in\\a.txt", 7), came("b.txt", 7)]);
        assert_eq!(read(&mut tree), ["2:in\\a.txt", "2:b.txt", "1:b.txt"]);
        let mut tree = Watcher::new(ALL, true, START, 4096);
        tree.has([file("a.txt", 7), file("b.txt", 8)]);
        tree.saw(&[left("a.txt", 7), came("b.txt", 7), came("b.txt", 7)]);
        assert_eq!(read(&mut tree), ["2:b.txt", "4:a.txt", "5:b.txt"]);
        // 刚建不久就搬走的：建的那一件合在里面，不当成现在才来的（Window/watch_move_tree）
        let made = Happened { created: true, ..left("in\\made", 9) };
        tree.saw(std::slice::from_ref(&made));
        assert_eq!(read(&mut tree), ["2:in\\made"]);
        // 旧名字走了，接着的是不相干的事
        let unrelated = Happened { removed: true, file: Some(11), ..event("in\\d", None) };
        tree.saw(&[left("in\\c", 10), unrelated]);
        assert_eq!(read(&mut tree), ["2:in\\c", "2:in\\d"]);
    }

    /// 改名的两头靠号配，不靠挨着：两个文件夹里同时改、夹着别的事，都配得上；搬出去一个、搬进来一个的不当成改名
    #[test]
    fn the_two_ends_of_a_rename_are_matched_by_file() {
        let mut watcher = Watcher::new(ALL, true, START, 4096);
        let written = Happened { written: true, ..event("s\\log", Some(now(9, 5, 900, 1002))) };
        watcher.saw(&[left("s\\a", 7), left("t\\c", 8), written, came("t\\d", 8), came("s\\b", 7)]);
        assert_eq!(read(&mut watcher), ["4:s\\a", "5:s\\b", "4:t\\c", "5:t\\d", "3:s\\log"]);
        watcher.saw(&[left("s\\b", 7), came("s\\e", 12)]);
        assert_eq!(read(&mut watcher), ["2:s\\b", "1:s\\e"]);
        // 同一个文件一批里改了两次
        watcher.saw(&[left("s\\e", 12), left("s\\f", 12), came("s\\g", 12)]);
        assert_eq!(read(&mut watcher), ["4:s\\e", "5:s\\f", "4:s\\f", "5:s\\g"]);
        // 改了名再删、改到别的文件夹又走了
        let deleted = Happened { removed: true, ..left("s\\h", 12) };
        watcher.saw(&[left("s\\g", 12), deleted]);
        assert_eq!(read(&mut watcher), ["4:s\\g", "5:s\\h", "2:s\\h"]);
        watcher.saw(&[left("s\\i", 13), left("t\\i", 13)]);
        assert_eq!(read(&mut watcher), ["2:s\\i", "1:t\\i", "2:t\\i"]);
    }

    /// 名字上换了人，旧的、新的各是一件：删了马上写回同名的，新内容不算看过；对换再删旧的（底座盖掉文件的样子）是一次改名
    #[test]
    fn a_new_file_on_an_old_name_is_told_apart() {
        for (filter, first, later) in
            [(ALL, &["2:doc", "1:doc", "3:doc"][..], &["3:doc"]), (LAST_WRITE, &["3:doc"], &["3:doc"])]
        {
            let new = now(8, 3, 1002, 1002);
            let mut watcher = Watcher::new(filter, false, START, 4096);
            watcher.has([file("doc", 7)]);
            let old = Happened { removed: true, file: Some(7), ..event("doc", Some(new)) };
            let back = Happened { created: true, written: true, ..event("doc", Some(new)) };
            watcher.saw(&[old.clone(), back.clone()]);
            assert_eq!(read(&mut watcher), first);
            // 没说写过的先记着没看过，下一批说了再报
            let mut watcher = Watcher::new(filter, false, START, 4096);
            watcher.has([file("doc", 7)]);
            watcher.saw(&[old, Happened { written: false, ..back.clone() }]);
            read(&mut watcher);
            watcher.saw(&[back]);
            assert_eq!(read(&mut watcher), later);
        }
        for known in [true, false] {
            let mut watcher = Watcher::new(ALL, true, START, 4096);
            if known {
                watcher.has([file("doc", 7), file("tmp", 8)]);
            }
            let (doc, tmp) = (if known { "doc" } else { "s\\doc" }, if known { "tmp" } else { "s\\tmp" });
            // 本机量到的次序：doc 上新的、旧的，tmp 上旧的、新的；旧的删了以后下一批又说一遍
            let old = Happened { now: Some(now(8, 5, 900, 1002)), ..left(doc, 7) };
            watcher.saw(&[came(doc, 8), old, left(tmp, 7), left(tmp, 8)]);
            assert_eq!(read(&mut watcher), [format!("2:{doc}"), format!("4:{tmp}"), format!("5:{doc}")]);
            watcher.saw(&[Happened { renamed: false, removed: true, ..left(tmp, 7) }]);
            assert_eq!(read(&mut watcher), Vec::<String>::new());
        }
    }

    /// 刚写过就改名走、原名上又建了新的（换日志、备份存盘），「写过」和「改名走」落在两批里：头一批看见的已经是新文件。
    /// 说到最后原名还在、新名字也在（真 Windows Server 2025 报「3f 4f 5g 1f 3f」）
    #[test]
    fn a_log_that_was_rotated_is_still_there() {
        for sub in ["", "s\\"] {
            let (f, g) = (format!("{sub}f"), format!("{sub}g"));
            let mut watcher = Watcher::new(ALL, true, START, 4096);
            watcher.has([file("f", 7)]);
            let new = Some(now(8, 3, 1002, 1002));
            watcher.saw(&[Happened { written: true, file: Some(7), ..event(&f, new) }]);
            let made = Happened { created: true, written: true, ..event(&f, new) };
            watcher.saw(&[Happened { now: new, written: true, ..left(&f, 7) }, made.clone(), came(&g, 7)]);
            watcher.saw(&[made]);
            // 子文件夹里没列过，不知道原来就有
            let old = usize::from(!sub.is_empty());
            let all = [format!("2:{f}"), format!("1:{f}"), format!("3:{f}"), format!("1:{g}")];
            assert_eq!(read(&mut watcher), all[old..]);
            assert!(!watcher.has_doubts());
        }
    }

    /// 别的程序用两个名字对换来盖，换完两个又都删了：一批里看不出给盖掉的是哪个，两个名字都没了总要说
    /// （真 Windows Server 2025 上盖过去再删，报「4f 5g 2g」）
    #[test]
    fn both_names_gone_after_a_swap_are_told() {
        for sub in ["", "s\\"] {
            let (f, g) = (format!("{sub}f"), format!("{sub}g"));
            let gone = |name: &str, file| Happened { removed: true, ..left(name, file) };
            let all = [left(&f, 7), gone(&g, 7), left(&g, 8), gone(&f, 8)];
            for cut in 0..all.len() {
                let mut watcher = Watcher::new(ALL, true, START, 4096);
                watcher.has([file("f", 7), file("g", 8)]);
                watcher.saw(&all[..cut]);
                watcher.saw(&all[cut..]);
                let told = read(&mut watcher);
                for name in [&f, &g] {
                    let last = told.iter().rfind(|one| one.ends_with(&name[..]));
                    assert!(last.is_some_and(|one| one.starts_with(['2', '4'])), "{told:?}");
                }
            }
        }
    }

    /// 一次改名的两头落在两批里：还在盯着的地方的等下一批，搬出去的马上说；一直没有下文的收拾两回以后说没了
    #[test]
    fn a_rename_told_in_two_batches_is_still_one() {
        let around = |name: &str, file| Happened { around: true, ..left(name, file) };
        let mut watcher = Watcher::new(ALL, true, START, 4096);
        watcher.saw(&[around("s\\a", 7), around("s\\b", 7)]);
        assert_eq!(read(&mut watcher), ["4:s\\a", "5:s\\b"]);
        assert!(watcher.has_doubts());
        watcher.saw(&[Happened { written: true, ..event("s\\log", Some(now(9, 5, 900, 1002))) }]);
        assert_eq!(read(&mut watcher), ["3:s\\log"]);
        watcher.saw(&[around("s\\b", 7), around("s\\c", 7), came("s\\d", 7)]);
        assert_eq!(read(&mut watcher), ["4:s\\b", "5:s\\c", "4:s\\c", "5:s\\d"], "又说一遍的不算");
        assert!(!watcher.has_doubts());
        watcher.saw(&[around("s\\d", 7)]);
        watcher.tidy(|_| None);
        assert_eq!(read(&mut watcher), Vec::<String>::new());
        watcher.tidy(|_| None);
        assert_eq!(read(&mut watcher), ["2:s\\d"]);
    }

    /// WD/two_folders_renaming 的旧名先到。底座等下文的上限不变，照来时次序留前面那些。
    /// 第一件后面又听到同一文件写入，最后一件已经不是离开，不占等候的位置。
    #[test]
    fn pending_renames_keep_the_first_unmatched_names() {
        let mut batch: Vec<_> =
            (1..=MOST_HALVES + 2).map(|id| Happened { around: true, ..left(&format!("旧{id}"), id as u64) }).collect();
        batch.push(wrote_to("旧1", 1));
        let mut watcher = Watcher::new(FILE_NAME, false, START, 4096);
        watcher.saw(&batch);
        assert_eq!(watcher.halves, batch[1..=MOST_HALVES]);
    }

    /// 刚建就没了的说来过：这一层的、底座自己在子文件夹里建的，删掉、搬走都一样
    #[test]
    fn a_short_lived_name_comes_and_goes() {
        let mut watcher = Watcher::new(ALL, true, START, 4096);
        watcher.has([]);
        let short = |name: &str| Happened { created: true, removed: true, file: Some(7), ..event(name, None) };
        watcher.saw(&[short("t")]);
        assert_eq!(read(&mut watcher), ["1:t", "2:t"]);
        watcher.saw(&[Happened { created: true, ..left("u", 8) }]);
        assert_eq!(read(&mut watcher), ["1:u", "2:u"]);
        watcher.made("s\\v".encode_utf16().collect());
        watcher.saw(&[Happened { created: true, ..left("s\\v", 9) }]);
        assert_eq!(read(&mut watcher), ["1:s\\v", "2:s\\v"]);
        // 写临时文件再改名：建和改名分在两件里、合在一件里都说来过
        let made = Happened { created: true, file: Some(10), ..event("w", None) };
        watcher.saw(&[made.clone(), left("w", 10), came("x", 10)]);
        assert_eq!(read(&mut watcher), ["1:w", "4:w", "5:x"]);
        watcher.saw(&[Happened { renamed: true, file: Some(11), ..made }, came("y", 11)]);
        assert_eq!(read(&mut watcher), ["1:w", "4:w", "5:y"]);
        // Mac 分两批说的：先说建了，名字已经走了，不抢着说没了；「写过」晚到的也补上
        let made = Happened { created: true, file: Some(13), ..event("z", None) };
        watcher.saw(std::slice::from_ref(&made));
        assert_eq!(read(&mut watcher), ["1:z"]);
        watcher.saw(&[Happened { renamed: true, written: true, ..made.clone() }, came("y", 13)]);
        assert_eq!(read(&mut watcher), ["3:z", "2:y", "4:z", "5:y"]);
        watcher.saw(&[Happened { now: Some(now(14, 0, 1001, 1001)), file: Some(14), ..made.clone() }]);
        watcher.saw(&[Happened { removed: true, written: true, file: Some(14), ..made }]);
        assert_eq!(read(&mut watcher), ["1:z", "3:z", "2:z"]);
        // 先只说了属性，名字已经走了；建它的那件晚一批才说到。说过走了的又说一遍属性，不当成又来了一个
        watcher.made("s\\q".encode_utf16().collect());
        for (name, file) in [("q", 15), ("s\\q", 16)] {
            let early = Happened { described: true, file: Some(file), ..event(name, None) };
            let all = Happened { created: true, ..left(name, file) };
            watcher.saw(std::slice::from_ref(&early));
            assert_eq!(read(&mut watcher), Vec::<String>::new());
            watcher.saw(&[all]);
            assert_eq!(read(&mut watcher), [format!("1:{name}"), format!("2:{name}")]);
            watcher.saw(&[early]);
            watcher.made(name.encode_utf16().collect());
            watcher.saw(&[Happened { created: true, ..left(name, file + 10) }]);
            assert_eq!(read(&mut watcher), [format!("1:{name}"), format!("2:{name}")]);
            // 建它的那件又说一遍的，也不当成又来了一个；真的又有了，要说
            watcher.saw(&[Happened { created: true, file: Some(file + 10), ..event(name, None) }]);
            watcher.saw(&[Happened { removed: true, file: Some(file + 10), ..event(name, None) }]);
            assert_eq!(read(&mut watcher), Vec::<String>::new());
            watcher.saw(&[Happened { described: true, ..event(name, Some(now(6, 0, 900, 1001))) }]);
            assert_eq!(read(&mut watcher).first(), Some(&format!("1:{name}")));
        }
        // 没列过的地方，头一回说到时名字已经空了，说不准建它是不是开始盯以前的事；下一批说它又改名回来，就是那时来的。
        // 看号知道是以后才建的，马上说
        let made = Happened { created: true, file: Some(30), ..event("s\\r", None) };
        for (first, says) in [(None, [&[][..], &["1:s\\r"]]), (Some(29), [&["1:s\\r"], &[]])] {
            let mut watcher = Watcher::new(ALL, true, START, 4096);
            first.into_iter().for_each(|first| watcher.numbered_from(first));
            watcher.saw(std::slice::from_ref(&made));
            assert_eq!(read(&mut watcher), says[0]);
            watcher.saw(&[Happened { created: true, ..came("s\\r", 30) }]);
            assert_eq!(read(&mut watcher), says[1]);
        }
        // 写过的说改了；只听内容的听得到这一条，Mac 又说一遍的不再说
        for (filter, says) in [(ALL, &["1:w", "3:w", "2:w"][..]), (LAST_WRITE, &["3:w"])] {
            let mut watcher = Watcher::new(filter, false, START, 4096);
            watcher.has([]);
            let gone = Happened { created: true, written: true, removed: true, file: Some(12), ..event("w", None) };
            watcher.saw(std::slice::from_ref(&gone));
            assert_eq!(read(&mut watcher), says);
            watcher.saw(&[gone]);
            assert_eq!(read(&mut watcher), Vec::<String>::new());
        }
    }

    /// FAT32、exFAT 上的空文件没有自己的号，改一次名换一个：量到的样子也配得上
    #[test]
    fn an_empty_file_on_fat_changes_its_number() {
        let fake = |number: u64| u64::MAX - number;
        let mut watcher = Watcher::new(ALL, false, START, 4096);
        watcher.has([file("e0", fake(1))]);
        let there = Some(now(fake(2), 0, 900, 1002));
        let to = Happened { renamed: true, file: Some(fake(1)), now: there, ..event("e1", None) };
        watcher.saw(&[Happened { described: true, ..event("e1", there) }, left("e0", fake(1)), to]);
        assert_eq!(read(&mut watcher), ["4:e0", "5:e1"]);
        watcher.saw(&[Happened { removed: true, file: Some(fake(2)), ..event("e1", None) }]);
        assert_eq!(read(&mut watcher), ["2:e1"]);
        // 清空重写的换了号，还是那个文件
        let mut watcher = Watcher::new(ALL, false, START, 4096);
        watcher.has([file("doc", 400)]);
        watcher.saw(&[Happened { written: true, ..event("doc", Some(now(416, 9, 900, 1002))) }]);
        assert_eq!(read(&mut watcher), ["3:doc"]);
    }

    #[test]
    fn names_there_from_the_start_are_known() {
        let mut watcher = Watcher::new(ALL, false, START, 4096);
        watcher.has([file("old", 7)]);
        // 建的时间改成了以后的，还是原来那个
        watcher.saw(&[Happened { written: true, ..event("old", Some(now(7, 3, 2000, 1001))) }]);
        assert_eq!(read(&mut watcher), ["3:old"]);
        // 建的时间抄成了以前的，名字以前没有
        watcher.saw(&[Happened { created: true, written: true, ..event("copy", Some(now(8, 3, 10, 1001))) }]);
        assert_eq!(read(&mut watcher), ["1:copy", "3:copy"]);
        watcher.saw(&[Happened { created: true, removed: true, ..event("old", None) }]);
        assert_eq!(read(&mut watcher), ["2:old"]);
    }

    #[test]
    fn a_replaced_file_goes_and_comes() {
        let mut watcher = Watcher::new(ALL, false, START, 4096);
        watcher.saw(&[Happened { created: true, ..event("a", Some(now(7, 0, 1001, 1001))) }]);
        watcher.saw(&[Happened { created: true, removed: true, ..event("a", Some(now(8, 0, 1002, 1002))) }]);
        assert_eq!(read(&mut watcher), ["1:a", "2:a", "1:a"]);
        watcher.saw(&[Happened { created: true, removed: true, ..event("a", None) }]);
        assert_eq!(read(&mut watcher), ["2:a"], "见过的没了只说一次");
        watcher.settle();
        watcher.saw(&[Happened { created: true, removed: true, ..event("short", None) }]);
        assert_eq!(read(&mut watcher), ["1:short", "2:short"], "没见过的，建了又删");
    }

    /// 子文件夹里头一回见到的：时间是抄来的（复制、解压）也认得出是新的，说不准的先不说，后来改名过来再补，只补一次
    #[test]
    fn a_copy_in_a_subfolder_is_new_though_it_looks_old() {
        let since = 100 * 1_000_000_000;
        let mut watcher = Watcher::new(ALL, true, since, 4096);
        let made = |name: &str, id, born: i128| Happened {
            created: true,
            written: true,
            ..event(name, Some(now(id, 3, since - born * 1_000_000_000, since + 1)))
        };
        watcher.saw(&[made("in\\copy", 7, 40)]);
        assert_eq!(read(&mut watcher), ["1:in\\copy", "3:in\\copy"], "建的时间抄成了 40 秒以前的");
        watcher.saw(&[made("in\\late", 8, 5)]);
        assert_eq!(read(&mut watcher), ["3:in\\late"], "开始盯以前 5 秒建的，「建过」还挂着");
        watcher.made("in\\ours".encode_utf16().collect());
        watcher.saw(&[made("in\\ours", 9, 5)]);
        assert_eq!(read(&mut watcher), ["1:in\\ours", "3:in\\ours"], "底座自己刚建的");
        watcher.saw(&[Happened { created: false, ..made("in\\old", 10, 40) }]);
        assert_eq!(read(&mut watcher), ["3:in\\old"], "没说建过");
        // 刚建就被改名过来的盖上：头一件说建过、看到的已经是后来的那个，后一件才说改名
        watcher.saw(&[Happened { written: false, ..made("in\\over", 11, 5) }]);
        assert_eq!(read(&mut watcher), Vec::<String>::new());
        let over = Happened { renamed: true, written: false, ..made("in\\over", 11, 5) };
        watcher.saw(std::slice::from_ref(&over));
        assert_eq!(read(&mut watcher), ["1:in\\over"]);
        watcher.saw(&[over]);
        assert_eq!(read(&mut watcher), Vec::<String>::new());
        // 不听内容的也要听到新来的
        let mut names = Watcher::new(FILE_NAME, true, since, 4096);
        names.saw(&[made("in\\copy", 7, 40)]);
        assert_eq!(read(&mut names), ["1:in\\copy"]);
    }

    /// 盘上的号只增不减的：时间说什么都不算，号大的才是新来的（Window/watch_copy_tree、watch_write_tree）
    #[test]
    fn a_number_tells_what_is_new() {
        let mut watcher = Watcher::new(ALL, true, START, 4096);
        watcher.numbered_from(100);
        let one = |name: &str, id, born| Happened {
            created: true,
            written: true,
            ..event(name, Some(now(id, 3, born, 1001)))
        };
        watcher.saw(&[one("in\\aged", 100, -COPIED), one("in\\ahead", 99, 2000)]);
        assert_eq!(read(&mut watcher), ["3:in\\aged", "3:in\\ahead"], "刚建不久、时间改过的，还是本来就有的");
        watcher.saw(&[one("in\\copy", 101, 990)]);
        assert_eq!(read(&mut watcher), ["1:in\\copy", "3:in\\copy"], "时间早一点点也是新的");
        let moved = Happened { renamed: true, written: false, ..one("in\\moved", 98, 10) };
        watcher.saw(&[moved]);
        assert_eq!(read(&mut watcher), ["1:in\\moved"], "搬来的号是老的");
    }

    /// 文档「CreateHardLinkW」「FILE_NOTIFY_INFORMATION」：同号的几个名字各管各的。盘上报来的
    /// 「建过」可能是开始盯以前的，不能把老名字也当成刚来的。
    #[test]
    fn a_hard_link_is_new_even_when_its_number_is_old() {
        for first in [None, Some(50)] {
            let mut watcher = Watcher::new(FILE_NAME, true, START, 4096);
            if let Some(first) = first {
                watcher.numbered_from(first);
            }
            let old = Now { links: 3, ..now(7, 3, 990, 1001) };
            let link = |name| Happened { created: true, ..event(name, Some(old)) };
            let a = link("in\\a");
            let b = link("in\\b");
            assert!(!watcher.linked(a.name.clone(), 7));
            assert!(!watcher.linked(b.name.clone(), 7));
            assert!(!watcher.is_ready());
            watcher.saw(&[link("in\\old"), b.clone(), a.clone(), a.clone()]);
            assert_eq!(read(&mut watcher), ["1:in\\b", "1:in\\a"]);
            // Mac 先说到，底座核对完才知道是刚建的。两头都只补一次。
            let c = link("in\\c");
            watcher.saw(std::slice::from_ref(&c));
            assert!(!watcher.is_ready());
            assert!(watcher.linked(c.name.clone(), 7));
            assert!(!watcher.linked(c.name.clone(), 7));
            watcher.saw(&[a, b, c]);
            assert_eq!(read(&mut watcher), ["1:in\\c"]);
        }
    }

    /// 同名的上一份删了，紧接着给老文件建的硬链接也删了。两份都已不在，要对号，不能把记号给前一份。
    #[test]
    fn a_short_lived_hard_link_has_its_own_number() {
        let mut watcher = Watcher::new(FILE_NAME, true, START, 4096);
        watcher.numbered_from(50);
        let gone = |file| Happened { file: Some(file), created: true, removed: true, ..event("in\\x", None) };
        watcher.linked(gone(7).name, 7);
        assert_eq!(watcher.after_all(&gone(6)), None);
        watcher.saw(&[gone(6)]);
        assert_eq!(read(&mut watcher), ["2:in\\x"]);
        assert_eq!(watcher.after_all(&gone(7)), Some(gone(7)));
        watcher.saw(&[gone(7), gone(7)]);
        assert_eq!(read(&mut watcher), ["1:in\\x", "2:in\\x"]);
        assert_eq!(watcher.after_all(&gone(7)), None);
    }

    /// ReadDirectoryChangesW 的 bWatchSubtree、dwNotifyFilter 和缓冲区上限也管新名字。
    #[test]
    fn a_hard_link_obeys_the_watch_request() {
        let link = Happened { created: true, ..event("in\\x", Some(now(7, 0, 900, 1001))) };
        for (filter, subtree) in [(FILE_NAME, false), (DIR_NAME, true), (LAST_WRITE, true)] {
            let mut watcher = Watcher::new(filter, subtree, START, 4096);
            watcher.numbered_from(50);
            assert!(!watcher.linked(link.name.clone(), 7));
            assert!(watcher.made.is_empty());
            if subtree {
                watcher.saw(std::slice::from_ref(&link));
            }
            assert!(!watcher.is_ready());
        }
        let mut small = Watcher::new(FILE_NAME, true, START, 16);
        small.numbered_from(50);
        small.linked(link.name.clone(), 7);
        small.saw(&[link]);
        assert_eq!(small.take(16), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] }));
    }

    /// 子文件夹里刚建不久的文件被删：「建过」是盯以前的事还挂着，只说没了；自己刚建的、盯了很久的才两样都说
    #[test]
    fn a_young_file_in_a_subfolder_only_goes() {
        let gone = |name: &str| Happened { created: true, removed: true, ..event(name, None) };
        let mut watcher = Watcher::new(ALL, true, START, 4096);
        watcher.has([file("top", 7)]);
        watcher.made("in\\ours".encode_utf16().collect());
        watcher.saw(&[gone("in\\young"), gone("in\\ours"), gone("short")]);
        assert_eq!(read(&mut watcher), ["2:in\\young", "1:in\\ours", "2:in\\ours", "1:short", "2:short"]);
        watcher.settle();
        watcher.saw(&[gone("in\\later")]);
        assert_eq!(read(&mut watcher), ["1:in\\later", "2:in\\later"]);
    }

    /// 开始盯以前就做完的，说晚了也不报：列的时候没有、也没说建过的没了，列的时候已经是新名字的改名
    #[test]
    fn what_was_done_before_the_list_is_not_told() {
        let mut watcher = Watcher::new(ALL, false, START, 4096);
        watcher.has([file("cfg.ini", 7)]);
        let gone = Happened { removed: true, file: Some(5), ..event("s2.txt", None) };
        watcher.saw(&[gone, left("cfg.tmp", 7), came("cfg.ini", 7)]);
        assert_eq!(read(&mut watcher), Vec::<String>::new());
        // 以后真的存一次：旧的换成另一个号
        watcher.saw(&[Happened { created: true, ..left("cfg.tmp", 8) }, came("cfg.ini", 8)]);
        assert_eq!(read(&mut watcher), ["1:cfg.tmp", "2:cfg.ini", "4:cfg.tmp", "5:cfg.ini"]);
    }

    /// Window/watch_case：只改大小写的，先说旧名字没了，再说改名；文件夹、只听名字的一样，后来删掉的是新名字
    #[test]
    fn changing_only_case_says_three_things() {
        for (filter, folder) in [(ALL, false), (ALL, true), (FILE_NAME, false), (DIR_NAME, true)] {
            let mut watcher = Watcher::new(filter, true, START, 4096);
            watcher.has([(event("a1.txt", None).name, 7, folder)]);
            let left = Happened { folder, ..left("a1.txt", 7) };
            let came = Happened { folder, ..came("A1.TXT", 7) };
            // 开始盯以前写的，说得晚：问的时候已经改了名，按旧名字也找得到，属性刚变过，内容没有
            let there = Now { written: START - 1, ..now(7, 5, 900, START + 2) };
            let early = Happened { created: true, written: true, folder, ..event("a1.txt", Some(there)) };
            watcher.saw(&[early, left, came.clone()]);
            assert_eq!(read(&mut watcher), ["2:a1.txt", "4:a1.txt", "5:A1.TXT"], "{filter:#x}");
            watcher.saw(&[Happened { removed: true, now: None, ..came }]);
            assert_eq!(read(&mut watcher), ["2:A1.TXT"], "{filter:#x}");
        }
        assert!(differ_in_case(&event("é.txt", None).name, &event("É.TXT", None).name));
    }

    /// Window/watch_case。只换大小写要多一条删除；和原来整串转大写的判法对照，
    /// 包括大写展开为多个字符、代理对和转码时遇到的残缺单元。
    #[test]
    fn case_comparison_matches_whole_names() {
        let names =
            ["文档😀.txt", "文档😀.TXT", "文档😀.TXT2", "straße", "STRASSE", "ﬃ", "FFI", "𐐀", "𐐨", "Σ", "ς", "�", ""];
        let mut names: Vec<Vec<u16>> = names.iter().map(|s| s.encode_utf16().collect()).collect();
        names.extend([vec![0xd800], vec![0xdc00]]);
        for a in &names {
            for b in &names {
                let upper = |s: &[u16]| String::from_utf16_lossy(s).to_uppercase();
                assert_eq!(differ_in_case(a, b), a != b && upper(a) == upper(b), "{a:?} {b:?}");
            }
        }
    }

    /// 刷盘：底座照原样再设一次改的时间，Mac 只说属性改过；内容改过才报，关掉时不再报一次
    #[test]
    fn a_flush_tells_that_the_contents_changed() {
        let mut watcher = Watcher::new(SIZE | LAST_WRITE, false, START, 4096);
        watcher.has([file("log", 7), file("still", 8)]);
        let flushed = Happened { described: true, ..event("log", Some(now(7, 5, 900, 1001))) };
        watcher.saw(&[flushed.clone(), Happened { written: true, ..flushed.clone() }]);
        assert_eq!(read(&mut watcher), ["3:log"]);
        // 只改了属性的（状态改的时间在后，内容改的时间在前）不报
        let chmod = Now { written: 950, ..now(8, 5, 900, 1001) };
        watcher.saw(&[Happened { described: true, ..event("still", Some(chmod)) }]);
        assert_eq!(read(&mut watcher), Vec::<String>::new());
        // 新建的，写着没关：Mac 说写过的时候再报
        let mut watcher = Watcher::new(ALL, false, START, 4096);
        watcher.has([]);
        let new = Happened { described: true, ..event("new", Some(now(9, 5, 1001, 1001))) };
        watcher.saw(std::slice::from_ref(&new));
        assert_eq!(read(&mut watcher), ["1:new"]);
        watcher.saw(&[Happened { created: true, written: true, ..new }]);
        assert_eq!(read(&mut watcher), ["3:new"]);
    }

    /// 盯着的文件夹搬了家，这一层重新列一遍：和记着的对不上的名字
    #[test]
    fn a_second_list_finds_what_was_missed() {
        let mut watcher = Watcher::new(ALL, true, START, 4096);
        assert_eq!(watcher.differs(vec![file("a", 7), file("b", 8), file("c", 9)]), [], "开始没列过，从现在起算");
        watcher.saw(&[Happened { created: true, ..event("in\\d", Some(now(6, 0, 1001, 1001))) }]);
        assert_eq!(read(&mut watcher), ["1:in\\d"]);
        let name = |name: &str| event(name, None).name;
        let now = vec![file("a", 7), file("b", 10), ("n".encode_utf16().collect(), 11, true)];
        assert_eq!(
            watcher.differs(now),
            [(name("c"), Some(9), false), (name("b"), None, false), (name("n"), None, true)],
            "少了的、换了号的、多出来的"
        );
    }

    fn names_at_start(filter: u32, names: Vec<Listed>) -> Watcher {
        let mut watcher = Watcher::new(filter, false, START, 4096);
        watcher.has(names);
        watcher.numbered_from(10);
        watcher
    }

    /// Window/watch_case_names、watch_rename。名单先说了，迟到的改名两头合着说、分着说都不重复。
    #[test]
    fn late_renames_do_not_repeat_the_list() {
        for split in [false, true] {
            let mut watcher = names_at_start(FILE_NAME, vec![file("a", 7)]);
            watcher.check_names(vec![file("A", 7)]);
            assert_eq!(read(&mut watcher), ["2:a", "4:a", "5:A"]);
            let from = Happened { around: true, created: true, ..left("a", 7) };
            if split {
                watcher.saw(&[from]);
                watcher.check_names(vec![file("b", 7)]);
                assert!(read(&mut watcher).is_empty());
                watcher.saw(&[came("A", 7)]);
            } else {
                watcher.saw(&[from, came("A", 7)]);
            }
            assert!(!watcher.has_doubts());
            assert!(read(&mut watcher).is_empty());
            watcher.saw(&[left("A", 7), came("b", 7)]);
            assert_eq!(read(&mut watcher), ["4:A", "5:b"]);
        }
    }

    /// Window/watch_rename、watch_between。同一文件连改两次，原流最后才到，两对各报一次。
    #[test]
    fn two_renames_before_the_stream_arrives() {
        for split in 1..=3 {
            let mut watcher = names_at_start(FILE_NAME, vec![file("a", 7), file("x", 8)]);
            watcher.check_names(vec![file("b", 7), file("x", 8)]);
            assert_eq!(read(&mut watcher), ["4:a", "5:b"]);
            watcher.saw(&[left("x", 8), came("y", 8)]);
            assert_eq!(read(&mut watcher), ["4:x", "5:y"]);
            watcher.check_names(vec![file("c", 7), file("y", 8)]);
            assert_eq!(read(&mut watcher), ["4:b", "5:c"], "原流未到");
            let away = |name| Happened { around: true, ..left(name, 7) };
            let batch = [away("a"), away("b"), came("c", 7)];
            for part in batch.chunks(split) {
                watcher.saw(part);
            }
            assert!(read(&mut watcher).is_empty(), "原流到后不重报");
            watcher.check_names(vec![file("d", 7), file("y", 8)]);
            assert_eq!(read(&mut watcher), ["4:c", "5:d"]);
            watcher.lose();
            assert_eq!(watcher.take(4096).unwrap().status, Status::NOTIFY_ENUM_DIR);
            assert!(watcher.can_check_names());
        }
    }

    /// Window/watch_folder_files_only、watch_folder、watch_room_1。先说也要照筛选位、缓冲区。
    #[test]
    fn a_checked_name_uses_the_same_filter_and_buffer() {
        let dir = (file("d", 8).0, 8, true);
        for filter in [FILE_NAME, DIR_NAME, FILE_NAME | DIR_NAME] {
            let mut watcher = names_at_start(filter, vec![]);
            watcher.check_names(vec![dir.clone()]);
            assert_eq!(read(&mut watcher), if filter == FILE_NAME { vec![] } else { vec!["1:d"] });
            watcher.check_names(vec![]);
            assert_eq!(read(&mut watcher), if filter == FILE_NAME { vec![] } else { vec!["2:d"] });
            watcher.check_names(vec![file("x", 9)]);
            assert_eq!(read(&mut watcher), if filter == DIR_NAME { vec![] } else { vec!["1:x"] });
        }
        let mut watcher = names_at_start(FILE_NAME, vec![]);
        watcher.check_names(vec![file("x", 11)]);
        assert_eq!(watcher.take(1), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] }));
        watcher.saw(&[Happened { created: true, ..event("x", Some(now(11, 0, 1001, 1001))) }]);
        assert!(read(&mut watcher).is_empty());
    }

    /// Window/watch_replace、watch_between。名单给不出次序的，原流到以前不能先报其中一条。
    #[test]
    fn ambiguous_lists_leave_the_stream_in_charge() {
        let mut watcher = names_at_start(FILE_NAME, vec![file("a", 7), file("b", 8)]);
        for names in [
            vec![],
            vec![file("b", 7)],
            vec![file("a", 7), file("b", 9)],
            vec![file("c", 9), file("b", 8)],
            vec![file("a", 7), file("b", 8), file("c", 9), file("d", 10)],
            vec![file("a", 7), file("a", 7)],
            vec![file("a", 7), file("b", 8), file("in\\x", 9)],
        ] {
            watcher.check_names(names);
            assert!(read(&mut watcher).is_empty());
        }
        watcher.saw(&[left("a", 7), came("b", 7)]);
        assert_eq!(read(&mut watcher), ["2:b", "4:a", "5:b"]);
        let mut links = names_at_start(FILE_NAME, vec![file("a", 7), file("b", 7)]);
        links.check_names(vec![file("a", 7), file("c", 7)]);
        assert!(read(&mut links).is_empty());
    }

    /// Window/watch_inside_tree、watch_create_full。只看这一层会漏掉树里的记录或写入，继续等原流。
    #[test]
    fn only_complete_name_lists_can_go_first() {
        let many = (0..=MOST_RECHECKED).map(|i| file(&i.to_string(), i as u64)).collect();
        assert!(!names_at_start(FILE_NAME, many).can_check_names());
        for (filter, deep, listed, steady) in [
            (FILE_NAME, true, true, true),
            (FILE_NAME | SIZE, false, true, true),
            (LAST_WRITE, false, true, true),
            (DIR_NAME, false, false, true),
            (DIR_NAME, false, true, false),
        ] {
            let mut watcher = Watcher::new(filter, deep, START, 4096);
            if listed {
                watcher.has([]);
            }
            if steady {
                watcher.numbered_from(10);
            }
            assert!(!watcher.can_check_names());
            watcher.check_names(vec![file("x", 11)]);
            assert!(watcher.known.is_empty());
        }
    }

    fn folder(one: Happened) -> Happened {
        Happened { folder: true, ..one }
    }
    /// 盘上什么样，照名字找
    fn on(disk: Vec<(&str, Now)>) -> impl Fn(&[u16]) -> Option<Now> {
        let units = |name: &str| name.encode_utf16().collect::<Vec<_>>();
        let disk: HashMap<Vec<u16>, Now> = disk.into_iter().map(|(name, now)| (units(name), now)).collect();
        move |name| disk.get(name).copied()
    }

    /// 真 Windows Server 2025（文件夹里刚写过一笔就搬走、又搬回，六回都没有一条说文件没了）：说写过的那件，去看的时候文件夹
    /// 正不在；以后文件夹回来了、收拾以前又搬到别处了，都不报，照新地方有没有
    #[test]
    fn a_folder_away_for_a_moment_loses_nothing() {
        let start = || {
            let mut watcher = Watcher::new(ALL, true, START, 4096);
            watcher.has([(event("s", None).name, 3, true)]);
            watcher
        };
        let wrote = Happened { written: true, file: Some(10), ..event("s\\f", None) };
        let go = |from, to| [folder(left(from, 3)), folder(came(to, 3))];
        let there = |name| on(vec![(name, now(10, 5, 900, 1001))]);
        // 说走了、说回来了各一批；走了又回来，Mac 一批里合着说（两个名字各说一件）；一件没说
        let apart = vec![go("s", "t").to_vec(), go("t", "s").to_vec()];
        for (moves, told) in [(apart, 4), (vec![go("t", "s").to_vec()], 4), (vec![], 0)] {
            let mut watcher = start();
            watcher.saw(std::slice::from_ref(&wrote));
            moves.iter().for_each(|batch| watcher.saw(batch));
            assert_eq!(read(&mut watcher).len(), told);
            (0..3).for_each(|_| watcher.tidy(there("s\\f")));
            assert_eq!(read(&mut watcher), ["3:s\\f"]);
        }
        // 没回来：里头的跟着到了新名字底下；那以后真没了的照样报
        for (disk, want) in [(there("t\\f"), vec!["3:t\\f"]), (on(vec![]), vec!["2:t\\f"])] {
            let mut watcher = start();
            watcher.saw(std::slice::from_ref(&wrote));
            watcher.saw(&go("s", "t"));
            read(&mut watcher);
            (0..3).for_each(|_| watcher.tidy(&disk));
            assert_eq!(read(&mut watcher), want);
        }
        // 反过来：看的时候在，收拾的时候不在了，不说它来了
        for (disk, want) in [(vec![], vec![]), (vec![("s\\f", now(11, 5, 900, 1001))], vec!["1:s\\f"])] {
            let mut watcher = start();
            let there = Some(now(11, 5, 900, 1001));
            watcher.saw(&[Happened { removed: true, now: there, ..left("s\\f", 10) }]);
            assert_eq!(read(&mut watcher), ["2:s\\f"]);
            (0..3).for_each(|_| watcher.tidy(on(disk.clone())));
            assert_eq!(read(&mut watcher), want);
        }
    }

    /// 真 Windows Server 2025（删 a\f，把里头也有 f 的 b 改名成 a，再删 a\f，六回都报第二次）：文件夹换了人，它底下的名字从头算。
    /// 搬到别处的带着走，在那儿照样知道没了的没了、报过的报过
    #[test]
    fn a_name_in_another_folder_is_another_file() {
        let start = || {
            let mut watcher = Watcher::new(ALL, true, START, 4096);
            watcher.has([(event("a", None).name, 3, true), (event("b", None).name, 4, true)]);
            watcher.numbered_from(50);
            watcher
        };
        let gone = |name, file, created| Happened { removed: true, created, ..left(name, file) };
        let write = |name, file| Happened { written: true, ..event(name, Some(now(file, 6, 900, 1003))) };
        let (away, back) =
            ([folder(left("a", 3)), folder(came("old", 3))], [folder(left("b", 4)), folder(came("a", 4))]);
        let swap = [away.clone(), back.clone()].concat();
        // 改名走的、搬到盯着的地方外面的、删掉的，换上来的都是另一个
        let out = [folder(left("a", 3)), back[0].clone(), back[1].clone()];
        let deleted = [Happened { removed: true, ..folder(left("a", 3)) }, folder(came("a", 4))];
        for (change, told) in [
            (&swap[..], vec!["4:a", "5:old", "4:b", "5:a"]),
            (&out, vec!["2:a", "4:b", "5:a"]),
            (&deleted, vec!["2:a", "1:a"]),
        ] {
            for created in [false, true] {
                let mut watcher = start();
                watcher.saw(&[gone("a\\f", 10, created)]);
                assert_eq!(read(&mut watcher), ["2:a\\f"]);
                watcher.saw(change);
                assert_eq!(read(&mut watcher), told);
                let mut other = start();
                std::mem::swap(&mut watcher, &mut other);
                // 只改内容的只说改了
                watcher.saw(&[gone("a\\f", 10, created)]);
                watcher.saw(change);
                read(&mut watcher);
                watcher.saw(&[write("a\\f", 11)]);
                assert_eq!(read(&mut watcher), ["3:a\\f"]);
                other.saw(&[gone("a\\f", 11, created)]);
                assert_eq!(read(&mut other), ["2:a\\f"], "{told:?}");
                // Mac 又说一遍的不再报
                other.saw(&[gone("a\\f", 11, created)]);
                assert_eq!(read(&mut other), Vec::<String>::new());
                // 里头记着的是以前那个的：换来的没了当场就说，不等收拾
                let mut known = start();
                known.saw(&[write("a\\f", 10)]);
                known.saw(change);
                read(&mut known);
                known.saw(&[gone("a\\f", 11, created)]);
                assert_eq!(read(&mut known), ["2:a\\f"], "{told:?}");
            }
        }
        // 跟着走的：报过来了的，在新地方、又搬回来，都不再报来了
        let mut watcher = start();
        let new = Happened { created: true, written: true, ..event("a\\g", Some(now(60, 5, 1001, 1001))) };
        watcher.saw(&[gone("a\\f", 10, false), new]);
        assert_eq!(read(&mut watcher), ["2:a\\f", "1:a\\g", "3:a\\g"]);
        watcher.saw(&away);
        read(&mut watcher);
        watcher.saw(&[write("old\\g", 60)]);
        assert_eq!(read(&mut watcher), ["3:old\\g"]);
        watcher.saw(&[folder(left("old", 3)), folder(came("a", 3))]);
        assert_eq!(read(&mut watcher), ["4:old", "5:a"]);
        let more = Now { size: 7, ..now(60, 7, 1001, 1004) };
        watcher.saw(&[Happened { now: Some(more), ..write("a\\g", 60) }]);
        assert_eq!(read(&mut watcher), ["3:a\\g"]);
        // 文件夹先说了里头的、后说自己来了：里头报过的不再报
        let inside = Happened { created: true, ..event("n\\f", Some(now(71, 0, 1005, 1005))) };
        let itself = Happened { created: true, ..folder(event("n", Some(now(70, 0, 1004, 1005)))) };
        watcher.saw(&[inside, itself]);
        watcher
            .saw(&[Happened { described: true, ..event("n\\f", Some(Now { mode: 0o600, ..now(71, 0, 1005, 1006) })) }]);
        assert_eq!(read(&mut watcher), ["1:n\\f", "1:n", "3:n\\f"]);
    }

    /// 文件夹搬到盯着的地方外面又搬回来（真 Windows Server 2025）：里头盯以后才建的，说过来了，改它不再说一遍；在外面删了、
    /// 回来再建同名的只说来了，不说没了。真的新来的照说：在外面放进去的、给它起的另一个名字
    #[test]
    fn what_left_with_its_folder_is_not_new_when_it_comes_back() {
        for (filter, first, wrote) in
            [(ALL, vec!["1:a\\n", "3:a\\n"], vec!["3:b\\n"]), (FILE_NAME, vec!["1:a\\n"], vec![])]
        {
            let start = || {
                let mut watcher = Watcher::new(filter, true, START, 4096);
                watcher.has([(event("a", None).name, 3, true), (event("k", None).name, 4, true)]);
                watcher.numbered_from(50);
                let made = |name, file| Happened { created: true, ..wrote_to(name, file) };
                watcher.saw(&[made("a\\n", 60), made("a\\s\\m", 61)]);
                assert_eq!(read(&mut watcher)[..first.len()], first[..]);
                watcher.saw(&[folder(left("a", 3))]);
                // 回来时可以叫别的名字
                watcher.saw(&[folder(came("b", 3))]);
                read(&mut watcher);
                watcher
            };
            let mut watcher = start();
            watcher.saw(&[wrote_to("b\\n", 60)]);
            assert_eq!(read(&mut watcher), wrote);
            let new = |name, file| {
                let mut watcher = start();
                watcher.saw(&[Happened { created: true, ..wrote_to(name, file) }]);
                read(&mut watcher).first().cloned()
            };
            // 号不一样的、不在原来那儿的是新来的
            assert_eq!(new("b\\n", 70), Some("1:b\\n".into()));
            for name in ["b\\n2", "k\\n", "b\\s\\n"] {
                assert_eq!(new(name, 60), Some(format!("1:{name}")));
            }
            assert_ne!(new("b\\s\\m", 61), Some("1:b\\s\\m".into()));
            // 「建过」还挂着的时候删了、改了名、搬走：早说过它来了
            let hung = |one| Happened { created: true, written: true, ..one };
            for (batch, want) in [
                (vec![Happened { removed: true, ..hung(left("b\\n", 60)) }], vec!["2:b\\n"]),
                (vec![hung(left("b\\n", 60)), came("b\\m", 60)], vec!["4:b\\n", "5:b\\m"]),
                (vec![hung(left("b\\n", 60)), came("k\\m", 60)], vec!["2:b\\n", "1:k\\m"]),
                (vec![hung(left("b\\n", 60))], vec!["2:b\\n"]),
            ] {
                let mut watcher = start();
                watcher.saw(&batch);
                assert_eq!(read(&mut watcher), want);
            }
            // 在外面删了，回来以后在原来的名字上照别的硬链接名重新建：是新来的。没说建过的只是改了它；文件夹的「链接数」是里头几项
            let linked = |created, folder| {
                let mut watcher = start();
                let one = event("b\\n", Some(Now { links: 2, ..now(60, 6, 1001, 1003) }));
                watcher.saw(&[Happened { created, folder, ..one }]);
                read(&mut watcher)
            };
            assert_eq!(linked(true, false).first(), Some(&"1:b\\n".into()));
            assert_eq!([linked(false, false), linked(true, true)], [vec![], Vec::<String>::new()]);
        }
    }

    #[test]
    fn only_what_was_asked_for() {
        let folder = |filter| {
            let mut watcher = Watcher::new(filter, false, START, 4096);
            watcher.saw(&[
                Happened { created: true, folder: true, ..event("dir", Some(now(7, 0, 1001, 1001))) },
                Happened { created: true, written: true, ..event("file", Some(now(8, 3, 1001, 1001))) },
            ]);
            read(&mut watcher)
        };
        assert_eq!(folder(FILE_NAME), ["1:file"]);
        assert_eq!(folder(DIR_NAME), ["1:dir"]);
        assert_eq!(folder(SIZE), ["3:file"]);
        assert_eq!(folder(SECURITY), Vec::<String>::new());
        let mut watcher = Watcher::new(ATTRIBUTES, false, START, 4096);
        watcher.saw(&[Happened { renamed: true, described: true, ..event("a", Some(now(7, 0, 900, 1001))) }]);
        assert_eq!(read(&mut watcher), ["3:a"]);
        let deep: Vec<u16> = "dir\\file".encode_utf16().collect();
        assert!(!Watcher::new(ALL, false, START, 1).covers(&deep));
        assert!(Watcher::new(ALL, true, START, 1).covers(&deep));
        assert!(!Watcher::new(ALL, true, START, 1).covers(&[]), "盯着的文件夹自己");
    }

    /// 只要建立时间、只要看过的时间的（tools/nt-answers/firefox/watchtime.c）：设了自己要的那个才说，设别的、写内容、改属性、
    /// 新来的、改名都不说
    #[test]
    fn times_are_told_apart() {
        let told = |filter: u32, change: fn(&mut Now), before: bool| {
            let mut watcher = Watcher::new(filter, false, START, 4096);
            watcher.has([file("a", 7)]);
            let first = now(7, 5, 900, 1001);
            if before {
                watcher.saw(&[Happened { written: true, ..event("a", Some(first)) }]);
                assert_eq!(read(&mut watcher), Vec::<String>::new());
            }
            let mut after = Now { changed: 1002, ..first };
            change(&mut after);
            watcher.saw(&[Happened { described: true, written: true, ..event("a", Some(after)) }]);
            read(&mut watcher)
        };
        let nothing = Vec::<String>::new();
        let created = |now: &mut Now| now.created = 10;
        let accessed = |now: &mut Now| now.accessed = 20;
        assert_eq!(
            (told(CREATION, created, true), told(CREATION, accessed, true)),
            (vec!["3:a".into()], nothing.clone())
        );
        assert_eq!(
            (told(LAST_ACCESS, accessed, true), told(LAST_ACCESS, created, true)),
            (vec!["3:a".into()], nothing.clone())
        );
        for change in [|now: &mut Now| (now.size, now.written) = (8, 1002), |now: &mut Now| now.mode = 0o444] {
            assert_eq!(told(CREATION | LAST_ACCESS, change, true), nothing);
        }
        // 头一回见到的：不知道改了哪一样，Mac 说属性改过就说；没要这两种的不说
        assert_eq!(
            (told(CREATION, created, false), told(FILE_NAME, created, false)),
            (vec!["3:a".into()], nothing.clone())
        );
        // 新来的不说，建好以后设成早先的才说；搬来的带着自己的，不说
        let arrives = |created: i128, renamed: bool| {
            let mut watcher = Watcher::new(CREATION, false, START, 4096);
            watcher.has([]);
            let came = Happened { created: true, described: true, written: true, renamed, ..event("b", None) };
            watcher.saw(&[Happened { now: Some(now(8, 3, created, 1001)), ..came }]);
            read(&mut watcher)
        };
        assert_eq!((arrives(1001, false), arrives(10, true)), (nothing.clone(), nothing));
        assert_eq!(arrives(10, false), ["3:b"]);
    }

    /// 真机 two-files/watched 的 delete_then_write_back，加上 Window/watch_rename。
    /// 删后重建、改名各拆成两批，中间同文件夹有一笔普通写入。程序最后才取，顺序和对齐不能变。
    #[test]
    fn changes_accumulate_across_plain_and_rename_batches() {
        let mut watcher = Watcher::new(ALL, false, START, 4096);
        watcher.has([file("文", 7), file("旁", 8)]);
        watcher.saw(&[Happened { removed: true, file: Some(7), ..event("文", None) }]);
        watcher.saw(&[Happened { created: true, ..wrote_to("文", 9) }]);
        watcher.saw(&[Happened { around: true, ..left("文", 9) }]);
        watcher.saw(&[wrote_to("旁", 8)]);
        assert!(watcher.has_doubts());
        watcher.saw(&[came("新", 9)]);
        assert!(!watcher.has_doubts());
        assert_eq!(read(&mut watcher), ["2:文", "1:文", "3:文", "3:旁", "4:文", "5:新"]);
        assert!(!watcher.is_ready());
    }

    /// Server 2025 Window/watch_between、watch_pending，文档 FILE_NOTIFY_INFORMATION。
    /// 两次来拿之间攒了三条。前两条各补两个零，末条的偏移是零，名字后就结束。
    #[test]
    fn records_between_requests() -> Result<(), &'static str> {
        let mut watcher = Watcher::new(ALL, false, START, 80);
        let two: Vec<_> = "two.txt".encode_utf16().collect();
        let three: Vec<_> = "three".encode_utf16().collect();
        let batch = |watcher: &mut Watcher| {
            watcher.push(Action::Added, &two);
            watcher.push(Action::Added, &three);
            watcher.push(Action::Removed, &two);
        };
        batch(&mut watcher);
        let got = watcher.take(80).ok_or("漏了两次请求之间的通知")?;
        assert_eq!(got.status, Status::SUCCESS);
        let mut expected = Vec::new();
        for (header, name) in [([28u32, 1, 14], "two.txt\0"), ([24, 1, 10], "three\0"), ([0, 2, 14], "two.txt")] {
            expected.extend(header.into_iter().flat_map(u32::to_le_bytes));
            expected.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
        }
        assert_eq!(got.bytes, expected);

        // 末条不算对齐（watchroom.c）。Window/watch_room_*：放不下就整批重扫，重问时不重放。
        batch(&mut watcher);
        assert_eq!(watcher.take(77), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] }));
        assert_eq!(watcher.take(80), None);
        watcher.push(Action::Added, &two);
        let single = watcher.take(80).ok_or("重扫后漏了新通知")?;
        assert_eq!(single.bytes.len(), 26);
        assert_eq!(unpack(&single.bytes), ["1:two.txt"]);
        Ok(())
    }

    /// B141㉑ 的内部用量。按 FILE_NOTIFY_INFORMATION，每条 18 字节，连对齐算 20。
    /// 第 65 条要扩容，不能按翻倍留到 128 条。交出时沿用原缓冲，溢出时立即归还。
    #[test]
    fn packed_records_use_one_bounded_buffer() -> Result<(), &'static str> {
        let name: Vec<_> = "稿📁".encode_utf16().collect();
        let mut watcher = Watcher::new(ALL, false, START, 1300);
        for overflow in [false, true] {
            for _ in 0..65 {
                watcher.push(Action::Modified, &name);
            }
            assert!(watcher.changes.capacity() <= 1300);
            let buffer = watcher.changes.as_ptr();
            if overflow {
                watcher.push(Action::Modified, &name);
                assert_eq!(watcher.changes.capacity(), 0);
            }
            let got = watcher.take(1300).ok_or("漏了整批通知")?;
            assert_eq!(watcher.changes.capacity(), 0);
            if overflow {
                assert_eq!(got, Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] });
            } else {
                assert_eq!(got.status, Status::SUCCESS);
                assert_eq!(got.bytes.as_ptr(), buffer);
                assert_eq!(got.bytes.len(), 1298);
                assert_eq!(unpack(&got.bytes), ["3:稿📁"; 65]);
            }
        }
        Ok(())
    }

    /// 文档 FILE_NOTIFY_INFORMATION 和 Window/watch_room_*。每条按四字节计，末条交出去时不带补齐的零。
    #[test]
    fn odd_names_at_the_buffer_limit() -> Result<(), &'static str> {
        let mut watcher = Watcher::new(FILE_NAME, false, START, 32);
        watcher.has([]);
        let add = |name: &str, id| Happened { created: true, ..event(name, Some(now(id, 0, 1001, 1001))) };
        watcher.saw(&[add("甲", 1), add("乙", 2)]);
        let got = watcher.take(32).ok_or("刚好放下时漏了通知")?;
        assert_eq!(got.status, Status::SUCCESS);
        assert_eq!(got.bytes.len(), 30);
        assert_eq!(unpack(&got.bytes), ["1:甲", "1:乙"]);

        watcher.saw(&[add("丙", 3), add("丁", 4)]);
        watcher.saw(&[add("戊", 5)]);
        assert_eq!(watcher.take(4096), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] }));
        watcher.saw(&[add("己", 6), add("庚", 7)]);
        assert_eq!(read(&mut watcher), ["1:己", "1:庚"]);
        Ok(())
    }

    #[test]
    fn too_much_says_look_yourself() {
        let add = |i: u64| Happened { created: true, ..event(&format!("{i:04}"), Some(now(i, 0, 1001, 1001))) };
        let mut watcher = Watcher::new(ALL, false, START, 50);
        watcher.saw(&[add(1), add(2)]);
        assert_eq!(read(&mut watcher), ["1:0001", "1:0002"]);
        watcher.saw(&[add(3), add(4), add(5), add(6)]);
        let lost = || Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: Vec::new() });
        assert_eq!(watcher.take(4096), lost());
        assert_eq!(watcher.take(4096), None);
        watcher.saw(&[add(7)]);
        assert_eq!(watcher.take(19), lost(), "要 20 个字节");
        watcher.saw(&[add(8)]);
        assert_eq!(watcher.take(20).unwrap().bytes.len(), 20);
    }

    /// 真 Mac 的样子（本机量过）：同一个名字上的同一个文件，一批里的几件合成一件，排在最后那件的位置，以前的标志可能还挂着；
    /// 改名是两头各一件，给盖掉的那个再一件；一批在哪里断开、去看盘时又过了几下，都不一定。
    /// 一半的串里还动文件夹：改名、对换、走了又回来、搬到外面再搬回来、整个删掉再建、拿装好的换上来，里头的文件 Mac 都不单说。
    /// 随便动一串，等它都说完、安静了，照报的记账（文件夹来了的，看一眼里头有什么），名单要和盘上的一样
    #[test]
    fn what_is_told_adds_up_to_what_is_there() {
        let seeds = std::env::var("WATCH_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(4000u64);
        let from = std::env::var("WATCH_FROM").ok().and_then(|n| n.parse().ok()).unwrap_or(1u64);
        let mut wrong = 0;
        for seed in from..=seeds {
            let (told, there, log) = random_folder(seed);
            if told != there {
                wrong += 1;
                if wrong <= 3 {
                    eprintln!("种子 {seed}：报的 {told:?}，盘上 {there:?}\n{}", log.join("\n"));
                }
            }
        }
        assert_eq!(wrong, 0, "{seeds} 串里最后对不上的");
    }

    type Disk = std::collections::BTreeMap<String, Now>;

    fn random_folder(seed: u64) -> (Vec<String>, Vec<String>, Vec<String>) {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut roll = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 20) % n
        };
        const CREATED: u8 = 1;
        const REMOVED: u8 = 2;
        const RENAMED: u8 = 4;
        const WRITTEN: u8 = 8;
        let names = ["f", "g", "h", "a\\f", "a\\g", "b\\f"];
        let folders = ["a", "b", "c", "a", "b", "c.old"];
        let moves = seed.is_multiple_of(2);
        let mut disk = Disk::new();
        for (at, name) in names.iter().enumerate().filter(|_| roll(2) == 0).collect::<Vec<_>>() {
            disk.insert((*name).into(), now(10 + at as u64, 3, 900, 900));
        }
        disk.extend([("a", 3), ("b", 4)].map(|(name, id)| (name.to_string(), folder_now(id, 900))));
        let mut watcher = Watcher::new(ALL, true, START, 1 << 20);
        let top = disk.iter().filter(|(name, _)| !name.contains('\\'));
        let list = |(name, now): (&String, &Now)| (name.encode_utf16().collect(), now.id, is_folder(now));
        watcher.has(top.map(list).collect::<Vec<_>>());
        // 搬到外面去了的
        let mut outside = Disk::new();
        if roll(2) == 0 {
            watcher.numbered_from(50);
        }
        let mut told = Heard { names: disk.keys().cloned().collect(), ..Heard::default() };
        let (mut log, mut next) = (vec![format!("  开始 {:?}", told.names)], 100);
        // 每动一下以后盘上的样子，和 Mac 要说的
        let mut after = vec![disk.clone()];
        let mut says: Vec<(usize, String, u64, u8)> = Vec::new();
        let swaps = roll(3) == 0;
        while after.len() < 30 {
            let (p, q) = (names[roll(6) as usize], names[roll(6) as usize]);
            let mut steps: Vec<(&str, String, String)> = Vec::new();
            let step = |what, p: &str, q: &str| (what, p.to_string(), q.to_string());
            let aside = format!("{p}.tmp");
            let (d, e) = (folders[roll(6) as usize], folders[roll(6) as usize]);
            match roll(if swaps { 9 } else { 8 }) {
                _ if moves && roll(4) == 0 => match roll(6) {
                    0 | 1 => steps.push(step("改名", d, e)),
                    2 => steps.extend([step("改名", d, "s"), step("改名", e, d), step("改名", "s", e)]),
                    3 => steps.extend([step("改名", d, "s"), step("写", p, ""), step("改名", "s", d)]),
                    4 => steps.extend([step("搬走", d, ""), step("写", p, ""), step("搬来", d, "")]),
                    _ => {
                        let inside = [format!("{d}\\f"), format!("{d}\\g")];
                        steps.extend(inside.iter().map(|name| step("删", name, "")));
                        steps.extend([step("删", d, ""), step("建", d, "")]);
                    }
                },
                0 | 1 => steps.push(step("写", p, "")),
                2 | 3 => steps.push(step("删", p, "")),
                4 => steps.push(step("改名", p, q)),
                5 => steps.push(step("盖", p, q)),
                6 => steps.extend([step("写", &aside, ""), step("盖", &aside, p)]),
                7 => steps.extend([step("改名", p, &aside), step("写", p, ""), step("删", &aside, "")]),
                _ => steps.push(step("换", p, q)),
            }
            for (what, p, q) in steps {
                let (at, time) = (after.len(), START + after.len() as i128);
                // 上面的文件夹不在的动不了；有东西的文件夹删不掉
                let nowhere = |name: &str| name.split_once('\\').is_some_and(|(folder, _)| !disk.contains_key(folder));
                if nowhere(&p) || nowhere(&q) || what == "删" && !inside_of(&disk, &p).is_empty() {
                    continue;
                }
                let mut say = |name: &str, file: u64, flag| says.push((at, name.to_string(), file, flag));
                match (what, disk.get(&p).copied(), disk.get(&q).copied()) {
                    ("建", None, _) => {
                        next += 1;
                        disk.insert(p.clone(), folder_now(next, time));
                        say(&p, next, CREATED);
                    }
                    ("搬走", Some(old), _) if outside.is_empty() => {
                        for name in inside_of(&disk, &p).into_iter().chain([p.clone()]) {
                            outside.insert(name[p.len()..].into(), disk.remove(&name).unwrap());
                        }
                        say(&p, old.id, RENAMED);
                    }
                    ("搬来", None, _) if !outside.is_empty() => {
                        say(&p, outside[""].id, RENAMED);
                        disk.extend(
                            std::mem::take(&mut outside).into_iter().map(|(rest, now)| (format!("{p}{rest}"), now)),
                        );
                    }
                    ("写", None, _) => {
                        next += 1;
                        disk.insert(p.clone(), now(next, 5, time, time));
                        say(&p, next, CREATED | WRITTEN);
                    }
                    ("写", Some(old), _) => {
                        disk.insert(p.clone(), Now { size: old.size + 1, written: time, changed: time, ..old });
                        say(&p, old.id, WRITTEN);
                    }
                    ("删", Some(old), _) => {
                        disk.remove(&p);
                        say(&p, old.id, REMOVED);
                    }
                    ("改名", Some(old), None) | ("盖", Some(old), _) if p != q => {
                        for name in inside_of(&disk, &p) {
                            let now = disk.remove(&name).unwrap();
                            disk.insert(format!("{q}{}", &name[p.len()..]), now);
                        }
                        let over = disk.insert(q.clone(), Now { changed: time, ..old });
                        disk.remove(&p);
                        say(&p, old.id, RENAMED);
                        say(&q, old.id, RENAMED);
                        over.into_iter().for_each(|over| say(&q, over.id, RENAMED));
                    }
                    ("换", Some(a), Some(b)) if p != q => {
                        disk.insert(q.clone(), Now { changed: time, ..a });
                        disk.insert(p.clone(), Now { changed: time, ..b });
                        [(&p, b.id), (&q, a.id), (&q, b.id), (&p, a.id)]
                            .iter()
                            .for_each(|(n, id)| say(n, *id, RENAMED));
                    }
                    _ => continue,
                }
                log.push(format!("  {at} {what} {p} {q}"));
                after.push(disk.clone());
            }
        }
        let clings = roll(3);
        let mut cling: HashMap<(String, u64), u8> = HashMap::new();
        let (mut from, mut look) = (0, 0);
        while from < says.len() {
            let most = [3, 12][roll(2) as usize];
            let to = says.len().min(from + 1 + roll(most) as usize);
            let mut batch: Vec<(String, u64, u8)> = Vec::new();
            // 以前说过的，偶尔再说一遍
            let again = (roll(8) == 0 && from > 0).then(|| says[roll(from as u64) as usize].clone());
            for (_, name, file, flag) in again.iter().chain(&says[from..to]) {
                let before = batch.iter().position(|(n, f, _)| (n, f) == (name, file));
                let flags = flag | before.map_or(0, |at| batch.remove(at).2);
                batch.push((name.clone(), *file, flags));
            }
            look = look.max(says[to - 1].0);
            from = to;
            let mut all: Vec<Happened> = Vec::new();
            for (name, file, flags) in batch {
                look = (look + roll(4).saturating_sub(2) as usize).min(after.len() - 1);
                let old = cling.entry((name.clone(), file)).or_default();
                let flags = if clings == 0 || clings == 1 && roll(2) == 0 { flags | *old } else { flags };
                *old |= flags;
                all.push(Happened {
                    file: Some(file),
                    folder: !name.contains('\\') && !["f", "g", "h"].contains(&&name[..1]),
                    created: flags & CREATED != 0,
                    removed: flags & REMOVED != 0,
                    renamed: flags & RENAMED != 0,
                    written: flags & WRITTEN != 0,
                    ..event(&name, after[look].get(&name).copied())
                });
            }
            let mut seen = HashSet::new();
            for one in all.iter_mut().rev().filter(|one| seen.insert(one.file)) {
                one.around = one.leaves() && after[look].values().any(|now| Some(now.id) == one.file);
            }
            for one in &all {
                let marks = [(one.created, "建"), (one.removed, "删"), (one.renamed, "改名"), (one.written, "写")];
                let marks: String = marks.iter().filter(|(is, _)| *is).map(|(_, mark)| *mark).collect();
                let name = String::from_utf16_lossy(&one.name);
                log.push(format!(
                    "    听 {name} #{} {marks} 现在 {:?} {}",
                    one.file.unwrap(),
                    one.now.map(|now| now.id),
                    one.around
                ));
            }
            watcher.saw(&all);
            let seen = |look: usize| {
                let there = &after[look];
                move |name: &[u16]| there.get(&String::from_utf16_lossy(name)).copied()
            };
            if roll(6) == 0 {
                watcher.tidy(seen(look));
                log.push("    收拾".into());
            }
            hear(&mut watcher, &mut told, &mut log, &after[look]);
        }
        for _ in 0..3 {
            watcher.tidy(|name| disk.get(&String::from_utf16_lossy(name)).copied());
            hear(&mut watcher, &mut told, &mut log, &disk);
        }
        (told.names.into_iter().collect(), disk.into_keys().collect(), log)
    }

    const FOLDER: u32 = 0o40000;
    fn folder_now(id: u64, time: i128) -> Now {
        Now { mode: FOLDER, ..now(id, 0, time, time) }
    }
    fn is_folder(now: &Now) -> bool {
        now.mode & FOLDER != 0
    }
    fn inside_of(disk: &Disk, name: &str) -> Vec<String> {
        disk.keys().filter(|one| one.strip_prefix(name).is_some_and(|rest| rest.starts_with('\\'))).cloned().collect()
    }

    /// 盯着文件夹的程序记的账
    #[derive(Default)]
    struct Heard {
        names: std::collections::BTreeSet<String>,
        /// 来了的文件夹，去看的时候又不在，等它回来再看：Mac 把走和回合成一件说，回来的那一下报不出来
        missed: std::collections::BTreeSet<String>,
    }

    /// 照报的记账，和平常盯着文件夹的程序一样：改了名的，里头的跟着走；来了个文件夹，看一眼里头有什么。`disk` 是听到的时候盘上的样子
    fn hear(watcher: &mut Watcher, told: &mut Heard, log: &mut Vec<String>, disk: &Disk) {
        let Heard { names, missed } = told;
        let look = |names: &mut std::collections::BTreeSet<String>, name: &str| {
            let there = disk.get(name).is_some_and(is_folder);
            if there {
                names.retain(|one| !one.starts_with(&format!("{name}\\")));
                names.extend(inside_of(disk, name));
            }
            there
        };
        let mut carried: Vec<String> = Vec::new();
        for one in watcher.take(1 << 20).map(|taken| unpack(&taken.bytes)).unwrap_or_default() {
            let (action, name) = one.split_once(':').unwrap();
            let inside =
                |one: &String| one.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'));
            if ["2", "4", "5"].contains(&action) {
                let gone: Vec<String> = names.extract_if(.., |one| inside(one)).collect();
                missed.remove(name);
                match action {
                    "4" => carried = gone.iter().map(|one| one[name.len()..].to_string()).collect(),
                    "5" => names.extend(carried.drain(..).map(|rest| format!("{name}{rest}"))),
                    _ => {}
                }
            }
            if ["1", "5"].contains(&action) {
                names.insert(name.into());
                if !look(names, name) {
                    missed.insert(name.into());
                }
            }
            log.push(format!("      报 {one}"));
        }
        missed.retain(|name| names.contains(name) && !look(names, name));
    }
}
