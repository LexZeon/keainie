// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盯着一个文件夹（`NtNotifyChangeDirectoryFile`，文档「ReadDirectoryChangesW」「FILE_NOTIFY_INFORMATION」，[MS-FSA] 2.1.5.11）：
//! Mac 说「这个名字上出过这些事」（[`Happened`]，一个名字上的几件事合在一起说，次序不全），这里换成 Windows 的一条条
//! 「加了、没了、改了、改名以前、改名以后」，照程序要的种类挑，攒着等程序来拿（[`Watcher::take`]）。
//!
//! 分清「新的」和「本来就有的」：盯着的文件夹这一层，开始的时候列一遍名字（[`Watcher::has`]，只列名字，不看里面）；子文件夹里头的
//! 不去走（可能很大，还会碰到 Mac 要问用户的地方），靠建的时间在不在开始盯以后。
//!
//! 依据：上面的文档和 tools/nt-answers/w_watch.h 的题（题目名写在规则旁边）。

use std::collections::HashMap;

use crate::Status;

/// 文档「ReadDirectoryChangesW」的 dwNotifyFilter
pub const FILE_NAME: u32 = 0x1;
pub const DIR_NAME: u32 = 0x2;
pub const ATTRIBUTES: u32 = 0x4;
pub const SIZE: u32 = 0x8;
pub const LAST_WRITE: u32 = 0x10;
pub const SECURITY: u32 = 0x100;
/// 文档「ZwNotifyChangeDirectoryFile」的 CompletionFilter 一共这几位（FILE_NOTIFY_VALID_MASK）
pub const VALID: u32 = 0xFFF;
/// 记着的名字最多这么多个，再多就从头记
const MOST_KNOWN: usize = 50_000;
/// 开始的时候最多记这一层的这么多个名字，再多当没列过
pub const MOST_LISTED: usize = 20_000;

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
    looked: Option<Now>,
}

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
    /// 没人来拿时最多攒多少字节（头一回给的地方多大），超过就只记「变得太多」
    most: usize,
    known: HashMap<Vec<u16>, Known>,
    /// 这一层开始的时候有什么都在 `known` 里：不在的就是新来的
    listed: bool,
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
            most,
            known: HashMap::new(),
            listed: false,
            changes: Vec::new(),
            bytes: 0,
            lost: false,
        }
    }

    /// 开始的时候这一层有什么：名字和号
    pub fn has(&mut self, names: impl IntoIterator<Item = (Vec<u16>, u64)>) {
        self.known.extend(names.into_iter().map(|(name, id)| (name, Known { id, looked: None })));
        self.listed = true;
    }

    /// 见过这个名字没有
    pub fn knows(&self, name: &[u16]) -> bool {
        self.known.contains_key(name)
    }

    /// 这个名字开始的时候有没有：列过的那一层照列的，别的说不准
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
                    if self.names(one.folder) {
                        // 盖掉了原来叫这个名字的（Window/watch_replace）
                        if before.is_some_and(|before| one.now.is_some_and(|now| now.id != before.id)) {
                            self.push(Action::Removed, &one.name);
                        }
                        self.push(Action::RenamedOld, &left.name);
                        self.push(Action::RenamedNew, &one.name);
                    }
                    self.remember(one);
                    continue;
                }
                self.gone(left, was);
            }
            match one.now {
                None if one.renamed && !one.removed => leaving = Some((one, before)),
                None => self.gone(one, before),
                Some(now) => {
                    self.here(one, now, before);
                    self.remember(one);
                }
            }
        }
        if let Some((left, was)) = leaving {
            self.gone(left, was);
        }
    }

    fn remember(&mut self, one: &Happened) {
        if let Some(now) = one.now {
            if self.known.len() >= MOST_KNOWN {
                self.known.clear();
                self.listed = false;
            }
            self.known.insert(one.name.clone(), Known { id: now.id, looked: Some(now) });
        }
    }

    /// 现在不在的：没了；开始盯以后才建又没了的，两样都说
    fn gone(&mut self, one: &Happened, before: Option<Known>) {
        if !self.names(one.folder) {
            return;
        }
        // 改名走的不说来过：Mac 把以前建它的那一件也合在里面（Window/watch_move_tree）
        if one.created && !one.renamed && before.is_none() {
            self.push(Action::Added, &one.name);
        }
        self.push(Action::Removed, &one.name);
    }

    /// 现在在的：新来的、换成了另一个、还是原来那个改过
    fn here(&mut self, one: &Happened, now: Now, before: Option<Known>) {
        let contents = self.filter & (SIZE | LAST_WRITE) != 0;
        let description = self.filter & (ATTRIBUTES | SECURITY) != 0;
        let was_here = match before {
            Some(before) => before.id == now.id,
            None => !self.surely_new(&one.name) && !one.renamed && now.created < self.since,
        };
        if was_here {
            let (written, described) = match before.and_then(|before| before.looked) {
                Some(was) => {
                    let described = one.described && was.changed != now.changed;
                    ((was.size, was.written) != (now.size, now.written), described || was.mode != now.mode)
                }
                // 没看过以前的样子：信 Mac 说的，开始盯以前的事说晚了的不算
                None if now.changed < self.since => (false, false),
                None => (one.written, one.described),
            };
            if contents && written || description && described {
                self.push(Action::Modified, &one.name);
            }
            return;
        }
        let names = self.names(one.folder);
        if names {
            if before.is_some() {
                self.push(Action::Removed, &one.name);
            }
            self.push(Action::Added, &one.name);
        }
        // 搬来的只说来了（Window/watch_move_in），写过东西的再说一声改了（Window/watch_create_full）。
        // 不听名字的，属性改过也说：Mac 把刚才的改名和这回的改属性合成一件说（Window/watch_attributes_tree）
        let written = contents && one.written && !one.folder && now.size > 0;
        if written || !names && description && one.described {
            self.push(Action::Modified, &one.name);
        }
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
        Now { id, size, written: changed, created, changed, mode: 0o644 }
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
        tree.has([("a.txt".encode_utf16().collect(), 7), ("b.txt".encode_utf16().collect(), 8)]);
        let deep = Happened { name: "in\\a.txt".encode_utf16().collect(), ..other.clone() };
        tree.saw(&[left.clone(), deep.clone()]);
        assert_eq!(read(&mut tree), ["2:a.txt", "1:in\\a.txt"]);
        let back = Happened { now: None, ..deep };
        let over = Happened { name: "b.txt".encode_utf16().collect(), ..other.clone() };
        tree.saw(&[back, over.clone()]);
        assert_eq!(read(&mut tree), ["2:in\\a.txt", "2:b.txt", "1:b.txt"]);
        let mut tree = Watcher::new(ALL, true, START, 4096);
        tree.has([("a.txt".encode_utf16().collect(), 7), ("b.txt".encode_utf16().collect(), 8)]);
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
        watcher.has([("old".encode_utf16().collect(), 7)]);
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
        watcher.saw(&[Happened { created: true, removed: true, ..event("short", None) }]);
        assert_eq!(read(&mut watcher), ["1:short", "2:short"], "没见过的，建了又删");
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
