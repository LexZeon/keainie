// SPDX-License-Identifier: LGPL-2.1-or-later
//! 注册表（ADR 0198）：键和值。每个进程一棵树放在内存里，几个进程共用、存盘靠一本流水账（[`ledger`]，ADR 0318）；
//! 读 Wine 前缀里的 `.reg` 以后再做。
//! 一开始有 `\REGISTRY\MACHINE\SOFTWARE`、`\REGISTRY\MACHINE\SYSTEM`、`\REGISTRY\USER\<这个用户的 SID>\SOFTWARE`
//! （查整条路径时照这样写，NtQueryKey/name：Windows Server 2025 答 `\SOFTWARE\KeainieAnswers`，2022 答 `\Software\…`，底座照新的）：
//! Wine 的 kernelbase 打开 `HKEY_CURRENT_USER` 是用 `RtlOpenCurrentUser` 新建（已有就打开）`\Registry\User\<SID>`，
//! 再相对它打开 `Software`。
//!
//! 依据：文档「ZwOpenKeyEx」「ZwCreateKey」「ZwSetValueKey」「ZwQueryValueKey」「ZwDeleteKey」
//! 「KEY_VALUE_PARTIAL_INFORMATION」「KEY_VALUE_BASIC_INFORMATION」「KEY_VALUE_FULL_INFORMATION」
//! 「Registry Key Security and Access Rights」，和 tools/nt-answers/probe.c 的 `q_registry`（题名 NtOpenKey/、NtCreateKey/、
//! NtSetValueKey/、NtQueryValueKey/）、`q_open_key_ex`（NtOpenKeyEx/）两组题，题目名写在规则旁边。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use crate::handles::{Handle, Handles, Opened};
use crate::names::{key as fold, key_unit};
use crate::registrar::REG_LINK;
use crate::{Host, Object, Status};
use ledger::Pending;
use tree::Held;
use values::Values;

pub mod ledger;
mod record;
pub mod tree;
mod values;
pub mod view;

/// 文档「Registry Key Security and Access Rights」
pub const KEY_QUERY_VALUE: u32 = 0x1;
pub const KEY_SET_VALUE: u32 = 0x2;
const KEY_CREATE_SUB_KEY: u32 = 0x4;
pub const KEY_ENUMERATE_SUB_KEYS: u32 = 0x8;
pub const KEY_NOTIFY: u32 = 0x10;
pub const DELETE: u32 = 0x1_0000;
const READ_CONTROL: u32 = 0x2_0000;
pub const KEY_READ: u32 = READ_CONTROL | KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS | KEY_NOTIFY;
pub const KEY_WRITE: u32 = READ_CONTROL | KEY_SET_VALUE | KEY_CREATE_SUB_KEY;
pub const KEY_ALL_ACCESS: u32 = 0xF_003F;
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
/// 要 64 位、32 位哪一边的两位（文档「Accessing an Alternate Registry View」）：只管 Wow6432Node 怎么走，不是句柄的权限
pub const KEY_WOW64_VIEWS: u32 = view::KEY_WOW64_64KEY | view::KEY_WOW64_32KEY;

/// 文档「ZwCreateKey」的 CreateOptions、「ZwOpenKeyEx」的 OpenOptions
pub const REG_OPTION_VOLATILE: u32 = 1;
pub const REG_OPTION_CREATE_LINK: u32 = 2;
pub const REG_OPTION_BACKUP_RESTORE: u32 = 4;
pub const REG_OPTION_OPEN_LINK: u32 = 8;
/// OBJECT_ATTRIBUTES 的标志：打开链接本身，不跟过去
pub const OBJ_OPENLINK: u32 = 0x100;
/// 文档「ZwCreateKey」的 Disposition
pub const REG_CREATED_NEW_KEY: u32 = 1;
pub const REG_OPENED_EXISTING_KEY: u32 = 2;

/// 文档「KEY_INFORMATION_CLASS」：列举子键（`NtEnumerateKey`）、查键（`NtQueryKey`）的几类
pub const KEY_BASIC_INFORMATION: u32 = 0;
pub const KEY_NODE_INFORMATION: u32 = 1;
pub const KEY_FULL_INFORMATION: u32 = 2;
pub const KEY_NAME_INFORMATION: u32 = 3;
pub const KEY_CACHED_INFORMATION: u32 = 4;
/// 第 5～8 类文档只说是系统用的（「KEY_INFORMATION_CLASS」）：标志、虚拟化、句柄标记、信任
const KEY_LAST_CLASS: u32 = 8;
const KEY_HANDLE_TAGS_INFORMATION: u32 = 7;

/// 文档「KEY_VALUE_INFORMATION_CLASS」
pub const KEY_VALUE_BASIC_INFORMATION: u32 = 0;
pub const KEY_VALUE_FULL_INFORMATION: u32 = 1;
pub const KEY_VALUE_PARTIAL_INFORMATION: u32 = 2;

const BACKSLASH: u16 = b'\\' as u16;

/// 程序要的权限换成键的权限：通用的照文档换，MAXIMUM_ALLOWED 给全部（还没有访问控制，和令牌一样，ADR 0195），
/// 要哪一边视图的两位去掉。
pub fn specific_access(access: u32) -> u32 {
    let mut specific = access & 0x00ff_ffff & !KEY_WOW64_VIEWS;
    for (generic, rights) in [
        (0x8000_0000, KEY_READ),
        (0x4000_0000, KEY_WRITE),
        (0x2000_0000, KEY_READ),
        (0x1000_0000, KEY_ALL_ACCESS),
        (MAXIMUM_ALLOWED, KEY_ALL_ACCESS),
    ] {
        if access & generic != 0 {
            specific |= rights;
        }
    }
    specific
}

/// 一把键。找子键时只锁父键（子键换成大写的名字记在父键那里，[`Child`]），不会两把锁一起拿。
#[derive(Debug)]
pub struct Key {
    /// 名字，只有改名（[`Key::rename`]）会改。单独一把锁，拿着它时不拿别的
    name: Mutex<Vec<u16>>,
    /// 自己：从种子展开子键时，子键的父键指它
    this: Weak<Key>,
    /// 类名（文档「ZwCreateKey」的 Class），建的时候给，以后不变
    class: Vec<u16>,
    state: Mutex<State>,
    /// 程序设过、建的时候给的安全描述符；没有的照在哪一半（[`crate::security`]）
    pub(crate) security: crate::security::Secured,
}

/// 父键手里的一把子键
#[derive(Debug, Clone)]
struct Child {
    /// 名字换成大写的样子（[`fold`]）
    folded: Vec<u16>,
    key: Arc<Key>,
}

/// q_regenum.h 的 full、cached：按 UTF-16 单元记最长长度，回答时换成字节。
/// 每项只占一字节。255 表示要重新量，更长的也每回照实量，不截断答案。
#[derive(Debug, Default)]
struct Longest(u8);

impl Longest {
    fn add(&mut self, units: usize) {
        self.0 = self.0.max(u8::try_from(units).unwrap_or(u8::MAX));
    }

    fn remove(&mut self, units: usize) {
        // 并列最长也等下次问时重算。空类名删多少个都不会让最大值变小。
        if units != 0 && units == usize::from(self.0) {
            self.0 = u8::MAX;
        }
    }

    fn bytes(&mut self, lengths: impl Iterator<Item = usize>) -> usize {
        if self.0 != u8::MAX {
            return usize::from(self.0) * 2;
        }
        let units = lengths.max().unwrap_or(0);
        self.0 = u8::try_from(units).unwrap_or(u8::MAX);
        units * 2
    }
}

#[derive(Debug)]
struct State {
    parent: Weak<Key>,
    /// 按 [`Child::folded`] 排好（列子键的次序，NtEnumerateKey 照它；找子键用二分，ADR 0262）
    children: Vec<Child>,
    longest_name: Longest,
    longest_class: Longest,
    values: Values,
    /// 存盘时只存不是易失的（文档「ZwCreateKey」的 REG_OPTION_VOLATILE）；查键第 5 类也写它（ADR 0200）
    volatile: bool,
    link: bool,
    deleted: bool,
    /// 最后写的时间（文档「KEY_BASIC_INFORMATION」的 LastWriteTime，从 1601 年起的 100 纳秒数）。
    /// 接上种子和改动树时就要填好，列名时不展开这把键。
    written: u64,
    /// 谁在等它变（NtNotifyChangeKey）
    watches: Vec<Watch>,
    /// 种子里对应的那把键，还没展开（ADR 0262，[`lock`]）
    seed: Option<Seed>,
    /// 程序动过它自己、动过它下面的（[`ledger`]）：摆改动树（[`tree`]）时只看这些
    touched: bool,
    /// ADR 0318 第 4 条：只有删除时，换种子不应为它补一条已经不存在的路径。
    required: bool,
    below: bool,
    /// 和种子里同名的不是一把（改名来的、删后重建的，[`tree`]）：下面的不能和那把的比
    moved: bool,
    /// ADR 0318 第 4 条：展开种子后仍要知道它原来占着这个名字。
    from_seed: bool,
    /// ADR 0318 第 4、7 条：只有少数键需要记哪些名字不能再按默认项填。
    overrides: Option<Box<Overrides>>,
}

#[derive(Debug, Default)]
struct Overrides {
    /// regshare.c 的 back：删掉或移走种子里的子键，后来同名重建的是另一把。
    /// 只在动过的父键上分配，临时建了又删的名字不用一直存。
    removed: std::collections::BTreeSet<Vec<u16>>,
    /// ADR 0318 第 4、7 条：压短时先去掉这些默认值，再按写入次序摆程序的值。
    /// 迟填的键还包括填以前程序已经接手的名字。
    unset: std::collections::BTreeSet<Vec<u16>>,
    /// 只有删除记录的缺席分支。与 children 分开，不参加打开、枚举、计数和监看。
    absent: std::collections::BTreeMap<Vec<u16>, Arc<Key>>,
    /// ADR 0318 第 4、5 条：回放旧账的新建或改名占名时，另放新版种子里同名的常驻键。
    covered: std::collections::BTreeMap<Vec<u16>, Arc<Key>>,
    deferred: bool,
}

/// 等什么变（文档「RegNotifyChangeKeyValue」的 dwNotifyFilter）
pub const REG_NOTIFY_CHANGE_NAME: u32 = 0x1;
pub const REG_NOTIFY_CHANGE_ATTRIBUTES: u32 = 0x2;
pub const REG_NOTIFY_CHANGE_LAST_SET: u32 = 0x4;
pub const REG_NOTIFY_CHANGE_SECURITY: u32 = 0x8;
/// 这条线程结束了也接着等（Windows 8 起）
pub const REG_NOTIFY_THREAD_AGNOSTIC: u32 = 0x1000_0000;
/// 一串链接最多跟几个（真 Windows 2025：reglink.c 的 chain，跟到第 63 个，再多一个答 C0000034）
const MOST_LINKS: u32 = 63;
const NOTIFY_FILTERS: u32 =
    REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_ATTRIBUTES | REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_SECURITY;

/// 从一次打开（[`OpenKey`]）监看这把键（文档「RegNotifyChangeKeyValue」）。等什么、下面的算不算照这次打开头一回要的，后来再要的改不了；
/// 每回等响一次就没了，没人等着时变的记着，下一回一要就响（真 Windows 的 Window/notify_name、notify_value、notify_tree、notify_close）
#[derive(Debug)]
struct Watch {
    /// 从哪一次打开等的（[`OpenKey::id`]）
    open: u64,
    filter: u32,
    /// 下面的键变了也算
    tree: bool,
    waiting: Vec<Waiting>,
    /// 没人等着时变过
    changed: bool,
}

/// 文档「ZwNotifyChangeKey」：宿主写状态块、排 APC，用户函数由登记的线程自己跑。
#[derive(Clone)]
pub struct NotifyApc(pub Arc<dyn Fn(crate::Status) + Send + Sync>);

impl std::fmt::Debug for NotifyApc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NotifyApc")
    }
}

/// 登记了、还等着的一份
#[derive(Clone, Debug)]
struct Waiting {
    /// 登记它的线程（线程号），那条线程结束了这一份也响；跟线程没关系的是 None
    owner: Option<u64>,
    event: Arc<crate::Event>,
    apc: Option<NotifyApc>,
    /// 两把键一起等的那种（[`OpenKey::watch_both`]）：哪边先响过了，另一边的就不算在等了
    rung: Option<Arc<AtomicBool>>,
}

impl Waiting {
    fn finish(&self, status: Status) {
        if let Some(apc) = &self.apc {
            (apc.0)(status);
        }
        self.event.set();
    }

    fn is_over(&self) -> bool {
        self.rung.as_ref().is_some_and(|rung| rung.load(Ordering::Acquire))
    }
}

impl Watch {
    /// 变了：等着的拿出来（放开锁再触发），没人等着就记下
    fn fire(&mut self) -> Vec<Waiting> {
        self.waiting.retain(|one| !one.is_over());
        self.changed = self.waiting.is_empty();
        std::mem::take(&mut self.waiting)
    }
}

impl State {
    /// regshare.c 的 passing：账上记的是当时确实新建的易失键。换种子后不能把
    /// 临时写入落在同名常驻键上。只在回放时让出名字，不记删除，不展开整棵子树。
    fn cover_seed(&mut self, at: usize) -> bool {
        {
            let old = raw_lock(&self.children[at].key);
            let seeded = old.from_seed || old.seed.as_ref().is_some_and(|s| s.base.is_some());
            if !seeded || old.volatile || old.moved {
                return false;
            }
        }
        let old = self.detach_child(at);
        self.overrides.get_or_insert_default().covered.insert(old.folded, old.key);
        true
    }

    /// regshare.c 的 made、rename：旧账上确实新建了键或改到了空名。
    /// 普通键只借未改过的种子键。reglink.c 的 other_value：链接不能和普通键合并。
    /// 即使以前在缺席路径记过删除，新建链接也要像易失键一样单独放，改走才归还。
    fn borrow_name(&mut self, at: usize, link: bool) -> bool {
        if !link {
            let old = lock(&self.children[at].key);
            if !old.from_seed || old.touched || old.below || old.deleted {
                return false;
            }
        }
        self.cover_seed(at)
    }

    /// ADR 0318 第 4、5 条：易失键用完就丢，不能把原来留给下版种子的删除一起带走。
    fn take_absent(&mut self, folded: &[u16], volatile: bool) -> Option<Arc<Key>> {
        if volatile {
            return None;
        }
        self.overrides.as_mut()?.absent.remove(folded)
    }

    /// ADR 0200、0318：建键、改名、展开种子和改动树都在父键锁下更新这两项。
    /// names::key 逐个 UTF-16 单元换大写，长度不变。类名建好就不变，不用锁子键。
    fn insert_child(&mut self, at: usize, child: Child) {
        self.longest_name.add(child.folded.len());
        self.longest_class.add(child.key.class.len());
        self.children.insert(at, child);
    }

    fn detach_child(&mut self, at: usize) -> Child {
        let child = self.children.remove(at);
        self.longest_name.remove(child.folded.len());
        self.longest_class.remove(child.key.class.len());
        child
    }

    /// regshare.c 的 rename、gone：临时键改名或删掉了，下一笔就得能找到原来的键。
    fn remove_child(&mut self, at: usize, remember: bool) -> Arc<Key> {
        let child = self.detach_child(at);
        if remember {
            self.overrides.get_or_insert_default().removed.insert(child.folded);
        } else if let Some(key) = self.overrides.as_mut().and_then(|o| o.covered.remove(&child.folded)) {
            self.insert_child(at, Child { folded: child.folded, key });
        }
        child.key
    }

    fn max_child_name_bytes(&mut self) -> usize {
        self.longest_name.bytes(self.children.iter().map(|c| c.folded.len()))
    }

    fn max_child_class_bytes(&mut self) -> usize {
        self.longest_class.bytes(self.children.iter().map(|c| c.key.class.len()))
    }

    /// NtOpenKey/other_case、ADR 0262：按建键时的大写顺序二分。常见的短名（包括 CLSID）就地放在栈上，
    /// 超过 64 个 UTF-16 单元才分配。ASCII 以外仍按 names::key 一次换一个单元。
    fn find_child(&self, name: &[u16]) -> Option<Arc<Key>> {
        if self.children.is_empty() {
            return None;
        }
        let mut short = [0; 64];
        let long;
        let folded = if let Some(buf) = short.get_mut(..name.len()) {
            for (out, unit) in buf.iter_mut().zip(name) {
                *out = upper(*unit);
            }
            &*buf
        } else {
            long = name.iter().copied().map(upper).collect::<Vec<_>>();
            &long[..]
        };
        let at = self.children.binary_search_by(|child| child.folded.as_slice().cmp(folded)).ok()?;
        Some(Arc::clone(&self.children[at].key))
    }

    /// reglink.c 的 through、make_through、other_value，ADR 0318 第 4 条。
    /// 账上是解完链接的路径。能有子键、普通值的那一层，当初一定是普通键。
    /// 先撤下新种子给的链接，再放回旧值（普通键也能有同名的值，见 on_plain）。
    fn restore_plain(&mut self) {
        if self.link && self.from_seed {
            self.link = false;
            let name = wide(view::LINK_VALUE);
            if let Some(at) = self.values.find(&name) {
                if !self.values[at].recorded {
                    self.values.remove(at);
                }
            }
        }
    }

    fn target(&self) -> Result<Option<Vec<u16>>, Status> {
        if !self.link {
            return Ok(None);
        }
        let value = self.values.iter().find(|value| same_name(&value.name, &wide(view::LINK_VALUE)));
        let value = value.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        let path: Vec<u16> = value.data.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
        if path.first() == Some(&BACKSLASH) {
            Ok(Some(path))
        } else {
            Err(Status::OBJECT_NAME_INVALID)
        }
    }

    /// regshare.c 的 hears_unvalue、spell_again：同名重写也要先删。
    /// 程序自己新建的键没有默认值，临时写了又删的名字不必一直跟着它。
    fn remember_unset(&mut self, name: &[u16]) {
        if self.from_seed || self.overrides.as_ref().is_some_and(|o| o.deferred) {
            self.overrides.get_or_insert_default().unset.insert(fold(name));
        }
    }
}

/// wowmark.c 的 system_none_none、made_system_low_next：查到的全名用编号。
/// ADR 0318 的种子、流水账和改动树一直用 CurrentControlSet，账上若另有编号键，不能把两把合在一起。
const SYSTEM: &str = r"\REGISTRY\MACHINE\SYSTEM";
const CURRENT: &str = "CurrentControlSet";
const NUMBERED: &str = "ControlSet001";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lookup {
    Follow,
    OpenLink,
    /// 回放旧账，按盘上的名字找，末段也不跟链接。
    Stored,
}

