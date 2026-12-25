// SPDX-License-Identifier: LGPL-2.1-or-later
//! 改动树（ADR 0318）：程序写进注册表的，和种子（[`crate::seed`]）差在哪，摆成一棵树。账本（[`super::ledger`]）长了就压成它：
//! 以后开程序不用从头照做一遍，和种子一样用到哪把键才读哪把（三万个值的账照做一遍 210 毫秒，接上改动树不花时间）。
//!
//! 摆法（小端，「串」是 u32 多少字节加上内容）：
//!
//! ```text
//! 节点 = u32 整个（连下面的）多少字节 | 串 名字 | u8 标志 | u64 最后写的时间 | 串 类名 | 串 安全描述符（没有的空着）
//!      | u32 去掉几个值 | 串 名字… | u32 写几个值 | （串 名字 | u32 类型 | 串 数据）… | u32 下面几个节点 | 节点…
//! ```
//!
//! 只有动过的键和它们上面那几层有节点。记的是差别，不是整把键：换了运行时，种子新添的照样看得到。
//! 节点里没有绝对的位置，没碰过的一整段可以原样抄进下一棵。

use super::*;

/// 摆好的字节：自己的，或者映射着的文件
pub type Held = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// 这把键自己动过（值、描述符、建的）；没有的只是下面有动过的
const OWN: u8 = 1;
/// 程序建的：种子里就算有同名的也不是它
const FRESH: u8 = 2;
/// 种子里有，程序删了
const GONE: u8 = 4;
const VOLATILE: u8 = 8;
const LINK: u8 = 16;
/// 下面哪里有易失的
const PASSING: u8 = 32;

/// 一个节点开头那几样：接到上一层时就要用
struct Head {
    size: usize,
    name: Vec<u16>,
    flags: u8,
    time: u64,
    class: Vec<u16>,
    /// 描述符在哪一段
    security: std::ops::Range<usize>,
}

struct Rest<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Rest<'a> {
    fn take(&mut self, size: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(size)?;
        let taken = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }
    fn number(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn data(&mut self) -> Option<&'a [u8]> {
        let size = self.number()? as usize;
        self.take(size)
    }
    fn text(&mut self) -> Option<Vec<u16>> {
        Some(self.data()?.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect())
    }
    fn head(&mut self) -> Option<Head> {
        let size = self.number()? as usize;
        let (name, flags) = (self.text()?, self.take(1)?[0]);
        let time = u64::from_le_bytes(self.take(8)?.try_into().ok()?);
        let class = self.text()?;
        let security = self.data()?.len();
        Some(Head { size, name, flags, time, class, security: self.at - security..self.at })
    }
}

/// 节点在哪：哪一串字节、从第几个起
#[derive(Clone)]
pub(super) struct Over {
    pub bytes: Held,
    pub at: usize,
}

impl std::fmt::Debug for Over {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Over({})", self.at)
    }
}

impl Over {
    fn all(&self) -> &[u8] {
        (*self.bytes).as_ref()
    }
    fn head(&self) -> Option<Head> {
        Rest { bytes: self.all(), at: self.at }.head()
    }
}

/// 把 `over` 那个节点盖到 `key` 上：它这一层马上改，下面的接着，用到才盖。坏的读到哪算哪，不会崩
pub(super) fn lay(key: &Key, state: &mut State, over: &Over) {
    let _ = lay_level(key, state, over);
}

fn lay_level(key: &Key, state: &mut State, over: &Over) -> Option<()> {
    let mut rest = Rest { bytes: over.all(), at: over.at };
    let head = rest.head()?;
    let flags = head.flags;
    state.written = head.time;
    state.touched |= head.flags & OWN != 0;
    for _ in 0..rest.number()? {
        let name = rest.text()?;
        state.values.retain(|value| !same_name(&value.name, &name));
        state.before_filled(&name);
    }
    // 种子里没有值的（程序建的多数这样）不用一个个找同名的
    let empty = state.values.is_empty();
    for _ in 0..rest.number()? {
        let value = Value { name: rest.text()?, kind: rest.number()?, data: rest.data()?.to_vec() };
        if empty {
            state.values.push(value);
        } else {
            state.put(value);
        }
    }
    for _ in 0..rest.number()? {
        let below = Over { bytes: Arc::clone(&over.bytes), at: rest.at };
        let head = below.head()?;
        rest.take(head.size)?;
        state.below = true;
        lay_child(key, state, &below, &head);
    }
    // 种子里是链接、树里记的却是一把平常的键（下面有东西，或者没有目标）：程序写的时候它还不是链接（以前的种子里
    // `Software\Classes` 是平常的键），或者程序删了链接另建的。照程序的：不然下面的谁也走不到，看着就是丢了
    if state.link && flags & LINK == 0 {
        let target = |value: &Value| same_name(&value.name, &wide(view::LINK_VALUE));
        if state.below || state.values.len() != 1 || !target(&state.values[0]) {
            state.link = false;
            state.values.retain(|value| !target(value));
        }
    }
    Some(())
}

