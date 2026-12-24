// SPDX-License-Identifier: LGPL-2.1-or-later
//! 注册表（ADR 0198）：键和值。第一步只放在内存里，进程结束就没了；存盘、读 Wine 前缀里的 `.reg` 以后再做。
//! 一开始有 `\REGISTRY\MACHINE\SOFTWARE`、`\REGISTRY\MACHINE\SYSTEM`、`\REGISTRY\USER\<这个用户的 SID>\SOFTWARE`
//! （查整条路径时照这样写，NtQueryKey/name：Windows Server 2025 答 `\SOFTWARE\KeainieAnswers`，2022 答 `\Software\…`，底座照新的）：
//! Wine 的 kernelbase 打开 `HKEY_CURRENT_USER` 是用 `RtlOpenCurrentUser` 新建（已有就打开）`\Registry\User\<SID>`，
//! 再相对它打开 `Software`。
//!
//! 依据：文档「ZwOpenKeyEx」「ZwCreateKey」「ZwSetValueKey」「ZwQueryValueKey」「ZwDeleteKey」
//! 「KEY_VALUE_PARTIAL_INFORMATION」「KEY_VALUE_BASIC_INFORMATION」「KEY_VALUE_FULL_INFORMATION」
//! 「Registry Key Security and Access Rights」，和 tools/nt-answers/probe.c 的 `q_registry`（题名 NtOpenKey/、NtCreateKey/、
//! NtSetValueKey/、NtQueryValueKey/）、`q_open_key_ex`（NtOpenKeyEx/）两组题，题目名写在规则旁边。

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use crate::handles::{Handle, Handles, Opened};
use crate::names::key as fold;
use crate::{Host, Object, Status};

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
pub(crate) const KEY_WOW64_VIEWS: u32 = 0x300;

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
}

/// 父键手里的一把子键
#[derive(Debug, Clone)]
struct Child {
    /// 名字换成大写的样子（[`fold`]）
    folded: Vec<u16>,
    key: Arc<Key>,
}

#[derive(Debug)]
struct State {
    parent: Weak<Key>,
    /// 按 [`Child::folded`] 排好（列子键的次序，NtEnumerateKey 照它；找子键用二分，ADR 0262）
    children: Vec<Child>,
    values: Vec<Value>,
    /// 存盘时只存不是易失的（文档「ZwCreateKey」的 REG_OPTION_VOLATILE）；查键第 5 类也写它（ADR 0200）
    volatile: bool,
    link: bool,
    deleted: bool,
    /// 最后写的时间（文档「KEY_BASIC_INFORMATION」的 LastWriteTime，从 1601 年起的 100 纳秒数）：建的时候、写值、建子键时改
    written: u64,
    /// 谁在等它变（NtNotifyChangeKey）
    watches: Vec<Watch>,
    /// 种子里对应的那把键，还没展开（ADR 0262，[`lock`]）
    seed: Option<Seed>,
}

/// 等什么变（文档「RegNotifyChangeKeyValue」的 dwNotifyFilter）
pub const REG_NOTIFY_CHANGE_NAME: u32 = 0x1;
pub const REG_NOTIFY_CHANGE_ATTRIBUTES: u32 = 0x2;
pub const REG_NOTIFY_CHANGE_LAST_SET: u32 = 0x4;
pub const REG_NOTIFY_CHANGE_SECURITY: u32 = 0x8;
/// 这条线程结束了也接着等（Windows 8 起）
pub const REG_NOTIFY_THREAD_AGNOSTIC: u32 = 0x1000_0000;
const NOTIFY_FILTERS: u32 =
    REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_ATTRIBUTES | REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_SECURITY;

/// 从一个句柄监看这把键（文档「RegNotifyChangeKeyValue」）。等什么、下面的算不算照这个句柄头一回要的，后来再要的改不了；
/// 每回等响一次就没了，没人等着时变的记着，下一回一要就响（真 Windows 的 Window/notify_name、notify_value、notify_tree、notify_close）
#[derive(Debug)]
struct Watch {
    /// 从哪个句柄等的：那个句柄关了，等着的都响（[`Key::closed`]）
    handle: Handle,
    filter: u32,
    /// 下面的键变了也算
    tree: bool,
    /// 等着的
    events: Vec<Arc<crate::Event>>,
    /// 没人等着时变过
    changed: bool,
}

