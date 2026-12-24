// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盯着一个文件夹（`NtNotifyChangeDirectoryFile`，文档「ReadDirectoryChangesW」「FILE_NOTIFY_INFORMATION」，[MS-FSA] 2.1.5.11）：
//! Mac 说「这个名字上出过这些事」（[`Happened`]，一个名字上的几件事合在一起说，次序不全），这里换成 Windows 的一条条
//! 「加了、没了、改了、改名以前、改名以后」，照程序要的种类挑，攒着等程序来拿（[`Watcher::take`]）。
//!
//! 分清「新的」和「本来就有的」：盯着的文件夹这一层，开始的时候列一遍名字（[`Watcher::has`]，只列名字，不看里面）；子文件夹里头的
//! 不去走（可能很大，还会碰到 Mac 要问用户的地方），看建的时间在不在开始盯以后。复制、解压会把建的时间抄成以前的，
//! 所以盘上给文件的号只增不减的，看号比开始盯那一刻的大不大（[`Watcher::numbered_from`]）；别的盘再看 Mac 说没说「建过」、
//! 是不是底座自己刚建的（[`Watcher::made`]）。
//!
//! 依据：上面的文档和 tools/nt-answers/w_watch.h 的题（题目名写在规则旁边）。

use std::collections::{HashMap, HashSet};

use crate::Status;
use std::time::Duration;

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
/// 记着的名字最多这么多个，再多就从头记
const MOST_KNOWN: usize = 50_000;
/// 开始的时候最多记这一层的这么多个名字，再多当没列过
pub const MOST_LISTED: usize = 20_000;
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
}