fn lay_child(key: &Key, state: &mut State, over: &Over, head: &Head) {
    let folded = fold(&head.name);
    let mut found = state.children.binary_search_by(|child| child.folded.cmp(&folded));
    if let Ok(at) = found {
        if head.flags & (GONE | FRESH) != 0 {
            raw_lock(&state.children.remove(at).key).deleted = true;
            found = Err(at);
        }
    }
    if head.flags & GONE != 0 {
        return;
    }
    let child = match found {
        Ok(at) => Arc::clone(&state.children[at].key),
        // 不是程序建的也可能没有：换了运行时，新的种子里没有这把。程序在它下面写过的不能丢
        Err(at) => {
            let (volatile, link) = (head.flags & VOLATILE != 0, head.flags & LINK != 0);
            let made = Key::new(&head.name, &head.class, key.this.clone(), volatile, link);
            let mut state_made = raw_lock(&made);
            state_made.seed = Some(Seed { base: None, over: None, time: head.time });
            state_made.moved = head.flags & FRESH != 0;
            drop(state_made);
            state.children.insert(at, Child { folded, key: Arc::clone(&made) });
            made
        }
    };
    let security = &over.all()[head.security.clone()];
    if !security.is_empty() {
        child.security.take_over(security);
    }
    let mut state = raw_lock(&child);
    match &mut state.seed {
        Some(seed) => seed.over = Some(over.clone()),
        // 接上以前就展开过的（底座自己先建的那几把上面的几层）
        None => lay(&child, &mut state, over),
    }
}

fn put(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
}
fn put_number(out: &mut Vec<u8>, number: usize) {
    out.extend_from_slice(&(number as u32).to_le_bytes());
}

/// 写一个节点，答标志。下面的由 `children` 写，答几个、有没有易失的
struct Node<'a> {
    name: &'a [u16],
    flags: u8,
    time: u64,
    class: &'a [u16],
    security: &'a [u8],
}

impl Node<'_> {
    fn write(
        &self,
        out: &mut Vec<u8>,
        values: impl FnOnce(&mut Vec<u8>),
        children: impl FnOnce(&mut Vec<u8>) -> (usize, bool),
    ) -> bool {
        let start = out.len();
        out.extend_from_slice(&[0; 4]);
        put(out, &bytes(self.name));
        let flags_at = out.len();
        out.push(0);
        out.extend_from_slice(&self.time.to_le_bytes());
        put(out, &bytes(self.class));
        put(out, self.security);
        values(out);
        let count_at = out.len();
        out.extend_from_slice(&[0; 4]);
        let (count, passing) = children(out);
        out[count_at..count_at + 4].copy_from_slice(&(count as u32).to_le_bytes());
        out[flags_at] = self.flags | if passing { PASSING } else { 0 };
        let size = (out.len() - start) as u32;
        out[start..start + 4].copy_from_slice(&size.to_le_bytes());
        passing || self.flags & VOLATILE != 0
    }
}

fn none(out: &mut Vec<u8>) {
    put_number(out, 0);
    put_number(out, 0);
}