impl Watch {
    /// 变了：等着的拿出来（放开锁再触发），没人等着就记下
    fn fire(&mut self) -> Vec<Arc<crate::Event>> {
        self.changed = self.events.is_empty();
        std::mem::take(&mut self.events)
    }
}

/// 种子（[`crate::seed`]）里的一把键：整串字节和它在里面的位置
#[derive(Debug, Clone)]
struct Seed {
    bytes: Arc<[u8]>,
    at: usize,
}

#[derive(Debug)]
struct Value {
    name: Vec<u16>,
    kind: u32,
    data: Vec<u8>,
}

impl Value {
    /// 值的三种摆法（文档的三个结构，开头都是序号 0 和类型）：
    /// - 0：名字多长、名字（NtQueryValueKey/basic）；
    /// - 1：数据在哪、数据多长、名字多长、名字，数据放在后面对齐到 8、空隙写 0（/full、/full_name_of_3）；
    /// - 2：数据多长、数据（/partial、/empty）。
    fn answer(&self, class: u32) -> ValueAnswer {
        let name = bytes(&self.name);
        let mut out = Vec::new();
        let mut put = |n: usize| out.extend_from_slice(&(n as u32).to_le_bytes());
        put(0);
        put(self.kind as usize);
        let fixed = match class {
            KEY_VALUE_BASIC_INFORMATION => {
                put(name.len());
                out.extend_from_slice(&name);
                12
            }
            KEY_VALUE_FULL_INFORMATION => {
                let offset = (20 + name.len()).next_multiple_of(8);
                put(offset);
                put(self.data.len());
                put(name.len());
                out.extend_from_slice(&name);
                out.resize(offset, 0);
                out.extend_from_slice(&self.data);
                20
            }
            _ => {
                put(self.data.len());
                out.extend_from_slice(&self.data);
                12
            }
        };
        ValueAnswer { bytes: out, fixed }
    }
}

/// 没有类名时「类名在哪」写的数
const NO_CLASS: usize = 0xffff_ffff;

/// 字变成小端的字节
fn bytes(text: &[u16]) -> Vec<u8> {
    text.iter().flat_map(|unit| unit.to_le_bytes()).collect()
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

/// 读一个值的答案：整个摆好的字节，和最少要多长（放不下这么多是 C0000023，放得下这些但放不下全部是 80000005）。
#[derive(Debug, PartialEq, Eq)]
pub struct ValueAnswer {
    pub bytes: Vec<u8>,
    pub fixed: usize,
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
    // 坏的种子读不出来：当它没有
    let Some(node) = crate::seed::read(&seed.bytes, seed.at) else { return };
    for (name, kind, data) in node.values {
        if !state.values.iter().any(|v| same_name(&v.name, &name)) {
            state.values.push(Value { name, kind, data: data.to_vec() });
        }
    }
    for at in node.children {
        let Some(name) = crate::seed::name(&seed.bytes, at) else { continue };
        let child_seed = Seed { bytes: Arc::clone(&seed.bytes), at };
        let folded = fold(&name);
        match state.children.binary_search_by(|c| c.folded.cmp(&folded)) {
            Ok(found) => {
                let mut child = raw_lock(&state.children[found].key);
                if child.seed.is_none() && !child.deleted {
                    child.seed = Some(child_seed);
                }
            }
            Err(at) => {
                let child = Key::new(&name, &[], key.this.clone(), false, false);
                raw_lock(&child).seed = Some(child_seed);
                state.children.insert(at, Child { folded, key: child });
            }
        }
    }
}

fn same_name(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| x == y || fold(&[x]) == fold(&[y]))
}

/// 挑出要响的响了，答父键。触发事件时拿着这把键的锁：触发只叫醒等着的线程，不碰别的键
fn fire(key: &mut State, which: impl Fn(&Watch) -> bool) -> Option<Arc<Key>> {
    key.watches.iter_mut().filter(|watch| which(watch)).for_each(|watch| ring(&watch.fire()));
    key.parent.upgrade()
}

fn ring(events: &[Arc<crate::Event>]) {
    for event in events {
        event.set();
    }
}