impl Lookup {
    fn for_call(attributes: u32, options: u32) -> Self {
        if attributes & OBJ_OPENLINK != 0 || options & REG_OPTION_CREATE_LINK != 0 {
            Self::OpenLink
        } else {
            Self::Follow
        }
    }
}

/// 往下一段走到哪（[`Key::step`]）
enum Step {
    To(Arc<Key>),
    Link(Vec<u16>),
    Nothing,
}

/// 还没展开的一把键
struct Seed {
    /// 种子（[`crate::seed`]）里的：整串字节和它在里面的位置。程序自己建的没有
    base: Option<(Held, usize)>,
    /// 程序改过的（[`tree`]），盖在种子上面
    over: Option<tree::Over>,
    /// 什么时候建的：展开出来的键都说是那时写的，几个进程答的一样
    time: u64,
}

impl std::fmt::Debug for Seed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Seed({:?}, {:?}, {})", self.base.as_ref().map(|(_, at)| at), self.over, self.time)
    }
}

#[derive(Debug)]
struct Value {
    name: Vec<u16>,
    /// ADR 0318 第 4 条：账上写过的值，即使换运行时后与种子相同，压短也得留下。
    recorded: bool,
    kind: u32,
    data: Vec<u8>,
}

impl Value {
    fn answer(&self, class: u32, limit: usize) -> ValueAnswer {
        value_answer(&self.name, self.kind, &self.data, class, limit)
    }
}

/// NtQueryValueKey 和 NtEnumerateValueKey（ADR 0198、0200）的三种摆法，开头都是序号 0 和类型。
/// /basic 只带名字，/partial 只带数据。/full_name_of_3 的数据从第 32 字节起，中间补零到 8 的倍数。
/// 只给答案分配一次，直接在里面写小端的名字。
fn value_answer(name: &[u16], kind: u32, data: &[u8], class: u32, limit: usize) -> ValueAnswer {
    // NtQueryValueKey/too_small、/header_only 和 NtEnumerateValueKey/full_header_only：
    // 即使只问长度，也要报完整大小。锁内一次算好，只复制这回能交出去的部分。
    let name_len = name.len() * 2;
    let data_len = data.len();
    let (fixed, need) = match class {
        KEY_VALUE_BASIC_INFORMATION => (12, 12 + name_len),
        KEY_VALUE_FULL_INFORMATION => (20, (20 + name_len).next_multiple_of(8) + data_len),
        _ => (12, 12 + data_len),
    };
    let (size, _) = fitting(limit, fixed, need);
    if size == 0 {
        return ValueAnswer { bytes: Vec::new(), fixed, need };
    }
    let mut out = Vec::with_capacity(size);
    let mut put = |n: usize| out.extend_from_slice(&(n as u32).to_le_bytes());
    put(0);
    put(kind as usize);
    match class {
        KEY_VALUE_BASIC_INFORMATION => put(name_len),
        KEY_VALUE_FULL_INFORMATION => {
            put(need - data_len);
            put(data_len);
            put(name_len);
        }
        _ => put(data_len),
    }
    if size == need {
        if class != KEY_VALUE_PARTIAL_INFORMATION {
            append_name(&mut out, name);
        }
        if class != KEY_VALUE_BASIC_INFORMATION {
            out.resize(need - data_len, 0);
            out.extend_from_slice(data);
        }
    }
    ValueAnswer { bytes: out, fixed, need }
}

/// 没有类名时「类名在哪」写的数
const NO_CLASS: usize = 0xffff_ffff;

/// 字变成小端的字节
#[cfg(test)]
fn bytes(text: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 2);
    append_name(&mut out, text);
    out
}

fn append_name(out: &mut Vec<u8>, text: &[u16]) {
    let start = out.len();
    out.resize(start + text.len() * 2, 0);
    write_units(&mut out[start..], text);
}

fn write_units(out: &mut [u8], text: &[u16]) {
    out.as_chunks_mut::<2>().0.iter_mut().zip(text).for_each(|(to, unit)| *to = unit.to_le_bytes());
}

/// 现在，从 1601 年起的 100 纳秒数
fn now() -> u64 {
    crate::info::system_time(std::time::SystemTime::now())
}

/// 查键要什么权限（ADR 0200）：第 3 类（名字）、第 7 类不要（NtQueryKey/set_access_only_name、/set_access_only_other_classes）；
/// 别的要 KEY_QUERY_VALUE（/set_access_only_basic、/enumerate_access_only 答 C0000022）。
pub fn query_key_access(class: u32) -> u32 {
    if class == KEY_NAME_INFORMATION || class == KEY_HANDLE_TAGS_INFORMATION {
        0
    } else {
        KEY_QUERY_VALUE
    }
}

/// ADR 0198、0200：查键、查值和列举都用同一条规则决定能交几个字节。
fn fitting(capacity: usize, fixed: usize, need: usize) -> (usize, Status) {
    if capacity < fixed {
        (0, Status::BUFFER_TOO_SMALL)
    } else if capacity < need {
        (fixed, Status::BUFFER_OVERFLOW)
    } else {
        (need, Status::SUCCESS)
    }
}

/// 注册表的答案。只问长度时 bytes 可以是空的，need 始终是完整长度。
#[derive(Debug, PartialEq, Eq)]
pub struct ValueAnswer {
    pub bytes: Vec<u8>,
    pub fixed: usize,
    pub need: usize,
}

impl ValueAnswer {
    fn complete(bytes: Vec<u8>, fixed: usize) -> Self {
        Self { need: bytes.len(), bytes, fixed }
    }

    pub fn for_buffer(&self, capacity: usize) -> (&[u8], Status) {
        let (size, status) = fitting(capacity.min(self.bytes.len()), self.fixed, self.need);
        (&self.bytes[..size], status)
    }
}

// 持锁时只查表、改表（和 names.rs 一样），上一个持锁的线程崩了，表也是完整的
/// 锁住一把键。它还连着没展开的种子，就先把这一层展开（ADR 0262）：种子里的值原来没有的加上，种子里的子键原来没有的
/// 建出来、连着种子里自己那一层；原来就有的子键接上种子里的那一层。这样用到哪把键才展开哪把，没碰的不花时间
fn lock(key: &Key) -> MutexGuard<'_, State> {
    let mut state = raw_lock(key);
    if let Some(seed) = state.seed.take() {
        grow(key, &mut state, &seed);
    }
    state
}

fn raw_lock(key: &Key) -> MutexGuard<'_, State> {
    key.state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn grow(key: &Key, state: &mut State, seed: &Seed) {
    if let Some((bytes, at)) = &seed.base {
        grow_base(key, state, bytes, *at, seed.time);
    }
    if let Some(over) = &seed.over {
        tree::lay(key, state, over);
    }
}

fn grow_base(key: &Key, state: &mut State, held: &Held, at: usize, time: u64) {
    let seed = (**held).as_ref();
    // 坏的种子读不出来：当它没有
    let Some(node) = crate::seed::read(seed, at) else { return };
    state.from_seed = true;
    // 种子里没有单记哪把是链接：有目标那个值的就是（程序写进普通键里的同名值不进种子，只有登记时的进）
    state.link |=
        node.values.iter().any(|(name, kind, _)| *kind == REG_LINK && same_name(name, &wide(view::LINK_VALUE)));
    for (name, kind, data) in node.values {
        if state.values.find(&name).is_none() {
            state.values.push(Value { name, recorded: false, kind, data: data.to_vec() });
        }
    }
    for at in node.children {
        let Some(name) = crate::seed::name(seed, at) else { continue };
        let child_seed = Seed { base: Some((Arc::clone(held), at)), over: None, time };
        let folded = fold(&name);
        match state.children.binary_search_by(|c| c.folded.cmp(&folded)) {
            Ok(found) => {
                let mut child = raw_lock(&state.children[found].key);
                if child.seed.is_none() && !child.deleted {
                    (child.written, child.seed) = (time, Some(child_seed));
                }
            }
            Err(at) => {
                let child = Key::new(&name, &[], key.this.clone(), false, false);
                let mut new = raw_lock(&child);
                (new.written, new.seed) = (time, Some(child_seed));
                drop(new);
                state.insert_child(at, Child { folded, key: child });
            }
        }
    }
}

/// NtOpenKey/other_case、regshare.c 的 spell_other：键名和值名都按 names::key 逐单元换大写。
fn upper(unit: u16) -> u16 {
    if unit < 128 {
        u16::from((unit as u8).to_ascii_uppercase())
    } else {
        key_unit(unit)
    }
}

/// NtOpenKey/other_case、regshare.c 的 spell_other：比名字不分大小写。
/// 两边都是 ASCII 才能按字节比。只要一边不是，就照 names::key 逐单元换大写。
fn same_name(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(&x, &y)| {
            x == y
                || if x < 128 && y < 128 {
                    (x as u8).eq_ignore_ascii_case(&(y as u8))
                } else {
                    key_unit(x) == key_unit(y)
                }
        })
}

/// 拿锁时只取下登记。写程序的状态块、排调用、响事件都在放锁以后。
fn fire(key: &Key, which: impl Fn(&Watch) -> bool) -> Option<Arc<Key>> {
    let mut me = lock(key);
    let parent = me.parent.upgrade();
    let waiting: Vec<_> = me.watches.iter_mut().filter(|watch| which(watch)).flat_map(Watch::fire).collect();
    drop(me);
    ring(&waiting, Status::SUCCESS);
    parent
}

fn ring(waiting: &[Waiting], status: Status) {
    for one in waiting {
        if one.rung.as_ref().is_some_and(|rung| rung.swap(true, Ordering::AcqRel)) {
            continue;
        }
        if one.apc.is_none() || !ledger::defer(one, status) {
            one.finish(status);
        }
    }
}

/// 打开一次键得到的：句柄指着它，复制出来的句柄指着同一个，另打开一次是另一个（真 Windows 2025 的 CompareObjectHandles
/// 这么说，NtQueryObject 的句柄个数也是，tools/ask-windows 问的）。监看记在它身上，不记句柄的数：数会重用，低两位程序拿去
/// 做记号（NtClose/low_bits）。最后一个句柄关了它就没了，还等着的响（Window/notify_close、notify_duplicate）；
/// 复制出来的还开着就接着等，条件、记着的变化几个句柄共用（也问过）
#[derive(Debug)]
pub struct OpenKey {
    key: Arc<Key>,
    /// 第几次打开，不会重
    id: u64,
    /// wowmark.c：同一把键的几次打开可以各看一边。这两位不算进句柄的权限。
    view: u32,
    tags: u32,
    /// 和它一起等着的另一把键（[`OpenKey::watch_both`]），跟着它关
    beside: Mutex<Vec<Arc<OpenKey>>>,
    /// dupkey.c：跨进程复制时，最后一份关闭才让上游结束这次打开。
    upstream: Option<Arc<dyn std::fmt::Debug + Send + Sync>>,
}

impl OpenKey {
    pub fn new(key: Arc<Key>, access: u32) -> OpenKey {
        OpenKey::below(key, access, false)
    }

    /// 从另一次打开往下开的：`high` 是那一次看着 64 位那边（[`OpenKey::is_high`]）
    pub fn below(key: Arc<Key>, access: u32, high: bool) -> OpenKey {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let view = match access & KEY_WOW64_VIEWS {
            0 if high && view::stays_high(&key.path()) => view::KEY_WOW64_64KEY,
            flags => flags,
        };
        OpenKey {
            key,
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            view,
            tags: view & view::KEY_WOW64_64KEY,
            beside: Default::default(),
            upstream: None,
        }
    }

    /// wowmark.c：即使得到同一把键，带的标志、从哪里往下开也会影响第 7 类。
    pub fn marked(mut self, origin: view::Origin, wow: bool, create: bool) -> Self {
        if origin.has_low_parent() && self.view == 0 && !create && origin.goes_low(&self.key.path()) {
            self.view = view::KEY_WOW64_32KEY;
        }
        if wow || self.view != 0 || origin.has_low_parent() {
            self.tags = origin.tags(&self.key.path(), self.view, wow, create);
        }
        self
    }

    /// DuplicateHandle 指向原来那次打开。接收方可能是另一种位数，不能重新按名字算。
    pub fn from_copy(key: Arc<Key>, view: u32, tags: u32) -> Result<Self, Status> {
        if tags & !view::HANDLE_TAGS != 0 || view & !KEY_WOW64_VIEWS != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut open = Self::new(key, view);
        open.tags = tags;
        Ok(open)
    }

    pub fn tags(&self) -> u32 {
        self.tags
    }

    pub fn with_upstream(mut self, hold: impl std::fmt::Debug + Send + Sync + 'static) -> Self {
        self.upstream = Some(Arc::new(hold));
        self
    }

    pub fn is_high(&self) -> bool {
        self.view & view::KEY_WOW64_64KEY != 0
    }

    /// 文档「DuplicateHandle」和 wowmark.c：副本沿用这次打开的视图。共用键的路径和权限都分不出选了哪边。
    pub fn view_flags(&self) -> u32 {
        self.view
    }

    /// wowmark.c 的 root_low_none、classes_low_none、own_classes_low_none：
    /// 父键两边共用时，往下找仍按选过的 32 位视图走。子键另选了视图就听子键的（*_low_high）。
    pub fn defaults_to_low(&self, access: u32) -> bool {
        self.view == view::KEY_WOW64_32KEY && access & KEY_WOW64_VIEWS == 0
    }

    /// 32 位程序往这里写 `kind` 这种的 `data`：开头是程序文件夹这些的，换成 32 位那边的（[`view::reword`]）
    pub fn reworded(&self, kind: u32, data: &[u8]) -> Option<Vec<u8>> {
        if self.is_high() || !matches!(kind, crate::registrar::REG_SZ | crate::registrar::REG_EXPAND_SZ) {
            return None;
        }
        let text: Vec<u16> = data.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
        let text = view::reword(&self.key.path(), &text)?;
        Some(text.into_iter().flat_map(u16::to_le_bytes).collect())
    }

    pub fn key(&self) -> &Arc<Key> {
        &self.key
    }

    /// wowmark.c 的 tags_*：第 7 类问的是这次打开，复制的句柄也一样。
    pub fn query_key(&self, class: u32) -> Result<ValueAnswer, Status> {
        self.query_key_for_buffer(class, usize::MAX)
    }

    /// ADR 0200：只准备缓冲区放得下的部分。
    pub fn query_key_for_buffer(&self, class: u32, capacity: usize) -> Result<ValueAnswer, Status> {
        let mut answer = self.key.query_key_for_buffer(class, capacity)?;
        if class == KEY_HANDLE_TAGS_INFORMATION {
            answer.bytes.clear();
            answer.bytes.extend_from_slice(&self.tags.to_le_bytes());
        }
        Ok(answer)
    }

    /// 等这把键变（`NtNotifyChangeKey`，[`Watch`]）：`filter` 是等什么，`tree` 是下面的键也算，变了就触发 `event`。
    /// `owner` 是登记的线程，它结束时叫 [`Key::abandoned`]；跟线程没关系的给 None。
    /// 事件先复原：手动重置的反复拿来等，不会一登记就响（Window/notify_manual）。同一条线程拿同一个事件反复登记的只留一份，
    /// 不然一直不变就一直涨；别的线程登记的各算各的。真 Windows 一份份触发（登记两回，两条线程等同一个自动重置的事件都醒）；
    /// 底座的事件连着触发两下只醒一条，少记一份看不出差别。
    /// 有不认识的位：C000000D；一样也没等的收下（Window/notify_bad）。键删了：C000017C（没问过）
    pub fn watch(&self, owner: Option<u64>, filter: u32, tree: bool, event: Arc<crate::Event>) -> Result<(), Status> {
        self.notify(None, owner, filter, tree, event, None)
    }

    /// 等这把键，也等 `other`，哪边先变都响，两边合起来只响一次（文档「NtNotifyChangeMultipleKeys」）。没人等着时变的，
    /// 这把键的记着，`other` 的不记：它每回都是另开的（hkcr.c 的 watch_again_*、watch_between_*：合并的 HKEY_CLASSES_ROOT
    /// 就是这样听两边的）。这把键关了，`other` 跟着关
    pub fn watch_both(
        &self,
        other: Arc<OpenKey>,
        owner: Option<u64>,
        filter: u32,
        tree: bool,
        event: Arc<crate::Event>,
    ) -> Result<(), Status> {
        self.notify(Some(other), owner, filter, tree, event, None)
    }

    /// 文档「NtNotifyChangeMultipleKeys」：两边共用一份完成通知，先响的一方排调用。
    pub fn notify(
        &self,
        other: Option<Arc<OpenKey>>,
        owner: Option<u64>,
        filter: u32,
        tree: bool,
        event: Arc<crate::Event>,
        apc: Option<NotifyApc>,
    ) -> Result<(), Status> {
        let rung = other.as_ref().map(|_| Arc::new(AtomicBool::new(false)));
        let waiting = Waiting { owner, event, apc, rung };
        self.wait_for(filter, tree, waiting.clone(), true)?;
        let Some(other) = other else { return Ok(()) };
        // 这时这把键可能已经响了，事件不能再复原
        if let Err(status) = other.wait_for(filter, tree, waiting.clone(), false) {
            if waiting.rung.as_ref().is_some_and(|flag| !flag.swap(true, Ordering::AcqRel)) {
                return Err(status);
            }
            return Ok(());
        }
        let mut beside = self.beside.lock().unwrap_or_else(PoisonError::into_inner);
        // 响过了的不用再开着；关它要锁它的键，放开这把锁再关
        let over: Vec<_> = beside.extract_if(.., |open| !open.is_waiting()).collect();
        beside.push(other);
        drop(beside);
        drop(over);
        Ok(())
    }

    /// 有没有从这次打开登记了、还等着的
    fn is_waiting(&self) -> bool {
        let me = raw_lock(&self.key);
        me.watches.iter().any(|watch| watch.open == self.id && watch.waiting.iter().any(|one| !one.is_over()))
    }

    fn wait_for(&self, filter: u32, tree: bool, waiting: Waiting, reset: bool) -> Result<(), Status> {
        let filter = filter & !REG_NOTIFY_THREAD_AGNOSTIC;
        if filter & !NOTIFY_FILTERS != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let now = {
            let mut me = lock(&self.key);
            if me.deleted {
                return Err(Status::KEY_DELETED);
            }
            let at = me.watches.iter().position(|watch| watch.open == self.id).unwrap_or_else(|| {
                me.watches.push(Watch { open: self.id, filter, tree, waiting: Vec::new(), changed: false });
                me.watches.len() - 1
            });
            let watch = &mut me.watches[at];
            if reset {
                waiting.event.reset();
            }
            // 同一份再登记一回：两把一起等的换成新的这份，原来那份的另一边不再算数
            watch.waiting.retain(|one| {
                let again = one.apc.is_none()
                    && waiting.apc.is_none()
                    && one.owner == waiting.owner
                    && Arc::ptr_eq(&one.event, &waiting.event);
                if let Some(old) = one.rung.as_ref().filter(|_| again) {
                    old.store(true, Ordering::Release);
                }
                !again && !one.is_over()
            });
            watch.waiting.push(waiting);
            if watch.changed {
                watch.fire()
            } else {
                Vec::new()
            }
        };
        ring(&now, Status::SUCCESS);
        Ok(())
    }
}