/// 一个名字上出过的事
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Happened {
    /// 从盯着的文件夹算起，`\` 隔开
    pub name: Vec<u16>,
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

/// 见过的一个名字：是哪一个文件，看过它的样子没有（开始列的只有名字和号）
#[derive(Debug, Clone, Copy)]
struct Known {
    id: u64,
    folder: bool,
    looked: Option<Now>,
    /// 当成本来就有的，没报过「加了」，可是说不准
    unsure: bool,
}

/// 只差大小写的两个名字
fn differ_in_case(a: &[u16], b: &[u16]) -> bool {
    a != b && String::from_utf16_lossy(a).to_uppercase() == String::from_utf16_lossy(b).to_uppercase()
}

/// 列出来的一个名字：名字、号、是不是文件夹
pub type Listed = (Vec<u16>, u64, bool);

/// 名字在哪个文件夹里，和最后一段之前的部分
fn folder_of(name: &[u16]) -> &[u16] {
    &name[..name.iter().rposition(|&unit| unit == u16::from(b'\\')).unwrap_or(0)]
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
    known: HashMap<Vec<u16>, Known>,
    /// 这一层开始的时候有什么都在 `known` 里：不在的就是新来的
    listed: bool,
    /// 底座自己在子文件夹里刚建的，还没听 Mac 说到
    made: HashSet<Vec<u16>>,
    /// 开始盯过了 [`FLAGS_LAST`]
    settled: bool,
    changes: Vec<(Action, Vec<u16>)>,
    /// 攒的那些写出来几个字节
    bytes: usize,
    lost: bool,
}

/// 给程序的：状态码和写进它的地方的字节
#[derive(Debug, PartialEq, Eq)]
pub struct Taken {
    pub status: Status,
    pub bytes: Vec<u8>,
}

/// 一条记录占几个字节（文档「FILE_NOTIFY_INFORMATION」：三个 DWORD、名字，对齐到 4 个字节）
fn record_size(name: &[u16]) -> usize {
    (12 + name.len() * 2).next_multiple_of(4)
}

impl Watcher {
    pub fn new(filter: u32, subtree: bool, since: i128, most: usize) -> Watcher {
        Watcher {
            filter,
            subtree,
            since,
            first: None,
            most,
            known: HashMap::new(),
            listed: false,
            made: HashSet::new(),
            settled: false,
            changes: Vec::new(),
            bytes: 0,
            lost: false,
        }
    }

    /// 开始的时候这一层有什么
    pub fn has(&mut self, names: impl IntoIterator<Item = Listed>) {
        let known = |(name, id, folder)| (name, Known { id, folder, looked: None, unsure: false });
        self.known.extend(names.into_iter().map(known));
        self.listed = true;
    }

    /// 又列了一遍这一层（盯着的文件夹搬了家，中间可能漏听）：答和记着的对不上的名字，在不在、是不是文件夹，不在的排前面。
    /// 照它去看一眼再交给 [`Watcher::saw`]。开始没列过的比不了，从现在起算列过
    pub fn differs(&mut self, names: Vec<Listed>) -> Vec<(Vec<u16>, bool, bool)> {
        if !self.listed {
            self.has(names);
            return Vec::new();
        }
        let now: HashMap<&[u16], u64> = names.iter().map(|(name, id, _)| (name.as_slice(), *id)).collect();
        let top = self.known.iter().filter(|(name, _)| folder_of(name).is_empty());
        let mut gone: Vec<_> = top
            .filter(|(name, _)| !now.contains_key(name.as_slice()))
            .map(|(name, known)| (name.clone(), false, known.folder))
            .collect();
        gone.sort();
        let new = names.iter().filter(|(name, id, _)| self.known.get(name).is_none_or(|known| known.id != *id));
        gone.extend(new.map(|(name, _, folder)| (name.clone(), true, *folder)));
        gone
    }

    /// 这个盘给文件的号只增不减，开始盯那一刻给到 `id`：比它大的都是后来建的
    pub fn numbered_from(&mut self, id: u64) {
        self.first = Some(id);
    }

    /// 底座自己刚建了这个名字：在没列过的地方，Mac 说到它时知道是新的
    pub fn made(&mut self, name: Vec<u16>) {
        if self.covers(&name) && !self.surely_new(&name) {
            if self.made.len() >= MOST_KNOWN {
                self.made.clear();
            }
            self.made.insert(name);
        }
    }

    /// 开始盯过了 [`FLAGS_LAST`]
    pub fn settle(&mut self) {
        self.settled = true;
    }

    /// 名单里没有的话就一定是新来的：在列过的那一层。别的地方说不准
    fn surely_new(&self, name: &[u16]) -> bool {
        self.listed && folder_of(name).is_empty()
    }

    /// 该看的名字：不看子文件夹里头的只看一层
    pub fn covers(&self, name: &[u16]) -> bool {
        !name.is_empty() && (self.subtree || !name.contains(&u16::from(b'\\')))
    }

    fn push(&mut self, action: Action, name: &[u16]) {
        if self.lost {
            return;
        }
        self.bytes += record_size(name);
        if self.bytes > self.most {
            self.lose();
            return;
        }
        self.changes.push((action, name.to_vec()));
    }

    /// 变得太多、Mac 那边说漏了：以前攒的也不要了，程序自己从头看（[`Status::NOTIFY_ENUM_DIR`]）
    pub fn lose(&mut self) {
        self.lost = true;
        self.changes.clear();
        self.bytes = 0;
    }

    /// 名字出现、没了、改名，程序要不要听
    fn names(&self, folder: bool) -> bool {
        self.filter & if folder { DIR_NAME } else { FILE_NAME } != 0
    }

    /// Mac 说的一批，照先后
    pub fn saw(&mut self, batch: &[Happened]) {
        // 改名在 Mac 上是连着的两件事：旧名字没了、新名字有了
        let mut leaving: Option<(&Happened, Option<Known>)> = None;
        for one in batch {
            let before = self.known.remove(&one.name);
            if let Some((left, was)) = leaving.take() {
                // 搬到别的文件夹里的不算改名：旧的没了、新的来了（Window/watch_move_tree）
                let same = one.now.is_some_and(|now| was.is_none_or(|was| was.id == now.id));
                if one.renamed && same && left.folder == one.folder && folder_of(&left.name) == folder_of(&one.name) {
                    let stayed = before.is_some_and(|before| one.now.is_some_and(|now| now.id == before.id));
                    // 列的时候已经是新名字，旧名字没见过：开始盯以前就改完了，说晚了
                    let old_news = stayed && was.is_none() && self.surely_new(&left.name);
                    if self.names(one.folder) && !old_news {
                        // 盖掉了原来叫这个名字的（Window/watch_replace）
                        if before.is_some_and(|before| one.now.is_some_and(|now| now.id != before.id)) {
                            self.push(Action::Removed, &one.name);
                        }
                        // 只改大小写的，真 Windows 先说旧名字没了，再说改名（Window/watch_case）
                        if differ_in_case(&left.name, &one.name) {
                            self.push(Action::Removed, &left.name);
                        }
                        self.push(Action::RenamedOld, &left.name);
                        self.push(Action::RenamedNew, &one.name);
                    }
                    if let Some(now) = one.now {
                        let known = Known { id: now.id, folder: one.folder, looked: Some(now), unsure: false };
                        self.remember(&one.name, known);
                    }
                    continue;
                }
                self.gone(left, was);
            }
            match one.now {
                None if one.renamed && !one.removed => leaving = Some((one, before)),
                None => self.gone(one, before),
                Some(now) => {
                    let known = self.here(one, now, before);
                    self.remember(&one.name, known);
                }
            }
        }
        if let Some((left, was)) = leaving {
            self.gone(left, was);
        }
    }

    fn remember(&mut self, name: &[u16], known: Known) {
        self.made.remove(name);
        if self.known.len() >= MOST_KNOWN {
            self.known.clear();
            self.listed = false;
        }
        self.known.insert(name.to_vec(), known);
    }

    /// 现在不在的：没了；开始盯以后才建又没了的，两样都说
    fn gone(&mut self, one: &Happened, before: Option<Known>) {
        let made = self.made.remove(&one.name);
        if !self.names(one.folder) {
            return;
        }
        if before.is_none() {
            let new = self.surely_new(&one.name);
            // 列的时候就没有、也没说建过：开始盯以前就没了，说晚了
            if new && !one.created {
                return;
            }
            // 没列过的地方，「建过」可能是盯以前的事还挂着，那时只说没了（Window/watch_delete_tree）。
            // 改名走的不说来过：Mac 把以前建它的那一件也合在里面（Window/watch_move_tree）
            if one.created && !one.renamed && (new || made || self.settled) {
                self.push(Action::Added, &one.name);
            }
        }
        self.push(Action::Removed, &one.name);
    }

    /// 没列过的地方，头一回见到的名字是不是新来的（Window/watch_copy_tree、watch_write_tree）。不知道号的盘上：建的时间在开始盯以后；
    /// 底座自己刚建的；说建过、建的时间却早得多，是抄来的。说建过、建的时间早不了多少的说不准，当成本来就有的
    fn is_new(&self, one: &Happened, now: Now) -> bool {
        if let Some(first) = self.first {
            return now.id > first;
        }
        now.created >= self.since || self.made.contains(&one.name) || one.created && now.created < self.since - COPIED
    }

    /// 现在在的：新来的、换成了另一个、还是原来那个改过。答记成什么样
    fn here(&mut self, one: &Happened, now: Now, before: Option<Known>) -> Known {
        let known = |looked, unsure| Known { id: now.id, folder: one.folder, looked, unsure };
        let contents = self.filter & (SIZE | LAST_WRITE) != 0;
        let description = self.filter & (ATTRIBUTES | SECURITY) != 0;
        let was_here = match before {
            // 说不准的那些，后来才说到改名过来：就是那时来的，补上
            Some(before) => before.id == now.id && !(before.unsure && one.renamed),
            None => !self.surely_new(&one.name) && !one.renamed && !self.is_new(one, now),
        };
        if was_here {
            let (written, described) = match before.and_then(|before| before.looked) {
                Some(was) => {
                    let described = one.described && was.changed != now.changed;
                    ((was.size, was.written) != (now.size, now.written), described || was.mode != now.mode)
                }
                // 没看过以前的样子：信 Mac 说的，开始盯以前的事说晚了的不算
                None if now.changed < self.since => (false, false),
                // 底座刷盘以后照原样再设一次改的时间（host 的 `MacFile::flush`），Mac 只说属性改过
                None => (one.written || one.described && !one.folder && now.written >= self.since, one.described),
            };
            if contents && written || description && described || self.retimed(one, now, before) {
                self.push(Action::Modified, &one.name);
            }
            return known(Some(now), before.is_none_or(|before| before.unsure));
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
        known((!writing).then_some(now), false)
    }

    /// 本来就在的，建立时间、看过的时间改过没有，程序又要听（tools/nt-answers/firefox/watchtime.c 的 `creation_*`、`access_*`：
    /// 别的时间、内容、属性改了不算）。没看过以前的样子的不知道改了哪一样，同属性一样信 Mac 说的，宁可多报
    fn retimed(&self, one: &Happened, now: Now, before: Option<Known>) -> bool {
        let (created, accessed) = match before.and_then(|before| before.looked) {
            Some(was) => (was.created != now.created, was.accessed != now.accessed),
            None => {
                let told = one.described && now.changed >= self.since;
                (told, told)
            }
        };
        self.filter & CREATION != 0 && created || self.filter & LAST_ACCESS != 0 && accessed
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
        let changes = std::mem::take(&mut self.changes);
        let fits = !std::mem::take(&mut self.lost) && self.bytes <= room;
        self.bytes = 0;
        if !fits {
            return Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: Vec::new() });
        }
        let mut bytes = Vec::new();
        for (i, (action, name)) in changes.iter().enumerate() {
            let next = if i + 1 < changes.len() { record_size(name) } else { 0 };
            for word in [next, *action as usize, name.len() * 2] {
                bytes.extend((word as u32).to_le_bytes());
            }
            bytes.extend(name.iter().flat_map(|unit| unit.to_le_bytes()));
            // 对齐补的 0：最后一条后面不补
            if next != 0 {
                bytes.resize(bytes.len().next_multiple_of(4), 0);
            }
        }
        Some(Taken { status: Status::SUCCESS, bytes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: u32 = FILE_NAME | DIR_NAME | ATTRIBUTES | SIZE | LAST_WRITE;
    const START: i128 = 1000;

    fn now(id: u64, size: u64, created: i128, changed: i128) -> Now {
        Now { id, size, written: changed, accessed: created, created, changed, mode: 0o644 }
    }

    fn file(name: &str, id: u64) -> Listed {
        (name.encode_utf16().collect(), id, false)
    }

    fn event(name: &str, now: Option<Now>) -> Happened {
        Happened { name: name.encode_utf16().collect(), now, ..Happened::default() }
    }

    /// 拿出来的打成「号:名字」
    fn read(watcher: &mut Watcher) -> Vec<String> {
        let Some(taken) = watcher.take(4096) else { return Vec::new() };
        assert_eq!(taken.status, Status::SUCCESS);
        let (mut out, mut at) = (Vec::new(), 0);
        loop {
            let word = |i: usize| u32::from_le_bytes(taken.bytes[at + i..at + i + 4].try_into().unwrap());
            let name = &taken.bytes[at + 12..at + 12 + word(8) as usize];
            let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
            out.push(format!("{}:{}", word(4), String::from_utf16_lossy(&units)));
            if word(0) == 0 {
                assert_eq!(at + 12 + name.len(), taken.bytes.len());
                return out;
            }
            assert_eq!(word(0) % 4, 0);
            at += word(0) as usize;
        }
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
        let left = Happened { renamed: true, ..event("a.txt", None) };
        let came = Happened { renamed: true, ..event("b.txt", Some(now(7, 5, 900, 1002))) };
        watcher.saw(&[left.clone(), came.clone()]);
        assert_eq!(read(&mut watcher), ["4:a.txt", "5:b.txt"]);
        watcher.saw(std::slice::from_ref(&left));
        assert_eq!(read(&mut watcher), ["2:a.txt"], "搬到外面去了");
        let other = Happened { name: "c.txt".encode_utf16().collect(), ..came };
        watcher.saw(std::slice::from_ref(&other));
        assert_eq!(read(&mut watcher), ["1:c.txt"], "从外面搬来的");
        // 换了文件夹的不算改名；盖掉别的文件的先说那个没了
        let mut tree = Watcher::new(ALL, true, START, 4096);
        tree.has([file("a.txt", 7), file("b.txt", 8)]);
        let deep = Happened { name: "in\\a.txt".encode_utf16().collect(), ..other.clone() };
        tree.saw(&[left.clone(), deep.clone()]);
        assert_eq!(read(&mut tree), ["2:a.txt", "1:in\\a.txt"]);
        let back = Happened { now: None, ..deep };
        let over = Happened { name: "b.txt".encode_utf16().collect(), ..other.clone() };
        tree.saw(&[back, over.clone()]);
        assert_eq!(read(&mut tree), ["2:in\\a.txt", "2:b.txt", "1:b.txt"]);
        let mut tree = Watcher::new(ALL, true, START, 4096);
        tree.has([file("a.txt", 7), file("b.txt", 8)]);
        tree.saw(&[left.clone(), over.clone(), over]);
        assert_eq!(read(&mut tree), ["2:b.txt", "4:a.txt", "5:b.txt"]);
        // 刚建不久就搬走的：建的那一件合在里面，不当成现在才来的（Window/watch_move_tree）
        let made = Happened { created: true, ..left.clone() };
        watcher.saw(std::slice::from_ref(&made));
        assert_eq!(read(&mut watcher), ["2:a.txt"]);
        // 旧名字走了，接着的是不相干的事
        let unrelated = Happened { removed: true, ..event("d.txt", None) };
        watcher.saw(&[left, unrelated]);
        assert_eq!(read(&mut watcher), ["2:a.txt", "2:d.txt"]);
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
        let left = Happened { renamed: true, ..event("cfg.tmp", None) };
        let came = Happened { renamed: true, ..event("cfg.ini", Some(now(7, 5, 900, 999))) };
        watcher.saw(&[Happened { removed: true, ..event("s2.txt", None) }, left.clone(), came.clone()]);
        assert_eq!(read(&mut watcher), Vec::<String>::new());
        // 以后真的存一次：旧的换成另一个号
        let came = Happened { now: Some(now(8, 5, 1001, 1002)), ..came };
        watcher.saw(&[Happened { created: true, ..left }, came]);
        assert_eq!(read(&mut watcher), ["2:cfg.ini", "4:cfg.tmp", "5:cfg.ini"]);
    }

    /// Window/watch_case：只改大小写的，先说旧名字没了，再说改名；文件夹、只听名字的一样，后来删掉的是新名字
    #[test]
    fn changing_only_case_says_three_things() {
        for (filter, folder) in [(ALL, false), (ALL, true), (FILE_NAME, false), (DIR_NAME, true)] {
            let mut watcher = Watcher::new(filter, true, START, 4096);
            watcher.has([(event("a1.txt", None).name, 7, folder)]);
            let left = Happened { renamed: true, folder, ..event("a1.txt", None) };
            let came = Happened { name: event("A1.TXT", None).name, now: Some(now(7, 3, 900, 1002)), ..left.clone() };
            watcher.saw(&[left, came.clone()]);
            assert_eq!(read(&mut watcher), ["2:a1.txt", "4:a1.txt", "5:A1.TXT"], "{filter:#x}");
            watcher.saw(&[Happened { removed: true, now: None, ..came }]);
            assert_eq!(read(&mut watcher), ["2:A1.TXT"], "{filter:#x}");
        }
        assert!(differ_in_case(&event("é.txt", None).name, &event("É.TXT", None).name));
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
            [(name("c"), false, false), (name("b"), true, false), (name("n"), true, true)],
            "少了的、换了号的、多出来的"
        );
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
            watcher.has([("a".encode_utf16().collect(), 7)]);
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
}