/// `key` 和种子里的 `plain`（没有的是 None：程序建的）差在哪，写成一个节点。`keep` 是易失的也要。答里面有没有易失的
/// `fresh` 是种子里有同名的、可是另一把
fn differ(key: &Arc<Key>, plain: Option<&Arc<Key>>, fresh: bool, keep: bool, out: &mut Vec<u8>) -> bool {
    let me = lock(key);
    let old = plain.map(|plain| lock(plain));
    let flags = if me.touched || plain.is_none() { OWN } else { 0 }
        | if fresh { FRESH } else { 0 }
        | if me.volatile { VOLATILE } else { 0 }
        | if me.link { LINK } else { 0 };
    let security = if flags & OWN != 0 { key.security.handed() } else { Vec::new() };
    let node = Node { name: &key.name(), flags, time: me.written, class: &key.class, security: &security };
    let values = |out: &mut Vec<u8>| {
        if flags & OWN == 0 {
            return none(out);
        }
        let before = old.as_ref().map_or(&[][..], |old| &old.values);
        // 列出来照先后次序（regshare.c 的 order）：种子里还在的照原来的次序，从头一个对不上的起都去掉再写一遍
        let still = |old: &&Value| me.values.iter().any(|value| same_name(&value.name, &old.name));
        let (kept, gone): (Vec<&Value>, Vec<&Value>) = before.iter().partition(still);
        // 大小写也要一样：删了再写的换了大小写（spell_again）
        let in_order = kept.iter().zip(&me.values).take_while(|(old, new)| old.name == new.name).count();
        let unfilled = me.unfilled.as_deref().unwrap_or(&[]);
        put_number(out, gone.len() + kept.len() - in_order + unfilled.len());
        let gone = gone.iter().chain(&kept[in_order..]).map(|value| &value.name);
        gone.chain(unfilled).for_each(|name| put(out, &bytes(name)));
        let theirs = |value: &Value| unfilled.iter().any(|name| same_name(name, &value.name));
        let same = |i: usize, value: &Value| {
            i < in_order && kept[i].kind == value.kind && kept[i].data == value.data && !theirs(value)
        };
        let changed: Vec<_> = me.values.iter().enumerate().filter(|(i, value)| !same(*i, value)).collect();
        put_number(out, changed.len());
        for (_, value) in changed {
            put(out, &bytes(&value.name));
            put_number(out, value.kind as usize);
            put(out, &value.data);
        }
    };
    let children = |out: &mut Vec<u8>| {
        let (mut count, mut passing) = (0, false);
        let old_children = old.as_ref().map_or(&[][..], |old| &old.children);
        let at = |all: &[Child], folded: &[u16]| all.binary_search_by(|child| child.folded[..].cmp(folded)).ok();
        for gone in old_children {
            let now = at(&me.children, &gone.folded).map(|at| &me.children[at].key);
            if now.is_none_or(|now| !keep && raw_lock(now).volatile) {
                let node = Node { name: &gone.key.name(), flags: GONE, time: 0, class: &[], security: &[] };
                node.write(out, none, |_| (0, false));
                count += 1;
            }
        }
        for child in &me.children {
            let there = at(old_children, &child.folded).map(|at| &old_children[at].key);
            let (was, copied) = {
                let state = raw_lock(&child.key);
                if state.volatile && !keep {
                    continue;
                }
                // 名字的大小写、类名、易失、链接改不了：不一样的是删了、改名走了以后另建的。改名来的也是另一把
                let same = |was: &&Arc<Key>| {
                    let kind = !state.volatile && !state.link && !state.moved;
                    kind && was.class == child.key.class && was.name() == child.key.name()
                };
                let was = there.filter(same);
                let over = state.seed.as_ref().and_then(|seed| seed.over.as_ref());
                if !(state.touched || state.below || over.is_some() || was.is_none()) {
                    continue;
                }
                // 种子里是链接、现在不是（展开过的才知道）：删了链接另建的，也是另一把
                let plain = state.seed.is_none() && !state.link;
                let was = was.filter(|was| !(plain && lock(was).link));
                // 还没展开过的一整段原样抄过来
                let whole = state.seed.as_ref().is_some_and(|seed| was.is_some() || seed.base.is_none());
                let copied = over.filter(|_| whole).and_then(|over| {
                    let head = over.head()?;
                    let drops = !keep && head.flags & (VOLATILE | PASSING) != 0;
                    let part = over.all().get(over.at..over.at + head.size).filter(|_| !drops)?;
                    out.extend_from_slice(part);
                    Some(head.flags & (VOLATILE | PASSING) != 0)
                });
                (was, copied)
            };
            let fresh = there.is_some() && was.is_none();
            passing |= copied.unwrap_or_else(|| differ(&child.key, was, fresh, keep, out));
            count += 1;
        }
        (count, passing)
    };
    node.write(out, values, children)
}

/// 这棵树里有没有易失的键
pub fn has_volatile(tree: &[u8]) -> bool {
    Rest { bytes: tree, at: 0 }.head().is_some_and(|head| head.flags & PASSING != 0)
}

impl Registry {
    /// 和 `plain`（只接了种子的一份）差在哪，摆成改动树。易失的键 `keep` 才要（环境里还有别的进程）
    pub fn tree(&self, plain: &Registry, keep: bool) -> Vec<u8> {
        let mut out = Vec::new();
        differ(&self.root, Some(&plain.root), false, keep, &mut out);
        out
    }

    /// 盖上 [`Registry::tree`] 摆出来的那一棵，从 `at` 起。要在种子接好以后、程序碰注册表以前
    pub fn lay_tree(&self, bytes: Held, at: usize) {
        let over = Over { bytes, at };
        let mut state = raw_lock(&self.root);
        match &mut state.seed {
            Some(seed) => seed.over = Some(over),
            None => lay(&self.root, &mut state, &over),
        }
    }
}