/// 最后一个句柄关了（正用着它的调用也做完了）：从它等着的都响，不再监看
impl Drop for OpenKey {
    fn drop(&mut self) {
        // 不碰种子：没用到的键不为了关它展开
        let gone: Vec<Watch> = raw_lock(&self.key).watches.extract_if(.., |watch| watch.open == self.id).collect();
        gone.iter().for_each(|watch| ring(&watch.waiting, Status::NOTIFY_CLEANUP));
    }
}

impl Key {
    fn new(name: &[u16], class: &[u16], parent: Weak<Key>, volatile: bool, link: bool) -> Arc<Key> {
        let state = State {
            parent,
            children: Vec::new(),
            longest_name: Longest::default(),
            longest_class: Longest::default(),
            values: Values::Plain(Vec::new()),
            volatile,
            link,
            deleted: false,
            written: now(),
            watches: Vec::new(),
            seed: None,
            touched: false,
            required: false,
            below: false,
            moved: false,
            from_seed: false,
            overrides: None,
        };
        Arc::new_cyclic(|this| Key {
            name: Mutex::new(name.to_vec()),
            this: this.clone(),
            class: class.to_vec(),
            state: Mutex::new(state),
            security: Default::default(),
        })
    }

    fn name(&self) -> Vec<u16> {
        self.name.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// `NtRenameKey`（文档「RegRenameKey」）：名字换成 `name`，子键、值、开着的句柄都还是它。父键下已经有叫这个的
    /// （不是它自己）C0000022，`name` 是空的、里面有 `\` 的 C000000D；键删了 C000017C
    fn rename_at(self: &Arc<Self>, name: &[u16], time: u64, mut pending: Pending<'_>) -> Result<(), Status> {
        if name.is_empty() || name.contains(&BACKSLASH) {
            return Err(Status::INVALID_PARAMETER);
        }
        let (parent, from_seed, volatile, link) = {
            let me = lock(self);
            if me.deleted {
                return Err(Status::KEY_DELETED);
            }
            // 根没有父键，改不了
            (me.parent.upgrade().ok_or(Status::ACCESS_DENIED)?, me.from_seed && !me.moved, me.volatile, me.link)
        };
        {
            let mut at = lock(&parent);
            let folded = fold(name);
            // 同时在删的：删完了就不在父键下了
            let mut old = at.children.iter().position(|c| Arc::ptr_eq(&c.key, self)).ok_or(Status::KEY_DELETED)?;
            if let Ok(dest) = at.children.binary_search_by(|c| c.folded.cmp(&folded)) {
                if dest != old {
                    match &mut pending {
                        Pending::Replay | Pending::Opening(_) if volatile && at.cover_seed(dest) => {}
                        Pending::Opening(borrowed) if !volatile && at.borrow_name(dest, link) => {
                            borrowed.push(self.this.clone());
                        }
                        _ => return Err(Status::ACCESS_DENIED),
                    }
                    old -= usize::from(dest < old);
                }
            }
            pending.write()?;
            if !from_seed && at.children[old].folded == folded {
                // 只改拼法，没有让出这个名字。
                at.detach_child(old);
            } else {
                at.remove_child(old, from_seed);
            }
            // regshare.c 的 rename：移来的是另一把，原名下等着删的项不能盖到它上面。
            at.take_absent(&folded, volatile);
            let place = at.children.partition_point(|c| c.folded < folded);
            at.insert_child(place, Child { folded, key: Arc::clone(self) });
            *self.name.lock().unwrap_or_else(PoisonError::into_inner) = name.to_vec();
            at.written = time;
        }
        parent.changed(REG_NOTIFY_CHANGE_NAME);
        Ok(())
    }

    /// 叫这个名字的子键（不分大小写，NtOpenKey/other_case）。这把键删了：C000017C（没问过，照写值的）。
    fn child(&self, name: &[u16]) -> Result<Option<Arc<Key>>, Status> {
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        Ok(me.find_child(name))
    }

    /// 是链接：它指着哪（文档「Registry Value Types」的 REG_LINK，从 `\REGISTRY` 写起的整条路径）。没写的跟不过去，C0000034
    /// （NtOpenKeyEx/link_without_target）；没从根写起的 C0000033（reglink.c 的 relative_open）。不是链接的 None
    fn target(&self) -> Result<Option<Vec<u16>>, Status> {
        lock(self).target()
    }

    /// 只有机器 SYSTEM 下没有单独的编号键时才共用。先核对父键路径，再在同一把锁下查两个名字。
    fn current_control_set(&self) -> Option<Arc<Key>> {
        if !self.is_at(SYSTEM) {
            return None;
        }
        let state = lock(self);
        if state.deleted || state.find_child(&wide(NUMBERED)).is_some() {
            return None;
        }
        state.find_child(&wide(CURRENT))
    }

    /// 从这把键往下一段：是链接的答它指着哪
    fn step(&self, name: &[u16]) -> Result<Step, Status> {
        let me = lock(self);
        if let Some(target) = me.target()? {
            return Ok(Step::Link(target));
        }
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        Ok(me.find_child(name).map_or(Step::Nothing, Step::To))
    }

    /// 链接上只放得了它指着哪，写成 REG_LINK、偶数个字节（reglink.c 的 kind_sz、odd、other_value），别的 C0000022
    fn takes(&self, name: &[u16], kind: u32, data: &[u8]) -> Result<(), Status> {
        let target = kind == REG_LINK && data.len().is_multiple_of(2) && same_name(name, &wide(view::LINK_VALUE));
        if target || !lock(self).link {
            Ok(())
        } else {
            Err(Status::ACCESS_DENIED)
        }
    }

    /// 线程 `owner`（线程号）结束了：它登记的、还等着的响。拿着同一个事件的别的登记接着等：别的线程登记的、跟线程没关系的
    /// （Window/notify_thread；几份混在一起的也问过真 Windows 2025）
    pub fn abandoned(&self, owner: u64) {
        let mut gone = Vec::new();
        for watch in &mut lock(self).watches {
            gone.extend(watch.waiting.extract_if(.., |one| one.owner == Some(owner)));
        }
        ring(&gone, Status::NOTIFY_CLEANUP);
    }

    /// 这把键的 `what` 变了：等它的响，等它上面哪把键、连下面一起等的也响。不能拿着哪把键的锁叫：一次只锁一把
    fn changed(&self, what: u32) {
        let mut at = fire(self, |watch| watch.filter & what != 0);
        while let Some(key) = at {
            at = fire(&key, |watch| watch.tree && watch.filter & what != 0);
        }
    }

    /// `NtDeleteValueKey`：没有这个值 C0000034
    fn delete_value_at(&self, name: &[u16], time: u64, pending: Pending<'_>) -> Result<(), Status> {
        {
            let mut me = lock(self);
            if me.deleted {
                return Err(Status::KEY_DELETED);
            }
            let at = me.values.find(name).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
            pending.write()?;
            me.remember_unset(name);
            me.values.remove(at);
            me.written = time;
        }
        self.changed(REG_NOTIFY_CHANGE_LAST_SET);
        Ok(())
    }

    /// `NtSetValueKey`：有这个名字的值（不分大小写）就换掉，没有就加上。键删了：C000017C（NtSetValueKey/deleted_key）。
    /// 数据可以是空的（NtSetValueKey/empty）。写的和原来一模一样（类型、数据）不算变：监看的不响、修改时间不动、名字的大小写
    /// 也不换（真 Windows 2025：Window/notify_manual 的 changed，tools/ask-windows 问过一遍）
    /// 只改这个进程里的这棵树，不记账；程序要改的走 [`Registry::set_value`]
    pub fn set_value(&self, name: &[u16], kind: u32, data: &[u8]) -> Result<(), Status> {
        self.set_owned_value_at(
            Value { name: name.to_vec(), recorded: false, kind, data: data.to_vec() },
            now(),
            Pending::Local,
        )
        .map(|_| ())
    }

    pub fn is_deleted(&self) -> bool {
        lock(self).deleted
    }

    /// 有这个值、种类和数据都一样
    fn has(&self, name: &[u16], kind: u32, data: &[u8]) -> Result<bool, Status> {
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        Ok(me.values.has(name, kind, data))
    }

    /// regshare.c 的 hears_same_value：照做别人的改动也只在值有变化时通知，先放锁。
    fn set_owned_value_at(&self, value: Value, time: u64, pending: Pending<'_>) -> Result<bool, Status> {
        let mut me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        if !me.values.put_pending(value, pending)? {
            return Ok(false);
        }
        me.written = time;
        drop(me);
        self.changed(REG_NOTIFY_CHANGE_LAST_SET);
        Ok(true)
    }

    /// 底座自己往里填的值（名字、类型、数据），比如登记字体的键头一回打开时才填的那几百条：不是谁写了注册表，
    /// 监看的不响、修改时间不动（问过真 Windows 2025：打开字体键，监看上一层的不响、列出来的修改时间一样）
    /// 填以前程序写过、删过的（账上照做来的）不动
    pub fn fill(&self, values: Vec<(Vec<u16>, u32, Vec<u8>)>) {
        let mut me = lock(self);
        if me.deleted {
            return;
        }
        let State { overrides, values: rows, .. } = &mut *me;
        let theirs = overrides.as_ref().filter(|o| o.deferred && !o.unset.is_empty());
        for (name, kind, data) in values {
            if theirs.is_none_or(|o| !o.unset.contains(&fold(&name))) {
                rows.put(Value { name, recorded: false, kind, data });
            }
        }
    }

    /// ADR 0348：Mac 上的字体变了，只换底座填过的值。程序已接手的键仍按账本。
    pub fn refresh_fonts(&self, values: Vec<(Vec<u16>, u32, Vec<u8>)>) {
        let mut me = lock(self);
        if !me.deleted && !me.touched && !me.moved {
            me.values.clear();
            for (name, kind, data) in values {
                me.values.put(Value { name, recorded: false, kind, data });
            }
        }
    }

    /// 值要等头一回有程序打开才填
    fn fill_later(&self) {
        lock(self).overrides.get_or_insert_default().deferred = true;
    }

    /// `NtQueryValueKey`：先看查什么（不认识的 C000000D，NtQueryValueKey/bad_class），再找值（没有 C0000034，/missing）。
    /// 摆法见 [`Value::answer`]。
    pub fn query_value(&self, name: &[u16], class: u32) -> Result<ValueAnswer, Status> {
        self.query_value_for_buffer(name, class, usize::MAX)
    }

    /// 同一次查询取所需长度和能放下的部分（ADR 0198）。
    pub fn query_value_for_buffer(&self, name: &[u16], class: u32, limit: usize) -> Result<ValueAnswer, Status> {
        if class > KEY_VALUE_PARTIAL_INFORMATION {
            return Err(Status::INVALID_PARAMETER);
        }
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let value = me.values.named(name).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        Ok(value.answer(class, limit))
    }

    /// 一个值的种类和数据（`NtQueryMultipleValueKey`）
    pub fn value(&self, name: &[u16]) -> Result<(u32, Vec<u8>), Status> {
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let value = me.values.named(name).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        Ok((value.kind, value.data.clone()))
    }

    /// 所有是文字的值（REG_SZ、REG_EXPAND_SZ），照写下的次序：名字、种类、内容。名字和内容都到头一个 0 为止，名字截完是空的不算
    /// （真 Windows 的 CreateEnvironmentBlock 把 `nie_zero\0\0CD` 摆成 `nie_zero`，`tools/nt-answers/chromium/envblock.windows-2025.txt`）
    pub fn texts(&self) -> Vec<(String, u32, String)> {
        let until_zero = |units: &[u16]| String::from_utf16_lossy(units.split(|&unit| unit == 0).next().unwrap_or(&[]));
        let text = |data: &[u8]| {
            until_zero(&data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect::<Vec<_>>())
        };
        let me = lock(self);
        let texts = me.values.iter().filter(|v| matches!(v.kind, 1 | 2));
        let texts = texts.map(|v| (until_zero(&v.name), v.kind, text(&v.data)));
        texts.filter(|(name, _, _)| !name.is_empty()).collect()
    }

    /// 改最后写的时间（`NtSetInformationKey/time_now`）
    fn set_written(&self, time: u64, pending: Pending<'_>) -> Result<(), Status> {
        let mut me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        pending.write()?;
        me.written = time;
        Ok(())
    }

    /// `NtEnumerateValueKey`：第 `index` 个值，摆法和读值一样（ADR 0200）。
    pub fn enumerate_value(&self, index: usize, class: u32) -> Result<ValueAnswer, Status> {
        self.enumerate_value_for_buffer(index, class, usize::MAX)
    }

    /// 按序号读也遵守同样的缓冲区规则（ADR 0200）。
    pub fn enumerate_value_for_buffer(&self, index: usize, class: u32, limit: usize) -> Result<ValueAnswer, Status> {
        if class > KEY_VALUE_PARTIAL_INFORMATION {
            return Err(Status::INVALID_PARAMETER);
        }
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        Ok(me.values.get(index).ok_or(Status::NO_MORE_ENTRIES)?.answer(class, limit))
    }

    /// `NtEnumerateKey`：第 `index` 个子键（ADR 0200）。
    pub fn enumerate_key(&self, index: usize, class: u32) -> Result<ValueAnswer, Status> {
        self.enumerate_key_for_buffer(index, class, usize::MAX)
    }

    /// 同 [`Key::enumerate_key`]。第 0、1 类按调用者给的大小准备名字。
    pub fn enumerate_key_for_buffer(&self, index: usize, class: u32, capacity: usize) -> Result<ValueAnswer, Status> {
        if class > KEY_FULL_INFORMATION {
            return Err(Status::INVALID_PARAMETER);
        }
        let child = {
            let me = lock(self);
            if me.deleted {
                return Err(Status::KEY_DELETED);
            }
            Arc::clone(&me.children.get(index).ok_or(Status::NO_MORE_ENTRIES)?.key)
        };
        child.information(class, capacity)
    }

    /// `NtQueryKey`：这把键自己（ADR 0200）。第 3 类是从根起的整条路径（NtQueryKey/name：`\REGISTRY\USER\S-1-5-…`，
    /// 实际要多长是 4 加名字多长）。第 4～8 类见 [`Key::other_information`]；9 往上 C000000D（/other_classes）。
    pub fn query_key(self: &Arc<Self>, class: u32) -> Result<ValueAnswer, Status> {
        self.query_key_for_buffer(class, usize::MAX)
    }

    fn query_key_for_buffer(self: &Arc<Self>, class: u32, capacity: usize) -> Result<ValueAnswer, Status> {
        match class {
            KEY_BASIC_INFORMATION..=KEY_FULL_INFORMATION => self.information(class, capacity),
            KEY_CACHED_INFORMATION..=KEY_LAST_CLASS => self.other_information(class),
            KEY_NAME_INFORMATION => {
                if lock(self).deleted {
                    return Err(Status::KEY_DELETED);
                }
                // NtQueryKey/name、name_header_only（ADR 0200）：只问长度时也要数上每层的反斜杠。
                let fixed = 4;
                let (units, path) = self.full_path(true, capacity.saturating_sub(fixed) / 2);
                let need = fixed + units * 2;
                let (size, _) = fitting(capacity, fixed, need);
                let mut out = vec![0; size];
                if size >= fixed {
                    out[..fixed].copy_from_slice(&((units * 2) as u32).to_le_bytes());
                    if size == need {
                        write_units(&mut out[fixed..], &path);
                    }
                }
                Ok(ValueAnswer { bytes: out, fixed, need })
            }
            _ => Err(Status::INVALID_PARAMETER),
        }
    }

    /// 第 4～8 类（NtQueryKey/other_classes 的大小：28、c、4、4、4）：
    /// - 4：照文档「KEY_CACHED_INFORMATION」，时间、序号、子键几个、最长子键名、值几个、最长值名、最长数据、名字多长，
    ///   后面 4 个字节写 0，不带名字（/cached：tail=0 after=99）；
    /// - 5：3 个 ULONG，易失的键第二个是 1（/class_5，只问过易失的键；不易失的没问过，写 0）；
    /// - 6、7、8：一个 ULONG，0。第 7 类的句柄记号由 `OpenKey::query_key` 补。
    fn other_information(&self, class: u32) -> Result<ValueAnswer, Status> {
        let mut me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let mut out = Vec::with_capacity(if class == KEY_CACHED_INFORMATION { 40 } else { 0 });
        let mut put = |n: usize| out.extend_from_slice(&(n as u32).to_le_bytes());
        match class {
            KEY_CACHED_INFORMATION => {
                put(me.written as usize);
                put((me.written >> 32) as usize);
                put(0);
                put(me.children.len());
                put(me.max_child_name_bytes());
                put(me.values.len());
                let (name, data) = me.values.max_bytes();
                put(name);
                put(data);
                put(self.name.lock().unwrap_or_else(PoisonError::into_inner).len() * 2);
                put(0);
            }
            5 => {
                put(0);
                put(usize::from(me.volatile));
                put(0);
            }
            _ => put(0),
        }
        let fixed = out.len();
        Ok(ValueAnswer::complete(out, fixed))
    }

    /// ADR 0348：程序动过这把键（包括别的进程和上次写的），就不能跳过读登记表。
    pub fn untouched(&self) -> bool {
        let state = lock(self);
        !state.deleted && !state.touched && !state.moved
    }

    /// ADR 0347：连接设置和散值只要有一样写过，就不再拿 Mac 的默认值补缺。
    pub fn has_proxy_settings(&self) -> bool {
        let own = ["ProxyEnable", "ProxyServer", "ProxyOverride", "AutoConfigURL", "AutoDetect"];
        {
            let me = lock(self);
            if me.deleted || me.values.iter().any(|v| own.iter().any(|n| same_name(&v.name, &wide(n)))) {
                return true;
            }
        }
        self.child(&wide("Connections"))
            .ok()
            .flatten()
            .is_some_and(|k| lock(&k).values.iter().any(|v| same_name(&v.name, &wide("DefaultConnectionSettings"))))
    }

    /// 文档「RegNotifyChangeKeyValue」：宿主提供的默认值变了，无须记账。
    pub fn defaults_changed(&self) {
        self.changed(REG_NOTIFY_CHANGE_LAST_SET);
        if let Ok(Some(child)) = self.child(&wide("Connections")) {
            child.changed(REG_NOTIFY_CHANGE_LAST_SET);
        }
    }

    /// 文档「ZwQueryValueKey」：临时默认值也按同样的格式答。只在 query_value 答缺值后用。
    pub fn default_answer(name: &[u16], kind: u32, data: Vec<u8>, class: u32) -> Result<ValueAnswer, Status> {
        if class > KEY_VALUE_PARTIAL_INFORMATION {
            return Err(Status::INVALID_PARAMETER);
        }
        Ok(value_answer(name, kind, &data, class, usize::MAX))
    }

    /// 是不是登记字体文件的那把键（[`FONTS_KEY`]）。先比自己的名字：每打开一把键都要问
    pub fn is_fonts(&self) -> bool {
        self.is_at(FONTS_KEY)
    }

    /// NtOpenKey/other_case、regshare.c 的 rename：按现名比，不缓存。开键后要核对的几个固定末段都是 ASCII，
    /// 先看长度，再照 same_name 逐单元比大写。借用键名，放锁后才查整条路径。
    fn matches_leaf(&self, path: &str) -> bool {
        let last = path.rsplit('\\').next().unwrap_or(path);
        let name = self.name.lock().unwrap_or_else(PoisonError::into_inner);
        name.len() == last.len() && name.iter().copied().map(upper).eq(last.encode_utf16().map(upper))
    }

    /// 是不是 `path`（从 `\REGISTRY` 写起）那把键
    pub fn is_at(&self, path: &str) -> bool {
        self.matches_leaf(path) && same_name(&self.path(), &wide(path))
    }

    /// 一个写着字的值（REG_SZ、REG_EXPAND_SZ，不展开）；没有、不是字的是 None
    pub fn text(&self, name: &[u16]) -> Option<String> {
        let me = lock(self);
        let value = me.values.iter().find(|v| same_name(&v.name, name) && matches!(v.kind, 1 | 2))?;
        let units: Vec<u16> = value.data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        Some(String::from_utf16_lossy(units.split(|&unit| unit == 0).next()?))
    }

    /// ADR 0338：只认用户树下 Keyboard Layout 的 Preload。
    pub fn is_keyboard_preload(&self) -> bool {
        if !self.matches_leaf("Preload") {
            return false;
        }
        let path = String::from_utf16_lossy(&self.path()).to_ascii_lowercase();
        path.strip_prefix(r"\registry\user\")
            .and_then(|rest| rest.split_once('\\'))
            .is_some_and(|(_, tail)| tail == r"keyboard layout\preload")
    }

    /// 是不是借来的 dwrite 读的那张换名单（[`REPLACEMENTS_KEY`]），在哪个用户下面都算
    pub fn is_font_replacements(&self) -> bool {
        if !self.matches_leaf(REPLACEMENTS_KEY) {
            return false;
        }
        let path = self.path();
        let want = wide(REPLACEMENTS_KEY);
        let users = wide(r"\REGISTRY\USER\");
        path.len() > users.len() + want.len()
            && same_name(&path[..users.len()], &users)
            && same_name(&path[path.len() - want.len()..], &want)
    }

    /// 文档「Registry Hives」「NtNotifyChangeMultipleKeys」：每个用户有自己的配置单元；
    /// Machine 下 SOFTWARE、SYSTEM、SECURITY、SAM 各一份。只对能确定的路径拒绝同一单元。
    pub fn same_hive(&self, other: &Key) -> bool {
        fn hive(path: &[u16]) -> Option<(&[u16], &[u16])> {
            let mut components = path.split(|&c| c == BACKSLASH).skip(2);
            let (branch, name) = (components.next()?, components.next()?);
            let machine = same_name(branch, &wide("Machine"))
                && ["SOFTWARE", "SYSTEM", "SECURITY", "SAM"].iter().any(|s| same_name(name, &wide(s)));
            (machine || same_name(branch, &wide("User"))).then_some((branch, name))
        }
        let (mine, theirs) = (self.path(), other.path());
        hive(&mine).zip(hive(&theirs)).is_some_and(|((a, b), (c, d))| same_name(a, c) && same_name(b, d))
    }

    /// 从根起的整条路径。账本、跨进程交接、时区和重启待办都用原名。
    pub fn path(&self) -> Vec<u16> {
        self.full_path(false, usize::MAX).1
    }

    /// wowmark.c 的 native_end_system_whole 和 made_system_none_next：第 3 类只换这一段，子键名原样留着。
    /// 从自己往上走，先倒着写，最后翻过来。先放开名字和父指针的锁，再查父键下有没有另一个编号键。
    /// ADR 0200：短答也数整条路径。每层只读一次，替换成较短的编号名后可能又放得下。
    fn full_path(&self, queried: bool, limit: usize) -> (usize, Vec<u16>) {
        let mut back = Vec::with_capacity(limit.min(256));
        let mut units = 0;
        let mut up = |key: &Key| {
            let start = units;
            let current = {
                let name = key.name.lock().unwrap_or_else(PoisonError::into_inner);
                units += name.len() + 1;
                if units <= limit {
                    back.extend(name.iter().rev());
                }
                queried && name.len() == CURRENT.len() && same_name(&name, &wide(CURRENT))
            };
            let parent = raw_lock(key).parent.upgrade();
            if current && parent.as_ref().and_then(|p| p.current_control_set()).is_some_and(|k| std::ptr::eq(&*k, key))
            {
                units = start + NUMBERED.len() + 1;
                if units <= limit {
                    back.truncate(start);
                    back.extend(NUMBERED.bytes().rev().map(u16::from));
                }
            }
            if units <= limit {
                back.push(BACKSLASH);
            }
            parent
        };
        let mut parent = up(self);
        while let Some(key) = parent {
            parent = up(&key);
        }
        if units <= limit {
            back.reverse();
        } else {
            back = Vec::new();
        }
        (units, back)
    }

    /// 键的三种摆法（文档「KEY_BASIC_INFORMATION」「KEY_NODE_INFORMATION」「KEY_FULL_INFORMATION」），开头都是最后写的时间和序号 0：
    /// - 0：名字多长、名字；开头 16 字节；
    /// - 1：类名在哪、类名多长、名字多长、名字，类名跟在名字后面、**对齐到 4**、空隙写 0（NtEnumerateKey/node 的 class_offset=1c、gap=0，
    ///   Windows Server 2025；2022 对齐到 8，答 20）；开头 24 字节；
    /// - 2：类名在哪、类名多长、子键几个、最长子键名、最长类名、值几个、最长值名、最长数据（都是字节数），类名跟在后面（/full 的 2c）；
    ///   开头 44 字节。
    ///
    /// 没有类名时「类名在哪」写 ffffffff（NtQueryKey/full）。
    fn information(&self, class: u32, capacity: usize) -> Result<ValueAnswer, Status> {
        let fixed = match class {
            KEY_BASIC_INFORMATION => 16,
            KEY_NODE_INFORMATION => 24,
            KEY_FULL_INFORMATION => return self.full_information(),
            _ => return Err(Status::INVALID_PARAMETER),
        };
        // NtEnumerateKey/basic、node 和 NtQueryKey 同两类（q_regenum.h）都不问值和下层。
        // 父键展开时已有名字、类名和时间（ADR 0262、0318）。第 2 类仍用 lock 展开后统计。
        let me = raw_lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let written = me.written;
        // 同第 4 类，先锁键再锁名字。拿到名字就放开键，写完名字再放开名字锁。
        let name = self.name.lock().unwrap_or_else(PoisonError::into_inner);
        drop(me);
        let name_len = name.len() * 2;
        let class_len = if class == KEY_NODE_INFORMATION { self.class.len() * 2 } else { 0 };
        let end = fixed + name_len;
        let offset = if class_len == 0 { NO_CLASS } else { end.next_multiple_of(4) };
        let need = if class_len == 0 { end } else { offset + class_len };
        // ADR 0200：长度报全，短答最多交固定头。直接填最终的字节串，序号和对齐空隙留零。
        let (size, _) = fitting(capacity, fixed, need);
        let mut out = vec![0; size];
        if size != 0 {
            out[..8].copy_from_slice(&written.to_le_bytes());
            out[fixed - 4..fixed].copy_from_slice(&(name_len as u32).to_le_bytes());
            if class == KEY_NODE_INFORMATION {
                out[12..16].copy_from_slice(&(offset as u32).to_le_bytes());
                out[16..20].copy_from_slice(&(class_len as u32).to_le_bytes());
            }
            if size == need {
                write_units(&mut out[fixed..end], &name);
            }
        }
        drop(name);
        if size == need && class_len != 0 {
            write_units(&mut out[offset..], &self.class);
        }
        Ok(ValueAnswer { bytes: out, fixed, need })
    }

    /// NtQueryKey/full 第 2 类不带这把键的名字，按父键上现有的子键表统计。
    fn full_information(&self) -> Result<ValueAnswer, Status> {
        let mut me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let mut out = Vec::with_capacity(44 + self.class.len() * 2);
        out.extend_from_slice(&me.written.to_le_bytes());
        let mut put = |n: usize| out.extend_from_slice(&(n as u32).to_le_bytes());
        put(0);
        put(if self.class.is_empty() { NO_CLASS } else { 44 });
        put(self.class.len() * 2);
        put(me.children.len());
        put(me.max_child_name_bytes());
        put(me.max_child_class_bytes());
        put(me.values.len());
        let (name, data) = me.values.max_bytes();
        put(name);
        put(data);
        append_name(&mut out, &self.class);
        Ok(ValueAnswer::complete(out, 44))
    }

    /// 连子键一起删（文档「RegDeleteTree」）：先删子键，再删自己；注册脚本的 ForceRemove、Delete 用（ADR 0262）
    pub fn delete_tree(self: &Arc<Self>) -> Result<(), Status> {
        self.delete_tree_at(now())
    }

    fn delete_tree_at(self: &Arc<Self>, time: u64) -> Result<(), Status> {
        let children = lock(self).children.clone();
        for child in children {
            child.key.delete_tree_at(time)?;
        }
        self.delete_at(time, Pending::Local)
    }

    /// `NtDeleteKey`：删了以后句柄还在，但写值、读值、在它下面找都是 C000017C（NtSetValueKey/deleted_key）。
    /// 删过的再删、有子键的不能删（C0000121）：没问过，照文档「RegDeleteKey」说的有子键删不了。
    /// 只改这个进程里的这棵树，不记账；程序要删的走 [`Registry::delete`]
    pub fn delete(self: &Arc<Self>) -> Result<(), Status> {
        self.delete_at(now(), Pending::Local)
    }

    /// 记下账上动过它：上面一层层也记着下面动过
    fn touch(&self) {
        self.mark_change(true);
    }

    fn mark_change(&self, required: bool) {
        let parent = {
            let mut me = lock(self);
            me.touched = true;
            me.required |= required;
            me.parent.upgrade()
        };
        Self::mark_above(parent);
    }

    fn mark_above(mut at: Option<Arc<Key>>) {
        while let Some(key) = at {
            let mut state = lock(&key);
            if std::mem::replace(&mut state.below, true) {
                return;
            }
            at = state.parent.upgrade();
        }
    }

    fn delete_at(self: &Arc<Self>, time: u64, pending: Pending<'_>) -> Result<(), Status> {
        let (parent, from_seed) = {
            let mut me = lock(self);
            if me.deleted {
                return Err(Status::KEY_DELETED);
            }
            if !me.children.is_empty() {
                return Err(Status::CANNOT_DELETE);
            }
            pending.write()?;
            me.deleted = true;
            // 等着听它的都响，不管等的是什么（regshare.c 的 gone：别的进程删的也响）
            let waiting: Vec<_> = me.watches.iter_mut().flat_map(Watch::fire).collect();
            let parent = me.parent.upgrade();
            let from_seed = me.from_seed && !me.moved;
            drop(me);
            ring(&waiting, Status::SUCCESS);
            (parent, from_seed)
        };
        if let Some(parent) = parent {
            {
                let mut parent = lock(&parent);
                if let Some(at) = parent.children.iter().position(|c| Arc::ptr_eq(&c.key, self)) {
                    parent.remove_child(at, from_seed);
                }
                parent.written = time;
            }
            parent.changed(REG_NOTIFY_CHANGE_NAME);
        }
        Ok(())
    }
}

/// 登记字体文件的键（文档「Font Installation and Deletion」）：值的名字是字体的全名，内容是文件名
pub const FONTS_KEY: &str = r"\REGISTRY\MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";

/// 借来的 dwrite 按它给系统字体集添家族（在当前用户下面）：值的名字是要添的家族，内容是 REG_MULTI_SZ，依次试的、真有的家族。
/// 不是 Windows 的键，是和借来的那份 dll 的约定
pub const REPLACEMENTS_KEY: &str = r"\SOFTWARE\Wine\Fonts\Replacements";

/// 整个注册表：根是 `\Registry`。
#[derive(Debug)]
pub struct Registry {
    root: Arc<Key>,
    /// 几个进程共用的流水账（[`ledger`]）；没接上的只有自己这一棵
    ledger: OnceLock<Box<dyn ledger::Ledger>>,
    /// 照做、改动一次一条线程
    turn: Mutex<()>,
}

/// ZwCreateKey：本地新建和照账重建都要在公布名字前装好同一份描述符。
#[derive(Default)]
struct Creation<'a> {
    class: &'a [u16],
    options: u32,
    time: u64,
    descriptor: &'a [u8],
}

impl Registry {
    /// 一开始的几把键。`user` 是这个用户的 SID 写成的字（`S-1-5-21-…`）。
    pub fn new(user: &str) -> Registry {
        let root = Key::new(&wide("REGISTRY"), &[], Weak::new(), false, false);
        let registry = Registry { root, ledger: OnceLock::new(), turn: Mutex::new(()) };
        for path in [
            "\\REGISTRY\\MACHINE\\SOFTWARE",
            "\\REGISTRY\\MACHINE\\SYSTEM",
            &format!("\\REGISTRY\\USER\\{user}\\SOFTWARE"),
        ] {
            let mut key = Arc::clone(&registry.root);
            for part in path.split('\\').skip(2) {
                key = registry.create(Some(&key), &wide(part), &[], 0, 0).expect("一开始的键").0;
            }
        }
        registry
    }

    /// 接上种子（[`crate::seed`]，ADR 0262）：根键连着种子的根，之后用到哪把键才展开哪把。种子的根要叫 `REGISTRY`，
    /// 读不出来答 false、什么也不接。要在程序碰注册表以前接。
    /// `time` 是种子什么时候建的（从 1601 年起的 100 纳秒数）
    pub fn attach_seed(&self, bytes: Held, time: u64) -> bool {
        let fits = crate::seed::read((*bytes).as_ref(), 0).is_some_and(|root| same_name(&root.name, &self.root.name()));
        if fits {
            let mut root = raw_lock(&self.root);
            (root.written, root.seed) = (time, Some(Seed { base: Some((bytes, 0)), over: None, time }));
        }
        fits
    }

    /// 现在的样子摆成种子（[`crate::seed`]）：易失的（文档「RegCreateKeyExW」的 REG_OPTION_VOLATILE）、临时填的
    /// （[`Key::is_fonts`]、[`Key::is_font_replacements`]）不要
    pub fn to_seed(&self) -> Vec<u8> {
        fn write(key: &Arc<Key>, w: &mut crate::seed::Writer) {
            let (values, children) = {
                let me = lock(key);
                let text = |name: &[u16]| String::from_utf16_lossy(name);
                let values: Vec<_> = me.values.iter().map(|v| (text(&v.name), v.kind, v.data.clone())).collect();
                (values, me.children.iter().map(|c| Arc::clone(&c.key)).collect::<Vec<_>>())
            };
            w.key(&String::from_utf16_lossy(&key.name()), &values, |w| {
                let kept = children.iter().filter(|key| {
                    let skip = {
                        let me = lock(key);
                        me.volatile
                    };
                    !skip && !key.is_fonts() && !key.is_font_replacements()
                });
                kept.map(|key| write(key, w)).count() as u32
            });
        }
        let mut w = crate::seed::Writer::new();
        write(&self.root, &mut w);
        w.bytes
    }

    /// 先摆一把空的字体键（[`Key::is_fonts`]）：里面的几百条等程序真打开它才填，可是列上一层的子键、一层层打开的都要有它。
    /// 上几层没有（种子没接上）就不建。每个进程自己摆，不算程序写的，都说是 `time` 建的
    pub fn create_fonts_key(&self, time: u64) {
        if let Ok((key, _)) =
            self.create_here(None, &wide(FONTS_KEY), Lookup::Follow, Creation { time, ..Default::default() })
        {
            key.fill_later();
        }
    }

    /// 也先摆一把空的换名单（[`Key::is_font_replacements`]），`user` 是这个用户的 SID。上面几层没有就一层层建
    pub fn create_font_replacements_key(&self, user: &str, time: u64) {
        let mut path = format!("\\REGISTRY\\USER\\{user}");
        for part in REPLACEMENTS_KEY.split('\\').skip(1) {
            path = format!("{path}\\{part}");
            let _ = self.create_here(None, &wide(&path), Lookup::Follow, Creation { time, ..Default::default() });
        }
        if let Ok(key) = self.open_here(None, &wide(&path), Lookup::Follow) {
            key.fill_later();
        }
    }

    /// 应用外观偏好，和字体一样在本进程里准备。只建键，等实际打开再按 Mac 外观填。
    pub fn appearance_key(&self, user: &str, time: u64) -> Option<Arc<Key>> {
        let mut key = self.open_here(None, &wide(&format!(r"\REGISTRY\USER\{user}")), Lookup::Follow).ok()?;
        for part in r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize".split('\\') {
            key = self
                .create_here(Some(&key), &wide(part), Lookup::Follow, Creation { time, ..Default::default() })
                .ok()?
                .0;
        }
        Some(key)
    }

    /// 从哪把键找起，剩下的名字交给 find 逐段读：
    /// - 给了根键：名字不能以 `\` 开头，C000003B（NtOpenKey/leading_slash_with_root）；空的名字就是根键本身
    ///   （NtOpenKeyEx/empty_name_with_root）；
    /// - 没给：名字要从根写起，不然 C000003B（NtOpenKey/relative_without_root、NtOpenKeyEx/relative_without_root），
    ///   第一段是 `Registry`（NtOpenKeyEx/machine）。`\Registry` 下面没有的 C0000034（/registry_missing）；
    ///   不在 `\Registry` 下面的是别的对象，没问过，也答 C0000034。
    ///
    /// 结尾多一个 `\` 没关系（NtOpenKeyEx/trailing_slash），多两个、中间有空的一段（`a\\b`）也打得开（wowmark.c）。
    fn parse<'a>(&self, start: Option<&Arc<Key>>, name: &'a [u16]) -> Result<(Arc<Key>, &'a [u16]), Status> {
        match start {
            Some(_) if name.first() == Some(&BACKSLASH) => Err(Status::OBJECT_PATH_SYNTAX_BAD),
            Some(key) => Ok((Arc::clone(key), name)),
            None => {
                let Some(rest) = name.strip_prefix(&[BACKSLASH]) else { return Err(Status::OBJECT_PATH_SYNTAX_BAD) };
                let (first, rest) = match rest.iter().position(|&unit| unit == BACKSLASH) {
                    Some(at) => (&rest[..at], &rest[at + 1..]),
                    None => (rest, &[][..]),
                };
                if !same_name(first, &self.root.name.lock().unwrap_or_else(PoisonError::into_inner)) {
                    return Err(Status::OBJECT_NAME_NOT_FOUND);
                }
                Ok((Arc::clone(&self.root), rest))
            }
        }
    }