impl Key {
    fn new(name: &[u16], class: &[u16], parent: Weak<Key>, volatile: bool, link: bool) -> Arc<Key> {
        let state = State {
            parent,
            children: Vec::new(),
            values: Vec::new(),
            volatile,
            link,
            deleted: false,
            written: now(),
            watches: Vec::new(),
            seed: None,
        };
        Arc::new_cyclic(|this| Key {
            name: Mutex::new(name.to_vec()),
            this: this.clone(),
            class: class.to_vec(),
            state: Mutex::new(state),
        })
    }

    fn name(&self) -> Vec<u16> {
        self.name.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// `NtRenameKey`（文档「RegRenameKey」）：名字换成 `name`，子键、值、开着的句柄都还是它。父键下已经有叫这个的
    /// （不是它自己）C0000022，`name` 是空的、里面有 `\` 的 C000000D；键删了 C000017C
    pub fn rename(self: &Arc<Self>, name: &[u16]) -> Result<(), Status> {
        if name.is_empty() || name.contains(&BACKSLASH) {
            return Err(Status::INVALID_PARAMETER);
        }
        let parent = {
            let me = lock(self);
            if me.deleted {
                return Err(Status::KEY_DELETED);
            }
            // 根没有父键，改不了
            me.parent.upgrade().ok_or(Status::ACCESS_DENIED)?
        };
        {
            let mut at = lock(&parent);
            let folded = fold(name);
            if at.children.iter().any(|c| c.folded == folded && !Arc::ptr_eq(&c.key, self)) {
                return Err(Status::ACCESS_DENIED);
            }
            // 同时在删的：删完了就不在父键下了
            let old = at.children.iter().position(|c| Arc::ptr_eq(&c.key, self)).ok_or(Status::KEY_DELETED)?;
            at.children.remove(old);
            let place = at.children.partition_point(|c| c.folded < folded);
            at.children.insert(place, Child { folded, key: Arc::clone(self) });
            *self.name.lock().unwrap_or_else(PoisonError::into_inner) = name.to_vec();
            at.written = now();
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
        let folded = fold(name);
        Ok(me.children.binary_search_by(|c| c.folded.cmp(&folded)).ok().map(|at| Arc::clone(&me.children[at].key)))
    }

    /// 是链接、又没说打开链接本身：要跟过去。指向别处的链接还没做（链接的目标是一个值，以后再做），跟不过去，答找不到：
    /// 没写目标的链接照样打开是 C0000034（NtOpenKeyEx/link_without_target），只给选项 REG_OPTION_OPEN_LINK、不给
    /// OBJ_OPENLINK 也是（/link_itself）；给了 OBJ_OPENLINK 就打开链接本身，选项给不给都行（/link_itself_with_attribute、
    /// /link_attribute_only）。
    fn check_link(&self, attributes: u32) -> Result<(), Status> {
        if lock(self).link && attributes & OBJ_OPENLINK == 0 {
            return Err(Status::OBJECT_NAME_NOT_FOUND);
        }
        Ok(())
    }

    /// 等这把键变（`NtNotifyChangeKey`，[`Watch`]）：`filter` 是等什么，`tree` 是下面的键也算，变了就触发 `event`。
    /// 事件先复原：手动重置的反复拿来等，不会一登记就响（Window/notify_manual）。有不认识的位：C000000D；一样也没等的收下（Window/notify_bad）。键删了：C000017C（没问过）
    pub fn watch(&self, handle: Handle, filter: u32, tree: bool, event: Arc<crate::Event>) -> Result<(), Status> {
        let filter = filter & !REG_NOTIFY_THREAD_AGNOSTIC;
        if filter & !NOTIFY_FILTERS != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let now = {
            let mut me = lock(self);
            if me.deleted {
                return Err(Status::KEY_DELETED);
            }
            let at = me.watches.iter().position(|watch| watch.handle == handle).unwrap_or_else(|| {
                me.watches.push(Watch { handle, filter, tree, events: Vec::new(), changed: false });
                me.watches.len() - 1
            });
            let watch = &mut me.watches[at];
            event.reset();
            watch.events.push(event);
            if watch.changed {
                watch.fire()
            } else {
                Vec::new()
            }
        };
        ring(&now);
        Ok(())
    }

    /// 句柄 `handle` 关了：从它等着的都响，不再监看
    pub fn closed(&self, handle: Handle) {
        let gone: Vec<Watch> = lock(self).watches.extract_if(.., |watch| watch.handle == handle).collect();
        gone.iter().for_each(|watch| ring(&watch.events));
    }

    /// 登记 `event` 的线程结束了：还等着的响
    pub fn abandoned(&self, event: &Arc<crate::Event>) {
        let mut waiting = false;
        for watch in &mut lock(self).watches {
            watch.events.retain(|e| {
                let it = Arc::ptr_eq(e, event);
                waiting |= it;
                !it
            });
        }
        if waiting {
            event.set();
        }
    }

    /// 这把键的 `what` 变了：等它的响，等它上面哪把键、连下面一起等的也响。不能拿着哪把键的锁叫：一次只锁一把
    fn changed(&self, what: u32) {
        let mut at = fire(&mut lock(self), |watch| watch.filter & what != 0);
        while let Some(key) = at {
            at = fire(&mut lock(&key), |watch| watch.tree && watch.filter & what != 0);
        }
    }

    /// `NtDeleteValueKey`：没有这个值 C0000034
    pub fn delete_value(&self, name: &[u16]) -> Result<(), Status> {
        {
            let mut me = lock(self);
            if me.deleted {
                return Err(Status::KEY_DELETED);
            }
            let at = me.values.iter().position(|v| same_name(&v.name, name)).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
            me.values.remove(at);
            me.written = now();
        }
        self.changed(REG_NOTIFY_CHANGE_LAST_SET);
        Ok(())
    }

    /// `NtSetValueKey`：有这个名字的值（不分大小写）就换掉，没有就加上。键删了：C000017C（NtSetValueKey/deleted_key）。
    /// 数据可以是空的（NtSetValueKey/empty）。写的和原来一模一样（类型、数据）不算变：监看的不响、修改时间不动、名字的大小写
    /// 也不换（真 Windows 2025：Window/notify_manual 的 changed，tools/ask-windows 问过一遍）
    pub fn set_value(&self, name: &[u16], kind: u32, data: &[u8]) -> Result<(), Status> {
        if self.put_value(name, kind, data)? {
            self.changed(REG_NOTIFY_CHANGE_LAST_SET);
        }
        Ok(())
    }

    /// 写进去，答变没变
    fn put_value(&self, name: &[u16], kind: u32, data: &[u8]) -> Result<bool, Status> {
        let mut me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let value = Value { name: name.to_vec(), kind, data: data.to_vec() };
        match me.values.iter_mut().find(|v| same_name(&v.name, name)) {
            Some(old) if old.kind == kind && old.data == data => return Ok(false),
            Some(old) => *old = value,
            None => me.values.push(value),
        }
        me.written = now();
        Ok(true)
    }

    /// `NtQueryValueKey`：先看查什么（不认识的 C000000D，NtQueryValueKey/bad_class），再找值（没有 C0000034，/missing）。
    /// 摆法见 [`Value::answer`]。
    pub fn query_value(&self, name: &[u16], class: u32) -> Result<ValueAnswer, Status> {
        if class > KEY_VALUE_PARTIAL_INFORMATION {
            return Err(Status::INVALID_PARAMETER);
        }
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let value = me.values.iter().find(|v| same_name(&v.name, name)).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        Ok(value.answer(class))
    }

    /// `NtEnumerateValueKey`：第 `index` 个值，摆法和读值一样（ADR 0200）。
    pub fn enumerate_value(&self, index: usize, class: u32) -> Result<ValueAnswer, Status> {
        if class > KEY_VALUE_PARTIAL_INFORMATION {
            return Err(Status::INVALID_PARAMETER);
        }
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        Ok(me.values.get(index).ok_or(Status::NO_MORE_ENTRIES)?.answer(class))
    }

    /// `NtEnumerateKey`：第 `index` 个子键（ADR 0200）。
    pub fn enumerate_key(&self, index: usize, class: u32) -> Result<ValueAnswer, Status> {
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
        child.information(class, &child.name())
    }

    /// `NtQueryKey`：这把键自己（ADR 0200）。第 3 类是从根起的整条路径（NtQueryKey/name：`\REGISTRY\USER\S-1-5-…`，
    /// 实际要多长是 4 加名字多长）。第 4～8 类见 [`Key::other_information`]；9 往上 C000000D（/other_classes）。
    pub fn query_key(self: &Arc<Self>, class: u32) -> Result<ValueAnswer, Status> {
        match class {
            KEY_BASIC_INFORMATION..=KEY_FULL_INFORMATION => self.information(class, &self.name()),
            KEY_CACHED_INFORMATION..=KEY_LAST_CLASS => self.other_information(class),
            KEY_NAME_INFORMATION => {
                if lock(self).deleted {
                    return Err(Status::KEY_DELETED);
                }
                let path = bytes(&self.path());
                let mut out = (path.len() as u32).to_le_bytes().to_vec();
                out.extend_from_slice(&path);
                Ok(ValueAnswer { bytes: out, fixed: 4 })
            }
            _ => Err(Status::INVALID_PARAMETER),
        }
    }

    /// 第 4～8 类（NtQueryKey/other_classes 的大小：28、c、4、4、4）：
    /// - 4：照文档「KEY_CACHED_INFORMATION」，时间、序号、子键几个、最长子键名、值几个、最长值名、最长数据、名字多长，
    ///   后面 4 个字节写 0，不带名字（/cached：tail=0 after=99）；
    /// - 5：3 个 ULONG，易失的键第二个是 1（/class_5，只问过易失的键；不易失的没问过，写 0）；
    /// - 6、7、8：一个 ULONG，0（/class_6～8；32 位程序查第 7 类答 0x400，底座还不跑 32 位程序）。
    fn other_information(&self, class: u32) -> Result<ValueAnswer, Status> {
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let mut out = Vec::new();
        let mut put = |n: usize| out.extend_from_slice(&(n as u32).to_le_bytes());
        match class {
            KEY_CACHED_INFORMATION => {
                put(me.written as usize);
                put((me.written >> 32) as usize);
                put(0);
                put(me.children.len());
                put(me.children.iter().map(|c| c.key.name().len()).max().unwrap_or(0) * 2);
                put(me.values.len());
                put(me.values.iter().map(|v| v.name.len()).max().unwrap_or(0) * 2);
                put(me.values.iter().map(|v| v.data.len()).max().unwrap_or(0));
                put(self.name().len() * 2);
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
        Ok(ValueAnswer { bytes: out, fixed })
    }

    /// 是不是登记字体文件的那把键（[`FONTS_KEY`]）。先比自己的名字：每打开一把键都要问
    pub fn is_fonts(&self) -> bool {
        let last = wide(FONTS_KEY).rsplit(|&unit| unit == BACKSLASH).next().is_some_and(|l| same_name(l, &self.name()));
        last && same_name(&self.path(), &wide(FONTS_KEY))
    }

    /// 是不是借来的 dwrite 读的那张换名单（[`REPLACEMENTS_KEY`]），在哪个用户下面都算
    pub fn is_font_replacements(&self) -> bool {
        let want = wide(REPLACEMENTS_KEY);
        let last = want.rsplit(|&unit| unit == BACKSLASH).next().is_some_and(|l| same_name(l, &self.name()));
        last && {
            let path = self.path();
            let users = wide(r"\REGISTRY\USER\");
            path.len() > users.len() + want.len()
                && same_name(&path[..users.len()], &users)
                && same_name(&path[path.len() - want.len()..], &want)
        }
    }

    /// 从根起的整条路径：`\REGISTRY\USER\…`
    fn path(&self) -> Vec<u16> {
        let mut parts = vec![self.name()];
        let mut parent = lock(self).parent.upgrade();
        while let Some(key) = parent {
            parts.push(key.name());
            parent = lock(&key).parent.upgrade();
        }
        parts.iter().rev().flat_map(|part| std::iter::once(BACKSLASH).chain(part.iter().copied())).collect()
    }

    /// 键的三种摆法（文档「KEY_BASIC_INFORMATION」「KEY_NODE_INFORMATION」「KEY_FULL_INFORMATION」），开头都是最后写的时间和序号 0：
    /// - 0：名字多长、名字；开头 16 字节；
    /// - 1：类名在哪、类名多长、名字多长、名字，类名跟在名字后面、**对齐到 4**、空隙写 0（NtEnumerateKey/node 的 class_offset=1c、gap=0，
    ///   Windows Server 2025；2022 对齐到 8，答 20）；开头 24 字节；
    /// - 2：类名在哪、类名多长、子键几个、最长子键名、最长类名、值几个、最长值名、最长数据（都是字节数），类名跟在后面（/full 的 2c）；
    ///   开头 44 字节。
    ///
    /// 没有类名时「类名在哪」写 ffffffff（NtQueryKey/full）。
    fn information(&self, class: u32, name: &[u16]) -> Result<ValueAnswer, Status> {
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let (name, class_name) = (bytes(name), bytes(&self.class));
        let mut out = me.written.to_le_bytes().to_vec();
        let mut put = |n: usize| out.extend_from_slice(&(n as u32).to_le_bytes());
        put(0);
        let fixed = match class {
            KEY_BASIC_INFORMATION => {
                put(name.len());
                out.extend_from_slice(&name);
                16
            }
            KEY_NODE_INFORMATION => {
                let offset = (24 + name.len()).next_multiple_of(4);
                put(if class_name.is_empty() { NO_CLASS } else { offset });
                put(class_name.len());
                put(name.len());
                out.extend_from_slice(&name);
                if !class_name.is_empty() {
                    out.resize(offset, 0);
                    out.extend_from_slice(&class_name);
                }
                24
            }
            _ => {
                let longest = |lengths: &mut dyn Iterator<Item = usize>| lengths.max().unwrap_or(0) * 2;
                let children: Vec<Arc<Key>> = me.children.iter().map(|c| Arc::clone(&c.key)).collect();
                put(if class_name.is_empty() { NO_CLASS } else { 44 });
                put(class_name.len());
                put(children.len());
                put(longest(&mut children.iter().map(|c| c.name().len())));
                put(longest(&mut children.iter().map(|c| c.class.len())));
                put(me.values.len());
                put(longest(&mut me.values.iter().map(|v| v.name.len())));
                put(me.values.iter().map(|v| v.data.len()).max().unwrap_or(0));
                out.extend_from_slice(&class_name);
                44
            }
        };
        Ok(ValueAnswer { bytes: out, fixed })
    }

    /// 连子键一起删（文档「RegDeleteTree」）：先删子键，再删自己；注册脚本的 ForceRemove、Delete 用（ADR 0262）
    pub fn delete_tree(self: &Arc<Self>) -> Result<(), Status> {
        let children = lock(self).children.clone();
        for child in children {
            child.key.delete_tree()?;
        }
        self.delete()
    }

    /// `NtDeleteKey`：删了以后句柄还在，但写值、读值、在它下面找都是 C000017C（NtSetValueKey/deleted_key）。
    /// 删过的再删、有子键的不能删（C0000121）：没问过，照文档「RegDeleteKey」说的有子键删不了。
    pub fn delete(self: &Arc<Self>) -> Result<(), Status> {
        let parent = {
            let mut me = lock(self);
            if me.deleted {
                return Err(Status::KEY_DELETED);
            }
            if !me.children.is_empty() {
                return Err(Status::CANNOT_DELETE);
            }
            me.deleted = true;
            me.parent.upgrade()
        };
        if let Some(parent) = parent {
            {
                let mut parent = lock(&parent);
                parent.children.retain(|c| !Arc::ptr_eq(&c.key, self));
                parent.written = now();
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
}

impl Registry {
    /// 一开始的几把键。`user` 是这个用户的 SID 写成的字（`S-1-5-21-…`）。
    pub fn new(user: &str) -> Registry {
        let registry = Registry { root: Key::new(&wide("REGISTRY"), &[], Weak::new(), false, false) };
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
    /// 读不出来答 false、什么也不接。要在程序碰注册表以前接
    pub fn attach_seed(&self, bytes: Arc<[u8]>) -> bool {
        let fits = crate::seed::read(&bytes, 0).is_some_and(|root| same_name(&root.name, &self.root.name()));
        if fits {
            raw_lock(&self.root).seed = Some(Seed { bytes, at: 0 });
        }
        fits
    }

    /// 先摆一把空的字体键（[`Key::is_fonts`]）：里面的几百条等程序真打开它才填，可是列上一层的子键、一层层打开的都要有它。
    /// 上几层没有（种子没接上）就不建
    pub fn create_fonts_key(&self) {
        let _ = self.create(None, &wide(FONTS_KEY), &[], 0, 0);
    }

    /// 也先摆一把空的换名单（[`Key::is_font_replacements`]），`user` 是这个用户的 SID。上面几层没有就一层层建
    pub fn create_font_replacements_key(&self, user: &str) {
        let mut path = format!("\\REGISTRY\\USER\\{user}");
        for part in REPLACEMENTS_KEY.split('\\').skip(1) {
            path = format!("{path}\\{part}");
            let _ = self.create(None, &wide(&path), &[], 0, 0);
        }
    }

    /// 名字拆成一段段，从哪把键找起：
    /// - 给了根键：名字不能以 `\` 开头，C000003B（NtOpenKey/leading_slash_with_root）；空的名字就是根键本身
    ///   （NtOpenKeyEx/empty_name_with_root）；
    /// - 没给：名字要从根写起，不然 C000003B（NtOpenKey/relative_without_root、NtOpenKeyEx/relative_without_root），
    ///   第一段是 `Registry`（NtOpenKeyEx/machine）。`\Registry` 下面没有的 C0000034（/registry_missing）；
    ///   不在 `\Registry` 下面的是别的对象，没问过，也答 C0000034。
    ///
    /// 结尾多一个 `\` 没关系（NtOpenKeyEx/trailing_slash）；中间有空的一段（`a\\b`）没问过，答 C0000033。
    fn parse<'a>(&self, start: Option<&Arc<Key>>, name: &'a [u16]) -> Result<(Arc<Key>, Vec<&'a [u16]>), Status> {
        let (key, rest) = match start {
            Some(_) if name.first() == Some(&BACKSLASH) => return Err(Status::OBJECT_PATH_SYNTAX_BAD),
            Some(key) => (Arc::clone(key), name),
            None => {
                let Some(rest) = name.strip_prefix(&[BACKSLASH]) else { return Err(Status::OBJECT_PATH_SYNTAX_BAD) };
                let (first, rest) = match rest.iter().position(|&unit| unit == BACKSLASH) {
                    Some(at) => (&rest[..at], &rest[at + 1..]),
                    None => (rest, &[][..]),
                };
                if !same_name(first, &self.root.name()) {
                    return Err(Status::OBJECT_NAME_NOT_FOUND);
                }
                (Arc::clone(&self.root), rest)
            }
        };
        let mut parts: Vec<&[u16]> =
            if rest.is_empty() { Vec::new() } else { rest.split(|&unit| unit == BACKSLASH).collect() };
        if parts.last().is_some_and(|part| part.is_empty()) {
            parts.pop();
        }
        if parts.iter().any(|part| part.is_empty()) {
            return Err(Status::OBJECT_NAME_INVALID);
        }
        Ok((key, parts))
    }

    /// `NtOpenKey`、`NtOpenKeyEx` 打开一把键。一段段往下找，哪一段没有都是 C0000034（NtOpenKey/missing、
    /// NtOpenKeyEx/missing_parent）。
    pub fn open(&self, start: Option<&Arc<Key>>, name: &[u16], attributes: u32) -> Result<Arc<Key>, Status> {
        let (mut key, parts) = self.parse(start, name)?;
        for part in parts {
            key = key.child(part)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        }
        key.check_link(attributes)?;
        Ok(key)
    }

    /// `NtCreateKey`：最后一段没有就建，有就打开（NtCreateKey/new 答 1、/existing 答 2）；前面哪一段没有都是 C0000034，
    /// 不会一路建下去（/missing_parent）。选项里的易失、链接两位记在新键上（/make_link）。
    /// 易失的键下面建不易失的（C0000181）还没做：没问过。
    pub fn create(
        &self,
        start: Option<&Arc<Key>>,
        name: &[u16],
        class: &[u16],
        attributes: u32,
        options: u32,
    ) -> Result<(Arc<Key>, u32), Status> {
        let (mut key, mut parts) = self.parse(start, name)?;
        let Some(last) = parts.pop() else {
            key.check_link(attributes)?;
            return Ok((key, REG_OPENED_EXISTING_KEY));
        };
        for part in parts {
            key = key.child(part)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        }
        let (found, disposition) = {
            let mut parent = lock(&key);
            if parent.deleted {
                return Err(Status::KEY_DELETED);
            }
            let folded = fold(last);
            match parent.children.binary_search_by(|c| c.folded.cmp(&folded)) {
                Ok(at) => (Arc::clone(&parent.children[at].key), REG_OPENED_EXISTING_KEY),
                Err(at) => {
                    let volatile = options & REG_OPTION_VOLATILE != 0;
                    let link = options & REG_OPTION_CREATE_LINK != 0;
                    let child = Key::new(last, class, Arc::downgrade(&key), volatile, link);
                    parent.children.insert(at, Child { folded, key: Arc::clone(&child) });
                    parent.written = now();
                    drop(parent);
                    key.changed(REG_NOTIFY_CHANGE_NAME);
                    return Ok((child, REG_CREATED_NEW_KEY));
                }
            }
        };
        found.check_link(attributes)?;
        Ok((found, disposition))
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
    match handles.get(handle)? {
        Opened { object: Object::Key(_), access } if access & need != need => Err(Status::ACCESS_DENIED),
        Opened { object: Object::Key(key), .. } => Ok(key),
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

    /// dwrite 的换名单：在哪个用户下面都认得，别处同名的不认；上面几层没有也建得出来
    #[test]
    fn the_font_replacements_key_is_known() {
        let r = Registry::new(USER);
        r.create_font_replacements_key(USER);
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

    fn word(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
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

    /// 真 Windows 的 Window/notify_*：条件照这个句柄头一回的，没人等的时候变的记着、下一次等马上响，句柄关了等着的响
    #[test]
    fn watches_follow_windows() {
        let r = Registry::new(USER);
        let software = open(&r, None, &format!("\\Registry\\User\\{USER}\\Software")).unwrap();
        let make =
            |under: &Arc<Key>, name: &str| r.create(Some(under), &wide(name), &[], 0, REG_OPTION_VOLATILE).unwrap().0;
        let k = make(&software, "KeainieWatch");
        let sub = make(&k, "sub");
        let wait = |handle: Handle, filter: u32, tree: bool| {
            let event = Arc::new(crate::Event::new(false, false));
            k.watch(handle, filter, tree, event.clone()).unwrap();
            event
        };
        // 只等名字：改值不响，多一把键响；响过一次就完了
        let e = wait(4, REG_NOTIFY_CHANGE_NAME, false);
        k.set_value(&wide("v"), 4, &[0; 4]).unwrap();
        assert!(!e.is_set());
        make(&k, "another");
        assert!(e.is_set());
        // 写的和原来一模一样的不算变：不响，也不换名字的大小写
        let e = wait(20, REG_NOTIFY_CHANGE_LAST_SET, false);
        k.set_value(&wide("V"), 4, &[0; 4]).unwrap();
        assert!(!e.is_set() && lock(&k).values[0].name == wide("v"));
        k.set_value(&wide("v"), 3, &[0; 4]).unwrap();
        assert!(e.is_set());
        // 没人等着时又变了：下一次等马上响，再等就不响了；条件还是头一回的，这回给的不算
        make(&k, "third");
        assert!(wait(4, REG_NOTIFY_CHANGE_NAME, false).is_set());
        let e = wait(4, REG_NOTIFY_CHANGE_LAST_SET, false);
        k.set_value(&wide("v"), 4, &[1; 4]).unwrap();
        assert!(!e.is_set());
        // 别的句柄自己一份；下面的键变了，只有连下面一起等的响
        let (flat, tree) = (wait(8, REG_NOTIFY_CHANGE_LAST_SET, false), wait(12, REG_NOTIFY_CHANGE_LAST_SET, true));
        sub.set_value(&wide("v"), 4, &[2; 4]).unwrap();
        assert_eq!((flat.is_set(), tree.is_set()), (false, true));
        k.closed(8);
        assert!(flat.is_set() && !e.is_set());
        // 给的事件先复原，再看有没有记着的
        let manual = Arc::new(crate::Event::new(true, true));
        k.watch(28, REG_NOTIFY_CHANGE_NAME, false, manual.clone()).unwrap();
        assert!(!manual.is_set());
        // 登记的线程结束了：还等着的响，响过的不再响
        k.abandoned(&manual);
        assert!(manual.is_set());
        manual.reset();
        k.abandoned(&manual);
        make(&k, "fourth");
        assert!(!manual.is_set());
        // 一样也不等的收下，不认识的不收
        assert!(!wait(16, 0, false).is_set());
        let event = || Arc::new(crate::Event::new(false, false));
        assert_eq!(k.watch(20, 0x100, false, event()), Err(Status::INVALID_PARAMETER));
        k.delete_tree().unwrap();
        assert_eq!(k.watch(24, REG_NOTIFY_CHANGE_NAME, false, event()), Err(Status::KEY_DELETED));
    }
}