    /// `NtOpenKey`、`NtOpenKeyEx` 打开一把键。一段段往下找，哪一段没有都是 C0000034（NtOpenKey/missing、
    /// NtOpenKeyEx/missing_parent）。
    pub fn open(&self, start: Option<&Arc<Key>>, name: &[u16], attributes: u32) -> Result<Arc<Key>, Status> {
        self.fresh();
        self.open_here(start, name, Lookup::for_call(attributes, 0))
    }

    fn open_here(&self, start: Option<&Arc<Key>>, name: &[u16], lookup: Lookup) -> Result<Arc<Key>, Status> {
        match self.find(start, name, lookup, 0)? {
            (key, None) => Ok(key),
            (_, Some(_)) => Err(Status::OBJECT_NAME_NOT_FOUND),
        }
    }

    /// 一段段往下找。碰到链接就换成它指着的、从根重新找（reglink.c）；要链接自己的（OBJ_OPENLINK）最后那段不跟。
    /// 答最后停在哪把键；最后一段还没有的，答上一层和那一段的名字
    fn find(
        &self,
        start: Option<&Arc<Key>>,
        name: &[u16],
        lookup: Lookup,
        links: u32,
    ) -> Result<(Arc<Key>, Option<Vec<u16>>), Status> {
        let (mut key, rest) = self.parse(start, name)?;
        let follow = |mut target: Vec<u16>, tail: &[u16]| {
            if links == MOST_LINKS {
                return Err(Status::OBJECT_NAME_NOT_FOUND);
            }
            if target.last() == Some(&BACKSLASH) {
                target.pop();
            }
            if !tail.is_empty() {
                target.push(BACKSLASH);
                target.extend_from_slice(tail);
            }
            self.find(None, &target, lookup, links + 1)
        };
        // wowmark.c 的 native_twice_root、native_end_twice_whole：跳过空段。链接要接上尚未查的整段，
        // 保留中间多余的分隔符，下一轮照样跳过。
        fn skip_separators(mut tail: &[u16]) -> &[u16] {
            while let Some(after) = tail.strip_prefix(&[BACKSLASH]) {
                tail = after;
            }
            tail
        }
        let mut tail = skip_separators(rest);
        while !tail.is_empty() {
            let end = tail.iter().position(|&unit| unit == BACKSLASH).unwrap_or(tail.len());
            let (part, rest) = tail.split_at(end);
            let next = skip_separators(rest);
            let step = match key.step(part)? {
                Step::Nothing
                    if lookup != Lookup::Stored && part.len() == NUMBERED.len() && same_name(part, &wide(NUMBERED)) =>
                {
                    key.current_control_set().map_or(Step::Nothing, Step::To)
                }
                step => step,
            };
            key = match step {
                Step::To(child) => child,
                Step::Link(target) => return follow(target, tail),
                Step::Nothing if next.is_empty() => return Ok((key, Some(part.to_vec()))),
                Step::Nothing => return Err(Status::OBJECT_NAME_NOT_FOUND),
            };
            tail = next;
        }
        if lookup == Lookup::Follow {
            if let Some(target) = key.target()? {
                return follow(target, &[]);
            }
        }
        Ok((key, None))
    }

    /// `NtCreateKey`：最后一段没有就建，有就打开（NtCreateKey/new 答 1、/existing 答 2）；前面哪一段没有都是 C0000034，
    /// 不会一路建下去（/missing_parent）。选项里的易失、链接两位记在新键上（/make_link）。
    /// 易失的键下面只能建易失的，不然 C0000181（tools/nt-answers/regshare.c 的 volatile_）。
    fn create_here(
        &self,
        start: Option<&Arc<Key>>,
        name: &[u16],
        lookup: Lookup,
        new: Creation<'_>,
    ) -> Result<(Arc<Key>, u32), Status> {
        let (key, last) = self.find_for_create(start, name, lookup, new.options)?;
        let Some(last) = last else { return Ok((key, REG_OPENED_EXISTING_KEY)) };
        Self::create_child(&key, &last, new, Pending::Local)
    }

    fn find_for_create(
        &self,
        start: Option<&Arc<Key>>,
        name: &[u16],
        lookup: Lookup,
        options: u32,
    ) -> Result<(Arc<Key>, Option<Vec<u16>>), Status> {
        // 建链接的，已经有的（链接自己也算）C0000035（reglink.c 的 make_link_again）；别的穿过链接建在那头（make_through）
        let link = options & REG_OPTION_CREATE_LINK != 0;
        match self.find(start, name, lookup, 0)? {
            (_, None) if link => Err(Status::OBJECT_NAME_COLLISION),
            found => Ok(found),
        }
    }

    /// reglink.c 的 make_through：在解析出的目标下面建。记账时要先按同一对父键、末段占好地方。
    fn create_child(
        key: &Arc<Key>,
        last: &[u16],
        new: Creation<'_>,
        mut pending: Pending<'_>,
    ) -> Result<(Arc<Key>, u32), Status> {
        let Creation { class, options, time, descriptor } = new;
        let link = options & REG_OPTION_CREATE_LINK != 0;
        let found = {
            let mut parent = lock(key);
            if parent.deleted {
                return Err(Status::KEY_DELETED);
            }
            let folded = fold(last);
            let volatile = options & REG_OPTION_VOLATILE != 0;
            let place = parent.children.binary_search_by(|c| c.folded.cmp(&folded));
            // ADR 0318 第 4、5 条：只有回放已成功的新建才让出名字。
            // 运行中同时建键，仍按 regshare.c 的 race 答已有。
            let covered = match (&pending, place) {
                (Pending::Replay, Ok(at)) if volatile => parent.cover_seed(at),
                (Pending::Opening(_), Ok(at)) if !volatile => parent.borrow_name(at, link),
                _ => false,
            };
            match place {
                Ok(at) if !covered => Arc::clone(&parent.children[at].key),
                Ok(at) | Err(at) => {
                    if parent.volatile && !volatile {
                        return Err(Status::CHILD_MUST_BE_VOLATILE);
                    }
                    let child = Key::new(last, class, Arc::downgrade(key), volatile, link);
                    raw_lock(&child).written = time;
                    // OBJECT_ATTRIBUTES：只给新键，在父键能查到它、监看能响以前放好。
                    if !descriptor.is_empty() {
                        child.security.take_over(descriptor);
                    }
                    if let (true, Pending::Opening(keys)) = (covered, &mut pending) {
                        keys.push(Arc::downgrade(&child));
                    }
                    pending.write()?;
                    // ADR 0318 第 4 条：同一路径随后真的建出来，接回先前删过的名字。
                    // 只在记账成功后交接。建键给的类名、时间和描述符仍用新键的。
                    if let Some(waiting) = parent.take_absent(&folded, volatile) {
                        let mut made = raw_lock(&child);
                        made.overrides = lock(&waiting).overrides.take();
                        made.touched = true;
                        made.from_seed = true;
                    }
                    parent.insert_child(at, Child { folded, key: Arc::clone(&child) });
                    parent.written = time;
                    drop(parent);
                    key.changed(REG_NOTIFY_CHANGE_NAME);
                    return Ok((child, REG_CREATED_NEW_KEY));
                }
            }
        };
        Ok((found, REG_OPENED_EXISTING_KEY))
    }
}

/// `NtOpenKeyEx` 的选项只认打开链接本身、备份恢复两位，别的 C00000F2：易失（NtOpenKeyEx/volatile_option）、
/// 不认识的位（/bad_options）；打开链接本身给在不是链接的键上照样打开（/open_link_on_plain_key）。
pub fn check_open_options(options: u32) -> Result<(), Status> {
    if options & !(REG_OPTION_OPEN_LINK | REG_OPTION_BACKUP_RESTORE) != 0 {
        return Err(Status::INVALID_PARAMETER_4);
    }
    Ok(())
}

/// 句柄指着的键，要有 `need` 这些权限（不够 C0000022，文档「Registry Key Security and Access Rights」，没问过）；
/// 不是键 C0000024。
pub fn key_of<H: Host>(handles: &Handles<Object<H>>, handle: Handle, need: u32) -> Result<Arc<Key>, Status> {
    open_key_of(handles, handle, need).map(|open| Arc::clone(open.key()))
}

/// 同 [`key_of`]，要的是那一次打开。拿着它的时候句柄关了也不算关完，用完就丢，别拿着它等
pub fn open_key_of<H: Host>(handles: &Handles<Object<H>>, handle: Handle, need: u32) -> Result<Arc<OpenKey>, Status> {
    match handles.get(handle)? {
        Opened { object: Object::Key(_), access } if access & need != need => Err(Status::ACCESS_DENIED),
        Opened { object: Object::Key(open), .. } => Ok(open),
        _ => Err(Status::OBJECT_TYPE_MISMATCH),
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: &str = "S-1-5-21-0-0-0-1000";

    fn open(r: &Registry, start: Option<&Arc<Key>>, name: &str) -> Result<Arc<Key>, Status> {
        r.open(start, &wide(name), 0)
    }

    /// NtOpenKey/other_case：查找和建键用同一份大写顺序。短名临时区边界两侧都要找到原来的键。
    #[test]
    fn lookup_matches_stored_names() -> Result<(), Status> {
        let r = Registry::new(USER);
        let parent = open(&r, None, r"\Registry\Machine\Software")?;
        for len in [1, 38, 63, 64, 65, 255] {
            let mut name = vec![b'a' as u16; len];
            for last in [b'z' as u16, 0x00df, 0x03c3, 0x4e00, 0xd800, 0xffff] {
                name[len - 1] = last;
                let (key, how) = r.create(Some(&parent), &name, &[], 0, 0)?;
                assert_eq!(how, REG_CREATED_NEW_KEY);
                assert!(Arc::ptr_eq(&r.open(Some(&parent), &fold(&name), 0)?, &key));
                assert!(Arc::ptr_eq(&r.open(Some(&parent), &name, 0)?, &key));
                assert_eq!(key.name(), name);
            }
        }
        Ok(())
    }

    /// wowmark.c 的 native_twice_root、native_end_twice_whole 和 reglink.c 的 through、make_through。
    /// 链接后多余的分隔符不算一层，只有最后一段不存在时才能建。
    #[test]
    fn lookup_keeps_the_tail_after_a_link() -> Result<(), Status> {
        let r = Registry::new(USER);
        let parent = open(&r, None, r"\Registry\Machine\Software")?;
        let (link, _) = r.create(Some(&parent), &wide("alias"), &[], 0, REG_OPTION_CREATE_LINK)?;
        let target = wide(r"\REGISTRY\MACHINE\").into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        r.set_value(&link, &wide(view::LINK_VALUE), REG_LINK, &target)?;
        let via = |name: &str| r.create(Some(&parent), &wide(name), &[], 0, 0);
        assert_eq!(via(r"alias\\Software\missing\\leaf\\").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        let (made, how) = via(r"alias\\Software\\leaf\\")?;
        assert_eq!(how, REG_CREATED_NEW_KEY);
        assert!(Arc::ptr_eq(&made, &open(&r, Some(&parent), "leaf")?));
        assert!(Arc::ptr_eq(&made, &open(&r, None, r"\REGISTRY\\MACHINE\SOFTWARE\alias\Software\\LEAF\\")?));
        assert!(Arc::ptr_eq(&link, &r.open(Some(&parent), &wide(r"alias\\"), OBJ_OPENLINK)?));
        Ok(())
    }

    /// wowmark.c 只在机器 SYSTEM 下问到编号。别处的同名键、相似前缀和子键不换名。
    #[test]
    fn control_set_is_one_component_under_machine_system() -> Result<(), Status> {
        let r = Registry::new(USER);
        let software = open(&r, None, r"\Registry\Machine\Software")?;
        let other = r.create(Some(&software), &wide("SYSTEM"), &[], 0, 0)?.0;
        let plain = r.create(Some(&other), &wide("CurrentControlSet"), &[], 0, 0)?.0;
        assert_eq!(open(&r, Some(&other), "ControlSet001").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        let system = open(&r, None, r"\Registry\Machine\System")?;
        let longer = r.create(Some(&system), &wide("CurrentControlSet2"), &[], 0, 0)?.0;
        for original in [plain, longer] {
            assert_eq!(original.query_key(KEY_NAME_INFORMATION)?.bytes[4..], bytes(&original.path()));
        }
        let current = r.create(Some(&system), &wide("CurrentControlSet"), &[], 0, 0)?.0;
        let child = r.create(Some(&current), &wide("CurrentControlSet"), &[], 0, 0)?.0;
        let want = wide(r"\REGISTRY\MACHINE\SYSTEM\ControlSet001\CurrentControlSet");
        assert_eq!(child.query_key(KEY_NAME_INFORMATION)?.bytes[4..], bytes(&want));
        let full = child.query_key(KEY_NAME_INFORMATION)?;
        for room in 0..=full.need {
            let answer = child.query_key_for_buffer(KEY_NAME_INFORMATION, room)?;
            assert_eq!(answer.need, full.need);
            assert_eq!(answer.for_buffer(room), full.for_buffer(room));
        }
        assert!(Arc::ptr_eq(&child, &r.open(None, &want, 0)?));
        assert_eq!(open(&r, Some(&system), "ControlSet002").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        Ok(())
    }

    /// 据 NtOpenKey/other_case、regshare.c 的 rename 和 ADR 0338、0348。
    /// 末段同名还要看父键。改名后同一把键要按新路径判断，不能记住上一次的结果。
    #[test]
    fn fill_checks_follow_renames() -> Result<(), Status> {
        let r = Registry::new(USER);
        let user = open(&r, None, &format!(r"\Registry\User\{USER}"))?;
        let make = |parent, leaf: &str| r.create(Some(parent), &wide(leaf), &[], 0, 0).map(|pair| pair.0);
        let layout = make(&user, "keyboard LAYOUT")?;
        let preload = make(&layout, "pRELoad")?;
        assert!(preload.is_keyboard_preload());
        r.rename(&layout, &wide("OTHER"))?;
        assert!(!preload.is_keyboard_preload());
        r.rename(&layout, &wide("Keyboard Layout"))?;
        assert!(preload.is_keyboard_preload());
        r.rename(&preload, &wide("Preload2"))?;
        assert!(!preload.is_keyboard_preload());

        r.create_font_replacements_key(USER, 0);
        let fonts = open(&r, Some(&user), r"Software\Wine\Fonts")?;
        let replacements = open(&r, Some(&fonts), "Replacements")?;
        assert!(!fonts.is_fonts());
        assert!(replacements.is_font_replacements());
        r.rename(&fonts, &wide("Other"))?;
        assert!(!replacements.is_font_replacements());
        r.rename(&fonts, &wide("FONTS"))?;
        r.rename(&replacements, &wide("REPLACEMENTS"))?;
        assert!(replacements.is_font_replacements());
        Ok(())
    }

    /// NtOpenKey/other_case：末段的比较和键树查找用同一套换大写规则。
    /// 这里对照已有的 same_name，包括能换成 ASCII 的单元和落单的代理单元。
    #[test]
    fn fill_checks_match_key_names() -> Result<(), Status> {
        let r = Registry::new(USER);
        let mut name = wide("fontS");
        for last in [b's' as u16, 0x017f, 0x00df, 0xd800, 0xffff] {
            name[4] = last;
            let (key, _) = r.create(Some(&r.root), &name, &[], 0, 0)?;
            assert_eq!(key.is_at(r"\Registry\Fonts"), same_name(&name, &wide("Fonts")));
            assert!(!key.is_fonts());
            r.rename(&key, &wide("Other"))?;
            assert!(!key.is_at(r"\Registry\Fonts"));
            r.delete(&key)?;
        }
        Ok(())
    }

    /// dwrite 的换名单：在哪个用户下面都认得，别处同名的不认；上面几层没有也建得出来
    #[test]
    fn the_font_replacements_key_is_known() {
        let r = Registry::new(USER);
        r.create_font_replacements_key(USER, 0);
        let user = open(&r, None, &format!("\\Registry\\User\\{USER}")).unwrap();
        let key = open(&r, Some(&user), "Software\\Wine\\Fonts\\Replacements").unwrap();
        assert!(key.is_font_replacements() && !key.is_fonts());
        let software = open(&r, Some(&user), "Software").unwrap();
        let (other, _) = r.create(Some(&software), &wide("Replacements"), &[], 0, 0).unwrap();
        assert!(!other.is_font_replacements());
        let (machine, _) = r.create(None, &wide("\\REGISTRY\\MACHINE\\SOFTWARE\\Wine"), &[], 0, 0).unwrap();
        let (fonts, _) = r.create(Some(&machine), &wide("Fonts"), &[], 0, 0).unwrap();
        let (elsewhere, _) = r.create(Some(&fonts), &wide("Replacements"), &[], 0, 0).unwrap();
        assert!(!elsewhere.is_font_replacements());
    }

    /// 摆成种子再接到别的注册表上，键、值都在；易失的、临时填的不在
    #[test]
    fn a_registry_becomes_a_seed_and_comes_back() {
        let (r, again) = (Registry::new(USER), Registry::new(USER));
        let make = |name: &str, options| r.create(None, &wide(name), &[], 0, options).unwrap().0;
        for name in [r"\REGISTRY\MACHINE\SOFTWARE\Classes", r"\REGISTRY\MACHINE\SOFTWARE\Classes\CLSID"] {
            make(name, 0);
        }
        make(r"\REGISTRY\MACHINE\SOFTWARE\Classes\CLSID\{one}", 0).set_value(&wide("名字"), 3, &[1, 2, 3]).unwrap();
        let elsewhere: Vec<u8> = r"\REGISTRY\MACHINE\SOFTWARE".encode_utf16().flat_map(u16::to_le_bytes).collect();
        make(r"\REGISTRY\MACHINE\SOFTWARE\Classes\plain", 0).set_value(&wide(view::LINK_VALUE), 1, &elsewhere).unwrap();
        make(r"\REGISTRY\MACHINE\SOFTWARE\Classes\gone", REG_OPTION_VOLATILE);
        r.create_font_replacements_key(USER, 0);
        assert!(again.attach_seed(Arc::new(r.to_seed()), 0));
        let one = open(&again, None, r"\Registry\Machine\Software\Classes\CLSID\{ONE}").unwrap();
        let answer = one.query_value(&wide("名字"), KEY_VALUE_PARTIAL_INFORMATION).unwrap();
        assert_eq!(answer.bytes[4..], [3, 0, 0, 0, 3, 0, 0, 0, 1, 2, 3]);
        // 普通键里和链接的目标同名、类型不是 REG_LINK 的值，只是个值，不变成链接
        let plain = open(&again, None, r"\Registry\Machine\Software\Classes\plain").unwrap();
        assert_eq!(plain.query_value(&wide(view::LINK_VALUE), KEY_VALUE_PARTIAL_INFORMATION).unwrap().bytes[4], 1);
        let missing = |name: &str| open(&again, None, name).unwrap_err() == Status::OBJECT_NAME_NOT_FOUND;
        assert!(missing(r"\Registry\Machine\Software\Classes\gone"));
        assert!(missing(&format!(r"\Registry\User\{USER}\Software\Wine\Fonts\Replacements")));
        assert_eq!(again.to_seed(), r.to_seed());
    }

    /// probe.c 的 `q_registry` 一步步照做，答案是 tools/nt-answers/windows/*.tsv 里的
    #[test]
    fn keys_and_values_answer_like_windows() {
        let r = Registry::new(USER);
        let software = open(&r, None, &format!("\\Registry\\User\\{USER}\\Software")).unwrap();
        let at = Some(&software);
        assert_eq!(open(&r, at, "KeainieAnswers").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // NtOpenKey/missing
        let (k, disposition) = r.create(at, &wide("KeainieAnswers"), &[], 0, REG_OPTION_VOLATILE).unwrap();
        assert_eq!(disposition, REG_CREATED_NEW_KEY); // NtCreateKey/new
        let (again, disposition) = r.create(at, &wide("KeainieAnswers"), &[], 0, REG_OPTION_VOLATILE).unwrap();
        assert_eq!(disposition, REG_OPENED_EXISTING_KEY); // NtCreateKey/existing
        assert!(Arc::ptr_eq(&k, &again));
        assert!(Arc::ptr_eq(&open(&r, at, "keainieANSWERS").unwrap(), &k)); // NtOpenKey/other_case
        let missing_parent = r.create(at, &wide("KeainieAnswers\\x\\y"), &[], 0, REG_OPTION_VOLATILE);
        assert_eq!(missing_parent.unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // NtCreateKey/missing_parent
        assert_eq!(open(&r, at, "\\KeainieAnswers").unwrap_err(), Status::OBJECT_PATH_SYNTAX_BAD); // /leading_slash_with_root
        assert_eq!(open(&r, None, "KeainieAnswers").unwrap_err(), Status::OBJECT_PATH_SYNTAX_BAD); // /relative_without_root

        let v = wide("v");
        assert_eq!(k.query_value(&v, 2).unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // NtQueryValueKey/missing
        k.set_value(&v, 4, &0x1234_5678u32.to_le_bytes()).unwrap(); // NtSetValueKey/dword
        let partial = k.query_value(&v, 2).unwrap(); // /partial：need=10 type=4 len=4 data=12345678
        assert_eq!(partial.bytes, [0, 0, 0, 0, 4, 0, 0, 0, 4, 0, 0, 0, 0x78, 0x56, 0x34, 0x12]);
        assert_eq!(partial.fixed, 12); // /header_only 给 12 个字节是 80000005，/too_small 给 4 个是 C0000023
        assert_eq!(k.query_value(&v, 99).unwrap_err(), Status::INVALID_PARAMETER); // /bad_class
        k.set_value(&v, 1, &[]).unwrap(); // NtSetValueKey/empty
        assert_eq!(k.query_value(&v, 2).unwrap().bytes, [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]); // /empty：need=c type=1 len=0
        k.delete().unwrap();
        assert_eq!(k.set_value(&v, 4, &[0; 4]).unwrap_err(), Status::KEY_DELETED); // NtSetValueKey/deleted_key
        assert_eq!(open(&r, at, "KeainieAnswers").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
    }

    /// 改了名字的照新名字找得到、照名字排着列（文档「NtRenameKey」「RegRenameKey」）；改成自己的名字（换大小写）也行，和别人重名不行
    #[test]
    fn a_renamed_key_is_found_and_listed_in_order() {
        let r = Registry::new(USER);
        let software = open(&r, None, &format!("\\Registry\\User\\{USER}\\Software")).unwrap();
        let (top, _) = r.create(Some(&software), &wide("Renames"), &[], 0, REG_OPTION_VOLATILE).unwrap();
        let make = |name: &str| r.create(Some(&top), &wide(name), &[], 0, REG_OPTION_VOLATILE).unwrap().0;
        let (first, _, _) = (make("a"), make("m"), make("t"));
        first.rename_at(&wide("p"), now(), Pending::Local).unwrap();
        for name in ["m", "p", "t"] {
            open(&r, Some(&top), name).unwrap();
        }
        assert_eq!(open(&r, Some(&top), "a").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        first.rename_at(&wide("P"), now(), Pending::Local).unwrap();
        assert_eq!(first.rename_at(&wide("T"), now(), Pending::Local).unwrap_err(), Status::ACCESS_DENIED);
        // KEY_BASIC_INFORMATION：16 个字节以后是名字
        let listed = |at| {
            let bytes = top.enumerate_key(at, 0).unwrap().bytes;
            let text: Vec<u16> = bytes[16..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            String::from_utf16(&text).unwrap()
        };
        assert_eq!([listed(0), listed(1), listed(2)], ["m", "P", "t"]);
    }

    #[test]
    fn value_layouts_follow_the_documents() {
        let r = Registry::new(USER);
        let (k, _) = r.create(None, &wide("\\Registry\\Machine\\Software\\K"), &[], 0, REG_OPTION_VOLATILE).unwrap();
        k.set_value(&wide("v"), 4, &0x1234_5678u32.to_le_bytes()).unwrap();
        let basic = k.query_value(&wide("V"), 0).unwrap();
        assert_eq!(basic.bytes, [0, 0, 0, 0, 4, 0, 0, 0, 2, 0, 0, 0, b'v', 0]);
        let full = k.query_value(&wide("v"), 1).unwrap();
        assert_eq!(&full.bytes[..22], [0, 0, 0, 0, 4, 0, 0, 0, 24, 0, 0, 0, 4, 0, 0, 0, 2, 0, 0, 0, b'v', 0]);
        assert_eq!(&full.bytes[24..], 0x1234_5678u32.to_le_bytes());
        assert_eq!(full.fixed, 20);
        // 数据对齐到 8：名字 3 个字时在 32，对齐到 4 会在 28（NtQueryValueKey/full_name_of_3：need=24 data_offset=20）
        k.set_value(&wide("abc"), 4, &[0; 4]).unwrap();
        let three = k.query_value(&wide("abc"), 1).unwrap();
        assert_eq!((three.bytes.len(), &three.bytes[8..12]), (0x24, &32u32.to_le_bytes()[..]));
    }

    /// NtQueryValueKey/full_name_of_3 和 NtEnumerateValueKey/full（ADR 0198、0200）：
    /// 名字按字节计，补零到 8。把四种空隙都走到，读值、列举和临时默认值逐字节比。
    #[test]
    fn value_answers_keep_name_padding_and_data() -> Result<(), Status> {
        let r = Registry::new(USER);
        let (k, _) = r.create(None, &wide(r"\Registry\Machine\Software\K"), &[], 0, REG_OPTION_VOLATILE)?;
        for (index, (text, offset)) in
            [("", 24), ("v", 24), ("中文", 24), ("a🦀", 32), ("abcd", 32)].into_iter().enumerate()
        {
            let name = wide(text);
            let data = if index == 0 { vec![] } else { vec![0, 0x80, 0xff] };
            k.set_value(&name, 3, &data)?;
            let len = (2 * name.len()) as u32;
            let size = data.len() as u32;
            for (class, header) in [
                (KEY_VALUE_BASIC_INFORMATION, vec![0, 3, len]),
                (KEY_VALUE_FULL_INFORMATION, vec![0, 3, offset, size, len]),
                (KEY_VALUE_PARTIAL_INFORMATION, vec![0, 3, size]),
            ] {
                let mut expected: Vec<u8> = header.into_iter().flat_map(u32::to_le_bytes).collect();
                let fixed = expected.len();
                if class != KEY_VALUE_PARTIAL_INFORMATION {
                    expected.extend(name.iter().flat_map(|u| u.to_le_bytes()));
                }
                if class == KEY_VALUE_FULL_INFORMATION {
                    expected.resize(offset as usize, 0);
                }
                if class != KEY_VALUE_BASIC_INFORMATION {
                    expected.extend_from_slice(&data);
                }
                for answer in [
                    k.query_value(&wide(&text.to_ascii_uppercase()), class)?,
                    k.enumerate_value(index, class)?,
                    Key::default_answer(&name, 3, data.clone(), class)?,
                ] {
                    assert_eq!(answer.fixed, fixed);
                    assert_eq!(answer.bytes, expected);
                }
            }
        }
        Ok(())
    }

    /// regshare.c 的 order、spell_other、spell_again：值多的时候也按写入次序列，改值保留原名，删了再写排末尾。
    /// 另用原来的 names::key 对照非 ASCII、孤立代理项和带零的名字，不推断真机对这些名字的大小写规则。
    #[test]
    fn many_values_keep_order_and_spelling() -> Result<(), Status> {
        let r = Registry::new(USER);
        let key = open(&r, None, r"\Registry\Machine\Software")?;
        let mut names: Vec<_> = (0..257).map(|i| wide(&format!("Value{i}"))).collect();
        names.extend([vec![], wide("ſigma"), wide("ß"), vec![0xd800, 0, 97], wide(&"é".repeat(65))]);
        for (i, name) in names.iter().enumerate() {
            r.set_value(&key, name, 4, &(i as u32).to_le_bytes())?;
            assert_eq!(key.value(&fold(name))?, (4, (i as u32).to_le_bytes().to_vec()));
        }
        for name in &names {
            r.set_value(&key, &fold(name), 3, &[42])?;
        }
        for i in [0, 128, 261, 31] {
            let name = fold(&names.remove(i));
            r.delete_value(&key, &name)?;
            assert_eq!(key.value(&name), Err(Status::OBJECT_NAME_NOT_FOUND));
            r.set_value(&key, &name, 3, &[42])?;
            names.push(name);
        }
        for (i, name) in names.iter().enumerate() {
            let answer = value_answer(name, 3, &[42], KEY_VALUE_FULL_INFORMATION, usize::MAX);
            assert_eq!(key.enumerate_value(i, 1)?.bytes, answer.bytes);
            assert_eq!(key.query_value(&fold(name), 1)?.bytes, answer.bytes);
        }
        for name in names.iter().rev() {
            r.delete_value(&key, name)?;
        }
        assert_eq!(key.enumerate_value(0, 0).unwrap_err(), Status::NO_MORE_ENTRIES);
        Ok(())
    }

    /// ADR 0262、0318：种子、删改、压成树再展开。另一把键完全由程序写，走没有种子值的那条路。
    #[test]
    fn many_values_come_back_from_tree() -> Result<(), Status> {
        let path = r"\Registry\Machine\Software\Settings";
        let first = Registry::new(USER);
        let (key, _) = first.create(None, &wide(path), &[], 0, 0)?;
        for i in 0..200 {
            key.set_value(&wide(&format!("Item{i}")), 3, &[i])?;
        }
        let seed = Arc::new(first.to_seed());
        let seeded = || {
            let r = Registry::new(USER);
            assert!(r.attach_seed(seed.clone(), 1));
            r
        };
        let r = seeded();
        let key = open(&r, None, path)?;
        let (added, _) = r.create(Some(&key), &wide("Added"), &[], 0, 0)?;
        for i in 0..200 {
            let name = wide(&format!("ITEM{i}"));
            if i % 3 == 0 {
                r.delete_value(&key, &name)?;
            } else {
                r.set_value(&key, &name, 3, &[i, i])?;
            }
            r.set_value(&added, &name, 3, &[i])?;
        }
        let reopened = seeded();
        reopened.lay_tree(Arc::new(r.tree(&seeded(), false)), 0);
        let restored = open(&reopened, None, path)?;
        let child = open(&reopened, Some(&restored), "Added")?;
        for (item, count, data) in [(&restored, 133, 2), (&child, 200, 1)] {
            let full = item.query_key(KEY_FULL_INFORMATION)?;
            assert_eq!([32, 36, 40].map(|i| word(&full.bytes, i)), [count, 14, data]);
        }
        for i in 0..200 {
            let name = wide(&format!("item{i}"));
            assert_eq!(restored.value(&name), key.value(&name));
            assert_eq!(child.value(&name)?, (3, vec![i]));
        }
        Ok(())
    }

    /// ADR 0348：换整张字体表后查不到旧名字。同名的项只换数据。
    #[test]
    fn many_values_after_font_refresh() -> Result<(), Status> {
        let r = Registry::new(USER);
        let key = open(&r, None, r"\Registry")?;
        key.fill((0..100).map(|i| (wide(&format!("Older{i}")), 3, vec![i; 3])).collect());
        let before = key.query_key(KEY_FULL_INFORMATION)?;
        assert_eq!((word(&before.bytes, 36), word(&before.bytes, 40)), (14, 3));
        let mut new: Vec<_> = (0..100).map(|i| (wide(&format!("New{i}")), 3, vec![i])).collect();
        new.push((wide("NEW71"), 3, vec![9]));
        key.refresh_fonts(new);
        let after = key.query_key(KEY_CACHED_INFORMATION)?;
        assert_eq!((word(&after.bytes, 24), word(&after.bytes, 28)), (10, 1));
        assert_eq!(key.value(&wide("Older99")), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(key.value(&wide("new71"))?, (3, vec![9]));
        assert_eq!(key.enumerate_value(100, 0).unwrap_err(), Status::NO_MORE_ENTRIES);
        Ok(())
    }

    /// ADR 0198 的大小写比较沿用 names::key，包括原来对非 ASCII 和孤立代理项的处理。
    /// 这里只守住原结果，不推断真 Windows 对这些名字的规则。
    #[test]
    fn value_names_compare_like_keys() {
        let units = (0..128).chain([0xdf, 0xe9, 0xc9, 0x131, 0x17f, 0x4e00, 0xd800, 0xdc00, 0xff41]);
        for x in units.clone() {
            for y in units.clone() {
                let (a, b) = ([65, x, 0], [97, y, 0]);
                assert_eq!(same_name(&a, &b), fold(&a) == fold(&b));
                assert!(!same_name(&a, &b[..2]));
            }
        }
    }

    /// ADR 0198、0200：长度不够时也报整个大小。用大值核对预查没有给正文留空间。
    #[test]
    fn short_value_queries_only_reserve_the_header() -> Result<(), Status> {
        let r = Registry::new(USER);
        let (key, _) = r.create(None, &wide(r"\Registry\Machine\Software\K"), &[], 0, REG_OPTION_VOLATILE)?;
        let name = wide("abc");
        let size = 256 * 1024;
        key.set_value(&name, 3, &vec![0x55; size])?;
        for (class, fixed, need) in [(0, 12, 18), (1, 20, 32 + size), (2, 12, 12 + size)] {
            for limit in [0, fixed - 1, fixed, need - 1] {
                let by_name = key.query_value_for_buffer(&name, class, limit)?;
                assert_eq!(by_name, key.enumerate_value_for_buffer(0, class, limit)?);
                let written = if limit < fixed { 0 } else { fixed };
                assert_eq!((by_name.fixed, by_name.need), (fixed, need));
                assert_eq!((by_name.bytes.len(), by_name.bytes.capacity()), (written, written));
            }
        }
        assert_eq!(key.query_value_for_buffer(&[], 2, 0), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(key.enumerate_value_for_buffer(1, 2, 0), Err(Status::NO_MORE_ENTRIES));
        assert_eq!(key.enumerate_value_for_buffer(1, 99, 0), Err(Status::INVALID_PARAMETER));
        key.delete()?;
        assert_eq!(key.query_value_for_buffer(&name, 2, 0), Err(Status::KEY_DELETED));
        Ok(())
    }

    /// ADR 0198、0200：先问长度、再读。长值的短答只留头，不能按数据长度或程序报的容量分配。
    #[test]
    fn short_value_answers_do_not_hold_the_data() -> Result<(), Status> {
        let r = Registry::new(USER);
        let (k, _) = r.create(None, &wide(r"\Registry\Machine\Software\K"), &[], 0, REG_OPTION_VOLATILE)?;
        let name = wide("值🎨");
        let data = vec![0xa5; 1024 * 1024];
        k.set_value(&name, 3, &data)?;
        for (class, fixed, need) in [(0, 12, 18), (1, 20, 32 + data.len()), (2, 12, 12 + data.len())] {
            let full = k.query_value(&name, class)?;
            assert_eq!(full.bytes.len(), need);
            if class != 2 {
                assert_eq!(full.bytes[fixed..fixed + 6], bytes(&name));
            }
            if class != 0 {
                assert_eq!(full.bytes[need - data.len()..], data);
            }
            for (room, written) in [(0, 0), (fixed - 1, 0), (fixed, fixed), (need - 1, fixed), (need, need)] {
                let answer = k.query_value_for_buffer(&name, class, room)?;
                assert_eq!(answer, k.enumerate_value_for_buffer(0, class, room)?);
                assert_eq!(answer.need, need);
                assert_eq!(answer.bytes.capacity(), written);
                assert_eq!(answer.bytes, full.bytes[..written]);
                assert_eq!(answer.for_buffer(room), full.for_buffer(room));
            }
        }
        Ok(())
    }

    /// NtQueryValueKey/empty：没有数据时，刚好放下第 2 类的头就成功。空名字的第 0 类也一样。
    #[test]
    fn value_without_a_tail_fits_exactly() -> Result<(), Status> {
        let r = Registry::new(USER);
        let (k, _) = r.create(None, &wide(r"\Registry\Machine\Software\K"), &[], 0, REG_OPTION_VOLATILE)?;
        k.set_value(&[], 1, &[])?;
        for class in [0, 2] {
            let answer = k.query_value_for_buffer(&[], class, 12)?;
            assert_eq!(answer.for_buffer(12), (answer.bytes.as_slice(), Status::SUCCESS));
            assert_eq!(answer.bytes, [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        }
        Ok(())
    }

    fn word(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    /// ADR 0200：改名后仍按当前名字报全长。短答不能为键名或类名留整份空间。
    #[test]
    fn short_key_answers_follow_a_rename() -> Result<(), Status> {
        let r = Registry::new(USER);
        let parent = open(&r, None, r"\Registry\Machine\Software")?;
        let (key, _) = r.create(Some(&parent), &wide("A"), &wide("Kc"), 0, REG_OPTION_VOLATILE)?;
        for length in [127, 128] {
            let name = wide(&"名".repeat(length));
            key.rename_at(&name, now(), Pending::Local)?;
            for (class, fixed) in [(KEY_BASIC_INFORMATION, 16), (KEY_NODE_INFORMATION, 24)] {
                let full = key.query_key(class)?;
                let end = fixed + name.len() * 2;
                let need = if class == KEY_NODE_INFORMATION { end.next_multiple_of(4) + 4 } else { end };
                assert_eq!(full.need, need);
                assert_eq!(full.bytes[fixed..end], bytes(&name));
                if class == KEY_NODE_INFORMATION {
                    assert_eq!(word(&full.bytes, 12) as usize, need - 4);
                    assert_eq!(full.bytes[need - 4..], [b'K', 0, b'c', 0]);
                }
                for (room, written) in [(0, 0), (fixed - 1, 0), (fixed, fixed), (need - 1, fixed), (need, need)] {
                    let answer = key.query_key_for_buffer(class, room)?;
                    assert_eq!(answer, parent.enumerate_key_for_buffer(0, class, room)?);
                    assert_eq!(answer.need, need);
                    assert_eq!(answer.bytes.capacity(), written);
                    assert_eq!(answer.bytes, full.bytes[..written]);
                    assert_eq!(answer.for_buffer(room), full.for_buffer(room));
                }
            }
        }
        key.delete()?;
        assert_eq!(key.query_key_for_buffer(0, 0), Err(Status::KEY_DELETED));
        assert_eq!(parent.enumerate_key_for_buffer(0, 1, 0), Err(Status::NO_MORE_ENTRIES));
        Ok(())
    }

    /// ADR 0200、RegRenameKey：父键改名后，从原子键句柄查的也应是新路径。
    /// 对照完整答案，短答只留能交的头。改名跨过原来预留的 256 个单元。
    #[test]
    fn key_path_after_parent_rename() -> Result<(), Status> {
        let r = Registry::new(USER);
        let root = open(&r, None, r"\Registry\Machine\Software")?;
        let (parent, _) = r.create(Some(&root), &wide("p"), &[], 0, 0)?;
        let (child, _) = r.create(Some(&parent), &wide("子📁"), &[], 0, 0)?;
        for length in [226, 225, 224, 1] {
            let name = "甲".repeat(length);
            parent.rename_at(&wide(&name), now(), Pending::Local)?;
            let path = wide(&format!(r"\REGISTRY\MACHINE\SOFTWARE\{name}\子📁"));
            assert_eq!(child.path(), path);
            let full = child.query_key(KEY_NAME_INFORMATION)?;
            let need = 4 + path.len() * 2;
            assert_eq!(full.need, need);
            assert_eq!(word(&full.bytes, 0) as usize, need - 4);
            assert_eq!(full.bytes[4..], bytes(&path));
            for (room, written) in [(0, 0), (3, 0), (4, 4), (5, 4), (need - 1, 4), (need, need)] {
                let answer = child.query_key_for_buffer(KEY_NAME_INFORMATION, room)?;
                assert_eq!(answer.need, need);
                assert_eq!(answer.for_buffer(room), full.for_buffer(room));
                assert_eq!(answer.bytes.capacity(), written);
            }
        }
        child.delete()?;
        assert_eq!(child.query_key_for_buffer(KEY_NAME_INFORMATION, 0), Err(Status::KEY_DELETED));
        Ok(())
    }

    /// q_regenum.h 的 NtQueryKey/full、cached 和 NtEnumerateKey/full。最长值名、数据分属两行，
    /// 把两种查询夹在建索引、扩表、同名改写、删到撤索引和重新加值之间。
    #[test]
    fn value_sizes_follow_edits() -> Result<(), Status> {
        let r = Registry::new(USER);
        let (top, _) = r.create(None, &wide(r"\Registry\Machine\Software\Sizes"), &[], 0, 0)?;
        let (key, _) = r.create(Some(&top), &wide("One"), &[], 0, 0)?;
        let check = |count, name, data| -> Result<(), Status> {
            let cached = key.query_key(KEY_CACHED_INFORMATION)?;
            let full = key.query_key(KEY_FULL_INFORMATION)?;
            assert_eq!(top.enumerate_key(0, KEY_FULL_INFORMATION)?, full);
            for (answer, start) in [(cached, 20), (full, 32)] {
                let fields = [start, start + 4, start + 8].map(|i| word(&answer.bytes, i));
                assert_eq!(fields, [count, name, data]);
            }
            Ok(())
        };
        check(0, 0, 0)?;
        key.set_value(&[], 3, &[0; 7])?;
        check(1, 0, 7)?;
        for i in 1..=31 {
            key.set_value(&wide(&format!("v{i:02}")), 3, &[1])?;
        }
        check(32, 6, 7)?;
        let long = wide("最长😀");
        key.set_value(&long, 3, &[])?;
        check(33, 8, 7)?;
        key.set_value(&wide("V01"), 3, &[0; 11])?;
        check(33, 8, 11)?;
        key.set_value(&wide("V02"), 3, &[1; 11])?;
        key.set_value(&wide("v01"), 3, &[])?;
        check(33, 8, 11)?;
        key.set_value(&wide("v02"), 3, &[2])?;
        check(33, 8, 7)?;
        r.delete_value(&key, &long)?;
        check(32, 6, 7)?;
        r.delete_value(&key, &[])?;
        check(31, 6, 1)?;
        for i in 1..=31 {
            r.delete_value(&key, &wide(&format!("V{i:02}")))?;
            check(31 - i, if i == 31 { 0 } else { 6 }, u32::from(i != 31))?;
        }
        key.fill((0..64).map(|i| (wide(&format!("old{i}")), 3, vec![0; i])).collect());
        check(64, 10, 63)
    }

    /// q_regenum.h 的 /full、/cached 都问最长名字的字节数。让最长名字和最长类名分属两把键，
    /// 改名和删除后再查。ß 的大写能展开，补充平面的字占两个 UTF-16 单元。
    #[test]
    fn key_sizes_follow_renames_and_deletions() {
        let r = Registry::new(USER);
        let (top, _) = r.create(None, &wide(r"\Registry\Machine\Software\Sizes"), &[], 0, 0).unwrap();
        let (key, _) = r.create(Some(&top), &wide("表😀"), &wide("类"), 0, 0).unwrap();
        let check = |count, name, class| {
            let full = key.query_key(KEY_FULL_INFORMATION).unwrap();
            let listed = top.enumerate_key(0, KEY_FULL_INFORMATION).unwrap();
            assert_eq!(listed.bytes, full.bytes);
            assert_eq!(&full.bytes[44..], &bytes(&wide("类")));
            let fields = |b: &[u8], start| [word(b, start), word(b, start + 4), word(b, start + 8)];
            assert_eq!(fields(&full.bytes, 20), [count, name, class]);
            let cached = key.query_key(KEY_CACHED_INFORMATION).unwrap();
            assert_eq!(fields(&cached.bytes, 12), [count, name, 0]);
            assert_eq!(word(&cached.bytes, 32), 6);
        };
        check(0, 0, 0);
        let (a, _) = r.create(Some(&key), &wide("ß😀中"), &[], 0, 0).unwrap();
        let (b, _) = r.create(Some(&key), &wide("ab"), &wide("分类😀"), 0, 0).unwrap();
        check(2, 8, 8);
        r.rename(&a, &wide("X")).unwrap();
        check(2, 4, 8);
        r.rename(&a, &wide("éß😀xyz")).unwrap();
        check(2, 14, 8);
        b.delete().unwrap();
        check(1, 14, 0);
        a.delete().unwrap();
        check(0, 0, 0);
    }

    /// ADR 0200：第 4 类只要名字，第 2 类还要类名。长串只对照原有内存树，不推定系统能建多长。
    #[test]
    fn key_sizes_keep_full_lengths_and_ties() -> Result<(), Status> {
        let r = Registry::new(USER);
        let (parent, _) = r.create(None, &wide(r"\Registry\Machine\Software\Lengths"), &[], 0, 0)?;
        let check = |name: u32, class: u32| -> Result<(), Status> {
            for _ in 0..2 {
                let cached = parent.query_key(KEY_CACHED_INFORMATION)?;
                assert_eq!(word(&cached.bytes, 16), 2 * name);
                let full = parent.query_key(KEY_FULL_INFORMATION)?;
                assert_eq!((word(&full.bytes, 24), word(&full.bytes, 28)), (2 * name, 2 * class));
            }
            Ok(())
        };
        let make = |c: u16, n, k| r.create(Some(&parent), &vec![c; n], &vec![c; k], 0, 0);
        let (a, _) = make(65, 254, 254)?;
        check(254, 254)?;
        let (b, _) = make(66, 255, 257)?;
        let (c, _) = make(67, 255, 255)?;
        check(255, 257)?;
        assert_eq!(r.rename(&a, &vec![66; 255]), Err(Status::ACCESS_DENIED));
        check(255, 257)?;
        r.delete(&b)?;
        check(255, 255)?;
        r.rename(&c, &vec![67; 300])?;
        check(300, 255)?;
        r.rename(&c, &wide("短"))?;
        check(254, 255)?;
        r.delete(&c)?;
        check(254, 254)?;
        r.delete(&a)?;
        check(0, 0)
    }

    /// q_regenum.h 的 basic、node 只要名字、类名和时间。ADR 0262：不该为列名字把下层也建出来。
    #[test]
    fn listing_names_keeps_seed_contents_deferred() -> Result<(), Status> {
        let path = r"\Registry\Machine\Software\Classes";
        let source = Registry::new(USER);
        let (top, _) = source.create(None, &wide(path), &[], 0, 0)?;
        let (child, _) = source.create(Some(&top), &wide("A"), &[], 0, 0)?;
        child.set_value(&[], 3, &[7; 128])?;
        source.create(Some(&child), &wide("deep"), &[], 0, 0)?;
        let r = Registry::new(USER);
        assert!(r.attach_seed(Arc::new(source.to_seed()), 77));
        let parent = open(&r, None, path)?;
        let key = parent.child(&wide("a"))?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        for class in [KEY_BASIC_INFORMATION, KEY_NODE_INFORMATION] {
            for room in [0, 16, 24, 26] {
                let answer = parent.enumerate_key_for_buffer(0, class, room)?;
                assert_eq!(answer, key.query_key_for_buffer(class, room)?);
                if !answer.bytes.is_empty() {
                    assert_eq!(&answer.bytes[..8], &77u64.to_le_bytes());
                }
                let state = raw_lock(&key);
                assert_eq!((state.values.len(), state.children.len(), state.seed.is_some()), (0, 0, true));
            }
        }
        let full = parent.enumerate_key(0, KEY_FULL_INFORMATION)?;
        assert_eq!((word(&full.bytes, 20), word(&full.bytes, 32)), (1, 1));
        assert_eq!(key.query_value(&[], KEY_VALUE_PARTIAL_INFORMATION)?.bytes[12..], [7; 128]);
        assert!(key.child(&wide("deep"))?.is_some());
        Ok(())
    }

    /// ADR 0318：种子里改过的和另建的都用改动树的时间。列名后再存一次，和先展开再存的逐字节比。
    #[test]
    fn listing_names_preserves_overlay_times_and_classes() -> Result<(), Status> {
        let path = r"\Registry\Machine\Software\List";
        let source = Registry::new(USER);
        let (top, _) = source.create(None, &wide(path), &[], 0, 0)?;
        let (original, _) = source.create(Some(&top), &wide("b"), &[], 0, 0)?;
        source.create(Some(&original), &wide("deep"), &[], 0, 0)?;
        let seed = Arc::new(source.to_seed());
        let seeded = || {
            let r = Registry::new(USER);
            assert!(r.attach_seed(seed.clone(), 77));
            r
        };
        let changed = seeded();
        let top = open(&changed, None, path)?;
        let b = open(&changed, Some(&top), "B")?;
        let (a, _) = changed.create(Some(&top), &wide("A"), &wide("类😀"), 0, 0)?;
        for (key, time) in [(&a, 81), (&b, 82)] {
            changed.set_value(key, &[], 3, &[4])?;
            changed.set_written(key, time)?;
        }
        changed.set_written(&changed.root, 83)?;
        let r = seeded();
        r.lay_tree(Arc::new(changed.tree(&seeded(), false)), 0);
        assert_eq!(r.root.query_key(0)?, changed.root.query_key(0)?);
        let parent = open(&r, None, path)?;
        for (index, expected) in [a, b].iter().enumerate() {
            for class in [KEY_BASIC_INFORMATION, KEY_NODE_INFORMATION] {
                let full = expected.query_key(class)?;
                for room in 0..=full.need + 1 {
                    let answer = parent.enumerate_key_for_buffer(index, class, room)?;
                    assert_eq!(answer.need, full.need);
                    assert_eq!(answer.for_buffer(room), full.for_buffer(room));
                }
            }
        }
        for name in ["A", "b"] {
            let key = parent.child(&wide(name))?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
            assert!(raw_lock(&key).seed.is_some());
        }
        let before = r.tree(&seeded(), false);
        for index in 0..2 {
            assert_eq!(parent.enumerate_key(index, 2)?, top.enumerate_key(index, 2)?);
        }
        assert_eq!(r.tree(&seeded(), false), before);
        let deep = open(&r, Some(&parent), r"b\deep")?;
        assert_eq!(&deep.query_key(0)?.bytes[..8], &77u64.to_le_bytes());
        Ok(())
    }

    /// ADR 0200、0318：从种子和改动树一起展开，最长名字来自种子，最长类名来自后来建的键。
    #[test]
    fn key_sizes_include_seed_and_overlay() -> Result<(), Status> {
        let path = r"\Registry\Machine\Software\Sizes";
        let original = Registry::new(USER);
        let (top, _) = original.create(None, &wide(path), &[], 0, 0)?;
        original.create(Some(&top), &wide("ß😀中"), &[], 0, 0)?;
        let seed = Arc::new(original.to_seed());
        let seeded = || {
            let r = Registry::new(USER);
            assert!(r.attach_seed(seed.clone(), 77));
            r
        };
        let changed = seeded();
        let parent = open(&changed, None, path)?;
        changed.create(Some(&parent), &wide("ab"), &wide("类😀"), 0, 0)?;
        let restored = seeded();
        restored.lay_tree(Arc::new(changed.tree(&seeded(), false)), 0);
        let key = open(&restored, None, path)?;
        let cached = key.query_key(KEY_CACHED_INFORMATION)?;
        assert_eq!((word(&cached.bytes, 12), word(&cached.bytes, 16)), (2, 8));
        let full = key.query_key(KEY_FULL_INFORMATION)?;
        assert_eq!((word(&full.bytes, 20), word(&full.bytes, 24), word(&full.bytes, 28)), (2, 8, 6));
        Ok(())
    }

    /// tools/nt-answers/q_regenum.h 一步步照做，答案是 windows/windows-2025.tsv 里的（ADR 0200）
    #[test]
    fn listing_answers_like_windows() {
        let r = Registry::new(USER);
        let software = open(&r, None, &format!("\\Registry\\User\\{USER}\\Software")).unwrap();
        let (k, _) = r.create(Some(&software), &wide("KeainieAnswers"), &[], 0, REG_OPTION_VOLATILE).unwrap();
        k.set_value(&wide("v"), 1, &[]).unwrap();
        k.set_value(&wide("abc"), 4, &[0; 4]).unwrap();
        for (name, class) in [("b", ""), ("A", "Kc"), ("c", "")] {
            r.create(Some(&k), &wide(name), &wide(class), 0, REG_OPTION_VOLATILE).unwrap();
        }
        let a = open(&r, Some(&k), "a").unwrap();
        let (deep, _) = r.create(Some(&a), &wide("deep"), &[], 0, REG_OPTION_VOLATILE).unwrap();
        a.set_value(&wide("x"), 4, &0x1234_5678u32.to_le_bytes()).unwrap();
        k.set_value(&wide("B"), 4, &[0; 4]).unwrap();

        // NtEnumerateKey/order：names=A,b,c end=8000001A（按名字排、不分大小写，不是建的先后）
        let names: Vec<String> = (0..3)
            .map(|i| {
                let b = k.enumerate_key(i, KEY_BASIC_INFORMATION).unwrap().bytes;
                String::from_utf16_lossy(
                    &b[16..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(names, ["A", "b", "c"]);
        assert_eq!(k.enumerate_key(3, 0).unwrap_err(), Status::NO_MORE_ENTRIES); // /past_end
        assert_eq!(deep.enumerate_key(0, 0).unwrap_err(), Status::NO_MORE_ENTRIES); // /no_subkeys
        let basic = k.enumerate_key(0, KEY_BASIC_INFORMATION).unwrap(); // /basic：need=12 title=0 name_len=2
        assert_eq!((basic.bytes.len(), basic.fixed, word(&basic.bytes, 8), word(&basic.bytes, 12)), (0x12, 16, 0, 2));
        let node = k.enumerate_key(0, KEY_NODE_INFORMATION).unwrap(); // /node：need=20 class_offset=1c class_len=4 name_len=2 gap=0
        assert_eq!(
            (node.bytes.len(), node.fixed, word(&node.bytes, 12), word(&node.bytes, 16), word(&node.bytes, 20)),
            (0x20, 24, 0x1c, 4, 2)
        );
        assert_eq!(&node.bytes[24..], [b'A', 0, 0, 0, b'K', 0, b'c', 0]);
        let full = k.enumerate_key(0, KEY_FULL_INFORMATION).unwrap();
        // /full：need=30 class_offset=2c class_len=4 subkeys=1 max_name=8 max_class=0 values=1 max_value_name=2 max_data=4
        let fields: Vec<u32> = (12..44).step_by(4).map(|at| word(&full.bytes, at)).collect();
        assert_eq!((full.bytes.len(), full.fixed, fields), (0x30, 44, vec![0x2c, 4, 1, 8, 0, 1, 2, 4]));
        assert_eq!(k.enumerate_key(0, KEY_NAME_INFORMATION).unwrap_err(), Status::INVALID_PARAMETER); // /name_class
        assert_eq!(k.enumerate_key(0, 99).unwrap_err(), Status::INVALID_PARAMETER); // /bad_class

        // NtEnumerateValueKey/order：names=v,abc,B（写的先后）
        let values: Vec<u32> = (0..3).map(|i| word(&k.enumerate_value(i, 0).unwrap().bytes, 8)).collect();
        assert_eq!(values, [2, 6, 2]);
        assert_eq!(k.enumerate_value(3, 0).unwrap_err(), Status::NO_MORE_ENTRIES);
        assert_eq!(deep.enumerate_value(0, 1).unwrap_err(), Status::NO_MORE_ENTRIES); // /no_values
        let full = a.enumerate_value(0, KEY_VALUE_FULL_INFORMATION).unwrap(); // /full：need=1c data_offset=18
        assert_eq!((full.bytes.len(), word(&full.bytes, 8), word(&full.bytes, 0x18)), (0x1c, 0x18, 0x1234_5678));

        // NtQueryKey/basic：need=2c name_len=1c，名字只是自己这一段
        let me = k.query_key(KEY_BASIC_INFORMATION).unwrap();
        assert_eq!((me.bytes.len(), word(&me.bytes, 12)), (0x2c, 0x1c));
        // /full：class_offset=ffffffff class_len=0 subkeys=3 max_name=2 max_class=4 values=3 max_value_name=6 max_data=4
        let full = k.query_key(KEY_FULL_INFORMATION).unwrap();
        let fields: Vec<u32> = (12..44).step_by(4).map(|at| word(&full.bytes, at)).collect();
        assert_eq!((full.bytes.len(), fields), (0x2c, vec![0xffff_ffff, 0, 3, 2, 4, 3, 6, 4]));
        // /name：\REGISTRY\USER\S-1-5-…，实际要多长是 4 加名字多长
        let path = k.query_key(KEY_NAME_INFORMATION).unwrap();
        let text: Vec<u16> = path.bytes[4..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!((path.fixed, word(&path.bytes, 0) as usize + 4), (4, path.bytes.len()));
        assert!(String::from_utf16_lossy(&text).starts_with("\\REGISTRY\\USER\\S-1-5-"));
        assert_eq!(query_key_access(KEY_NAME_INFORMATION), 0); // /set_access_only_name 答成功
        assert_eq!(query_key_access(KEY_BASIC_INFORMATION), KEY_QUERY_VALUE); // /set_access_only_basic、/enumerate_access_only 答 C0000022
        assert_eq!(k.query_key(99).unwrap_err(), Status::INVALID_PARAMETER);
        assert_eq!(k.query_key(9).unwrap_err(), Status::INVALID_PARAMETER); // /other_classes 的 9
        let after_sid = String::from_utf16_lossy(&text);
        assert!(after_sid.ends_with("\\SOFTWARE\\KeainieAnswers"), "{after_sid}");
        // /cached：need=28 subkeys=3 max_name=2 values=3 max_value_name=6 max_data=4 name_len=1c tail=0
        let cached = k.query_key(KEY_CACHED_INFORMATION).unwrap();
        let fields: Vec<u32> = (8..40).step_by(4).map(|at| word(&cached.bytes, at)).collect();
        assert_eq!((cached.bytes.len(), cached.fixed, fields), (0x28, 0x28, vec![0, 3, 2, 3, 6, 4, 0x1c, 0]));
        // /class_5～8：c 字节第二个是 1（易失的键）；4 字节的 0
        assert_eq!(k.query_key(5).unwrap().bytes, [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        for class in 6..=8 {
            assert_eq!(k.query_key(class).unwrap().bytes, [0; 4]);
        }
        assert_eq!(query_key_access(7), 0);
        assert_eq!(query_key_access(4), KEY_QUERY_VALUE);
        assert_eq!(k.enumerate_key(0, KEY_CACHED_INFORMATION).unwrap_err(), Status::INVALID_PARAMETER);
        // NtEnumerateKey/other_classes
    }

    /// probe.c 的 `q_open_key_ex`
    #[test]
    fn open_key_ex_answers_like_windows() {
        let r = Registry::new(USER);
        let software = open(&r, None, &format!("\\REGISTRY\\user\\{USER}\\Software")).unwrap();
        let at = Some(&software);
        assert_eq!(open(&r, at, "KeainieAnswers").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // /missing
        let (k, _) = r.create(at, &wide("KeainieAnswers"), &[], 0, REG_OPTION_VOLATILE).unwrap();
        assert!(open(&r, at, "KeainieAnswers").is_ok()); // /ok
        assert_eq!(check_open_options(REG_OPTION_OPEN_LINK), Ok(())); // /open_link_on_plain_key
        assert!(r.open(at, &wide("KeainieAnswers"), 0).is_ok());
        assert_eq!(check_open_options(REG_OPTION_VOLATILE), Err(Status::INVALID_PARAMETER_4)); // /volatile_option
        assert_eq!(check_open_options(0x1000), Err(Status::INVALID_PARAMETER_4)); // /bad_options
        assert_eq!(open(&r, at, "KeainieAnswers\\x\\y").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // /missing_parent
        assert!(Arc::ptr_eq(&open(&r, at, "KeainieAnswers\\").unwrap(), &k)); // /trailing_slash
        assert!(Arc::ptr_eq(&open(&r, Some(&k), "").unwrap(), &k)); // /empty_name_with_root
        let (link, _) =
            r.create(Some(&k), &wide("link"), &[], 0, REG_OPTION_VOLATILE | REG_OPTION_CREATE_LINK).unwrap(); // /make_link
        assert_eq!(open(&r, Some(&k), "link").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // /link_without_target、/link_itself
        let itself = r.open(Some(&k), &wide("link"), OBJ_OPENLINK).unwrap(); // /link_itself_with_attribute、/link_attribute_only
        assert!(Arc::ptr_eq(&itself, &link));
        assert_eq!(k.delete().unwrap_err(), Status::CANNOT_DELETE);
        link.delete().unwrap();
        k.delete().unwrap();
        assert!(open(&r, None, "\\Registry\\Machine").is_ok()); // /machine
        assert_eq!(open(&r, None, "\\Registry\\KeainieMissing").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // /registry_missing
        assert_eq!(open(&r, None, "Registry\\Machine").unwrap_err(), Status::OBJECT_PATH_SYNTAX_BAD);
        // /relative_without_root
    }

    #[test]
    fn access_follows_the_documents() {
        assert_eq!(specific_access(KEY_READ), 0x2_0019);
        assert_eq!(specific_access(0x8000_0000), KEY_READ);
        assert_eq!(specific_access(0x4000_0000), 0x2_0006);
        assert_eq!(specific_access(MAXIMUM_ALLOWED), KEY_ALL_ACCESS);
        // 要 32 位视图的那一位不算权限
        assert_eq!(specific_access(KEY_ALL_ACCESS | 0x200), KEY_ALL_ACCESS);
    }

    /// keyapc.c：从键先变，主键再变，状态只写一回。通知里还能再查主键。
    #[test]
    fn notify_apc_once_across_two_keys() {
        let registry = Registry::new("S-1");
        let make = |path: &str| registry.create(None, &wide(path), &[], 0, 0).unwrap().0;
        let mine = make(r"\Registry\User\Mine");
        let other = make(r"\Registry\Machine\Both");
        let open = OpenKey::new(mine.clone(), 0);
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let got = count.clone();
        let key = other.clone();
        let apc = NotifyApc(Arc::new(move |status| {
            assert_eq!(status, Status::SUCCESS);
            let _ = key.path();
            got.fetch_add(1, Ordering::Relaxed);
        }));
        let event = Arc::new(crate::Event::default());
        open.notify(
            Some(Arc::new(OpenKey::new(other.clone(), 0))),
            None,
            REG_NOTIFY_CHANGE_LAST_SET,
            false,
            event.clone(),
            Some(apc),
        )
        .unwrap();
        other.set_value(&wide("v"), 4, &[1]).unwrap();
        assert!(event.is_set());
        mine.set_value(&wide("v"), 4, &[2]).unwrap();
        assert_eq!(count.load(Ordering::Relaxed), 1);
    }

    /// 两把键一起等（tools/nt-answers/hkcr.c 的 watch_*，NtNotifyChangeMultipleKeys）：哪边变都响，一回只响一次；
    /// 没人等的时候变的，主的那把记着，附带的那把不记；关了主的，等着的响；同一个事件再登记，原来那份不再算
    #[test]
    fn two_keys_are_watched_as_one() {
        use crate::Event;
        let registry = Registry::new("S-1");
        let make = |path: &str| registry.create(None, &wide(path), &[], 0, 0).unwrap().0;
        // 一把用户的、一把机器的
        let (mine, machine) = (make(r"\Registry\User\Mine"), make(r"\Registry\Machine\Both"));
        let event = Arc::new(Event::new(true, false));
        let open = OpenKey::new(mine.clone(), 0);
        let arm = |tree| {
            let other = Arc::new(OpenKey::new(machine.clone(), 0));
            open.watch_both(other, None, REG_NOTIFY_CHANGE_LAST_SET, tree, event.clone()).unwrap();
        };
        let rang = || event.take();
        let count = std::cell::Cell::new(0u32);
        let write = |key: &Arc<Key>| {
            count.set(count.get() + 1);
            key.set_value(&wide("v"), 4, &count.get().to_le_bytes()).unwrap();
        };
        // watch_again_0..3
        arm(false);
        for key in [&machine, &mine, &machine, &mine] {
            write(key);
            assert!(rang());
            arm(false);
            assert!(!rang());
        }
        // watch_between_1、2：附带的响了以后主的再变，不响，记着
        write(&machine);
        assert!(rang());
        write(&mine);
        assert!(!rang());
        arm(false);
        assert!(rang());
        // watch_between_3、4：主的响了以后附带的再变，不响也不记
        arm(false);
        write(&mine);
        assert!(rang());
        write(&machine);
        assert!(!rang());
        arm(false);
        assert!(!rang());
        // 没响又登记几回，只响一次；另一边不留一堆等着的
        (0..5).for_each(|_| arm(false));
        write(&machine);
        assert!(rang());
        write(&machine);
        assert!(!rang());
        assert!(lock(&machine).watches.len() <= 1);
        // 关了主的：响，附带的也不等了
        arm(false);
        rang();
        arm(false);
        drop(open);
        assert!(rang());
        write(&machine);
        assert!(!rang());
        assert!(lock(&machine).watches.is_empty() && lock(&mine).watches.is_empty());
    }

    /// 真 Windows 的 Window/notify_*：条件照这次打开头一回的，没人等的时候变的记着、下一次等马上响，句柄关了等着的响
    #[test]
    fn watches_follow_windows() {
        let r = Registry::new(USER);
        let software = open(&r, None, &format!("\\Registry\\User\\{USER}\\Software")).unwrap();
        let make =
            |under: &Arc<Key>, name: &str| r.create(Some(under), &wide(name), &[], 0, REG_OPTION_VOLATILE).unwrap().0;
        let k = make(&software, "KeainieWatch");
        let sub = make(&k, "sub");
        let open = || OpenKey::new(k.clone(), 0);
        let wait = |from: &OpenKey, filter: u32, tree: bool| {
            let event = Arc::new(crate::Event::new(false, false));
            from.watch(None, filter, tree, event.clone()).unwrap();
            event
        };
        let first = open();
        // 只等名字：改值不响，多一把键响；响过一次就完了
        let e = wait(&first, REG_NOTIFY_CHANGE_NAME, false);
        k.set_value(&wide("v"), 4, &[0; 4]).unwrap();
        assert!(!e.is_set());
        make(&k, "another");
        assert!(e.is_set());
        // 写的和原来一模一样的不算变：不响，不动修改时间，也不换名字的大小写
        let second = open();
        let e = wait(&second, REG_NOTIFY_CHANGE_LAST_SET, false);
        lock(&k).written = 7;
        k.set_value(&wide("V"), 4, &[0; 4]).unwrap();
        assert!(!e.is_set() && lock(&k).values[0].name == wide("v"));
        assert_eq!(lock(&k).written, 7);
        k.set_value(&wide("v"), 3, &[0; 4]).unwrap();
        assert!(e.is_set());
        // 没人等着时又变了：下一次等马上响，再等就不响了；条件还是头一回的，这回给的不算
        make(&k, "third");
        assert!(wait(&first, REG_NOTIFY_CHANGE_NAME, false).is_set());
        let e = wait(&first, REG_NOTIFY_CHANGE_LAST_SET, false);
        k.set_value(&wide("v"), 4, &[1; 4]).unwrap();
        assert!(!e.is_set());
        // 另打开一次的自己一份；下面的键变了，只有连下面一起等的响
        let (alone, above) = (open(), open());
        let flat = wait(&alone, REG_NOTIFY_CHANGE_LAST_SET, false);
        let tree = wait(&above, REG_NOTIFY_CHANGE_LAST_SET, true);
        sub.set_value(&wide("v"), 4, &[2; 4]).unwrap();
        assert_eq!((flat.is_set(), tree.is_set()), (false, true));
        drop(alone);
        assert!(flat.is_set() && !e.is_set());
        assert_eq!(lock(&k).watches.len(), 3, "关了的不留在键上");
        // 给的事件先复原，再看有没有记着的
        let manual = Arc::new(crate::Event::new(true, true));
        let third = open();
        third.watch(Some(8), REG_NOTIFY_CHANGE_NAME, false, manual.clone()).unwrap();
        assert!(!manual.is_set());
        // 登记的线程结束了：还等着的响，响过的不再响
        k.abandoned(8);
        assert!(manual.is_set());
        manual.reset();
        k.abandoned(8);
        make(&k, "fourth");
        assert!(!manual.is_set());
        // 一样也不等的收下，不认识的不收
        assert!(!wait(&open(), 0, false).is_set());
        let event = || Arc::new(crate::Event::new(false, false));
        assert_eq!(open().watch(None, 0x100, false, event()), Err(Status::INVALID_PARAMETER));
        k.delete_tree().unwrap();
        assert_eq!(open().watch(None, REG_NOTIFY_CHANGE_NAME, false, event()), Err(Status::KEY_DELETED));
    }

    /// 几条线程拿同一个事件登记（问过真 Windows 2025）：结束的线程只带走自己那份还等着的，响过的、别的线程登记的、
    /// 跟线程没关系的都不算它的
    #[test]
    fn an_ending_thread_takes_only_its_own() {
        let r = Registry::new(USER);
        let k = r.create(None, &wide("\\Registry\\Machine\\Software\\K"), &[], 0, 0).unwrap().0;
        let open = OpenKey::new(k.clone(), 0);
        let event = Arc::new(crate::Event::new(true, false));
        let mut data = 0u32;
        let mut change = || {
            data += 1;
            k.set_value(&wide("v"), 4, &data.to_le_bytes()).unwrap();
        };
        // 头一条线程的那份响过没有、后来那份是谁的（没有是跟线程没关系）
        for (fired, later) in [(true, Some(8)), (true, None), (false, Some(8)), (false, None)] {
            open.watch(Some(4), REG_NOTIFY_CHANGE_LAST_SET, false, event.clone()).unwrap();
            if fired {
                change();
                assert!(event.take());
            }
            open.watch(later, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone()).unwrap();
            k.abandoned(4);
            assert_eq!(event.take(), !fired, "{fired} {later:?}");
            change();
            assert!(event.take(), "后来那份还在等：{fired} {later:?}");
        }
    }

    /// 同一条线程拿同一个事件反复登记、一直没变：只留一份；别的线程的另算一份
    #[test]
    fn waiting_again_with_the_same_event_does_not_pile_up() {
        let r = Registry::new(USER);
        let k = r.create(None, &wide("\\Registry\\Machine\\Software\\K"), &[], 0, 0).unwrap().0;
        let open = OpenKey::new(k.clone(), 0);
        let event = Arc::new(crate::Event::new(true, false));
        for owner in [Some(4), Some(8), None] {
            for _ in 0..100 {
                open.watch(owner, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone()).unwrap();
            }
        }
        let other = Arc::new(crate::Event::new(true, false));
        open.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, other.clone()).unwrap();
        assert_eq!(lock(&k).watches[0].waiting.len(), 4);
        k.set_value(&wide("v"), 4, &[0; 4]).unwrap();
        assert!(event.take() && other.take());
        assert!(lock(&k).watches[0].waiting.is_empty());
    }

    /// 底座自己填的值：读得到，可是监看的不响、没人等时也不记着、修改时间不动；已经有的换成新的
    #[test]
    fn filling_is_not_a_change() {
        let r = Registry::new(USER);
        r.create_fonts_key(0);
        assert!(open(&r, None, FONTS_KEY).is_err(), "上几层没有就不建");
        let (above, _) = r.create(None, &wide("\\Registry\\Machine\\Software\\K"), &[], 0, 0).unwrap();
        let (k, _) = r.create(Some(&above), &wide("Fonts"), &[], 0, 0).unwrap();
        k.set_value(&wide("a"), 1, &[1]).unwrap();
        lock(&k).written = 5;
        let from = OpenKey::new(above.clone(), 0);
        let event = Arc::new(crate::Event::new(true, false));
        from.watch(None, REG_NOTIFY_CHANGE_LAST_SET, true, event.clone()).unwrap();
        k.fill(vec![(wide("A"), 1, vec![2]), (wide("b"), 1, vec![3])]);
        assert!(!event.is_set());
        let (written, values) = {
            let me = lock(&k);
            (me.written, me.values.len())
        };
        assert_eq!((written, values), (5, 2));
        assert_eq!(k.query_value(&wide("a"), 2).unwrap().bytes[12..], [2]);
        k.set_value(&wide("b"), 1, &[4]).unwrap();
        assert!(event.take(), "程序真写的响");
        k.fill(vec![(wide("c"), 1, vec![5])]);
        from.watch(None, REG_NOTIFY_CHANGE_LAST_SET, true, event.clone()).unwrap();
        assert!(!event.is_set(), "没人等着时填的也不记");
        k.delete().unwrap();
        k.fill(vec![(wide("d"), 1, vec![6])]);
        assert_eq!(lock(&k).values.len(), 3);
    }

    /// 环境变量的名字里带 0 的：到 0 为止，截完是空的不算
    #[test]
    fn text_names_end_at_the_first_zero() {
        let r = Registry::new(USER);
        let (k, _) = r.create(None, &wide("\\REGISTRY\\MACHINE\\SOFTWARE\\Env"), &[], 0, 0).unwrap();
        let bytes = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        k.set_value(&wide("nieB\0\0CD"), 1, &bytes("bad\0more")).unwrap();
        k.set_value(&wide("\0"), 1, &bytes("nothing")).unwrap();
        k.set_value(&wide(""), 1, &bytes("default")).unwrap();
        k.set_value(&wide("n"), 4, &[1, 0, 0, 0]).unwrap();
        assert_eq!(k.texts(), [("nieB".to_string(), 1, "bad".to_string())]);
    }
}
