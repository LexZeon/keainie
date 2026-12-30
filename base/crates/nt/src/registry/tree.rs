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

use super::record::{put, put_number, put_text, Rest};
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
/// ADR 0318 第 4 条：这条路径只为删值、删子键而留。种子里没有时不建出来。
const IF_PRESENT: u8 = 64;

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

// 节点至少有长度、三段串的长度、标志、时间和三个计数（见文件开头）。
pub(super) const MIN_NODE: usize = 4 + 3 * 4 + 1 + 8 + 3 * 4;

impl Rest<'_> {
    fn head(&mut self) -> Option<Head> {
        let size = self.number()? as usize;
        let (name, flags) = (self.text()?, self.take(1)?[0]);
        let time = self.time()?;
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

    /// ADR 0318 第 4、5 条：未展开的一段可以原样接过去，除非这一轮要去掉易失键。
    fn copy_to(&self, out: &mut Vec<u8>, keep: bool) -> Option<u8> {
        let head = self.head()?;
        if !keep && head.flags & (VOLATILE | PASSING) != 0 {
            return None;
        }
        out.extend_from_slice(self.all().get(self.at..self.at.checked_add(head.size)?)?);
        Some(head.flags)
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
    // ADR 0318 第 4 条：树里有键的种类，空键也照原样还原。先去掉种子目标，
    // 不能等程序的同名值放回后再删，也不能从现在有几个值反推当初是不是链接。
    if flags & LINK == 0 {
        state.restore_plain();
    }
    state.written = head.time;
    state.touched |= flags & OWN != 0;
    state.required |= flags & (OWN | IF_PRESENT) == OWN;
    for _ in 0..rest.number()? {
        let name = rest.text()?;
        state.values.remove_name(&name);
        // ADR 0318 第 4 条：即使这版种子连键都没有，也不能丢掉树中已有的删除。
        state.overrides.get_or_insert_default().unset.insert(fold(&name));
    }
    // 种子里没有值的（程序建的多数这样）不用一个个找同名的
    let empty = state.values.is_empty();
    for _ in 0..rest.number()? {
        let value = Value { name: rest.text()?, recorded: true, kind: rest.number()?, data: rest.data()?.to_vec() };
        if empty {
            state.values.push(value);
        } else {
            state.values.put(value);
        }
    }
    for _ in 0..rest.number()? {
        let below = Over { bytes: Arc::clone(&over.bytes), at: rest.at };
        let head = below.head()?;
        rest.take(head.size)?;
        state.below = true;
        lay_child(key, state, &below, &head);
    }
    Some(())
}

fn lay_child(key: &Key, state: &mut State, over: &Over, head: &Head) {
    let folded = fold(&head.name);
    let mut found = state.children.binary_search_by(|child| child.folded.cmp(&folded));
    // reglink.c 的 other_value、unset_open：常驻链接只能有自己的目标，空链接也不能
    // 借用新种子的目标。旧树没见过同名键，不一定带 FRESH。易失链接仍在下面暂占名字。
    let link_replaces = head.flags & (LINK | VOLATILE) == LINK && found.is_ok();
    if head.flags & (GONE | FRESH) != 0 || link_replaces {
        if let Ok(at) = found {
            raw_lock(&state.remove_child(at, true)).deleted = true;
            found = Err(at);
        } else {
            // ADR 0318：中间换过种子，眼下没有同名键也得记住，接着压短不能丢这次删除。
            state.overrides.get_or_insert_default().removed.insert(folded.clone());
        }
    }
    if head.flags & GONE != 0 {
        return;
    }
    // ADR 0318 第 4、5 条：旧树中的易失键只借用这个名字。FRESH 上面已另记删除。
    if head.flags & VOLATILE != 0 {
        if let Ok(at) = found {
            if state.cover_seed(at) {
                found = Err(at);
            }
        }
    }
    // ADR 0318 第 4、5 条：共享树先放本轮的易失键，再放留给种子的删除。
    // 名字一样也不盖在易失键上。缺席分支仍按层展开，没有可见的父子关系。
    if head.flags & IF_PRESENT != 0 && found.ok().is_none_or(|at| raw_lock(&state.children[at].key).volatile) {
        // 新版正好给了常驻键，删除要落在这把上。易失键一旦改名就看得见了。
        if let Some(original) = state.overrides.as_ref().and_then(|o| o.covered.get(&folded)) {
            return apply_child(original, over, head);
        }
        let child = Key::new(&head.name, &[], Weak::new(), false, false);
        let mut waiting = raw_lock(&child);
        waiting.from_seed = true;
        waiting.seed = Some(Seed { base: None, over: Some(over.clone()), time: head.time });
        drop(waiting);
        state.overrides.get_or_insert_default().absent.insert(folded, child);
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
            state.insert_child(at, Child { folded, key: Arc::clone(&made) });
            made
        }
    };
    apply_child(&child, over, head);
}

fn apply_child(child: &Key, over: &Over, head: &Head) {
    let security = &over.all()[head.security.clone()];
    if !security.is_empty() {
        child.security.take_over(security);
    }
    let mut state = raw_lock(child);
    match &mut state.seed {
        Some(seed) => {
            // NtEnumerateKey/basic、node 要改动树里的时间。seed.time 仍留给下面没改过的键。
            seed.over = Some(over.clone());
            state.written = head.time;
        }
        // 接上以前就展开过的（底座自己先建的那几把上面的几层）
        None => lay(child, &mut state, over),
    }
}

/// ADR 0318：有一把必须建出来的子键，就必须把通往它的路也建出来。
#[derive(Default)]
struct Branches {
    count: usize,
    passing: bool,
    required: bool,
}

impl Branches {
    fn add(&mut self, flags: u8) {
        self.count += 1;
        self.passing |= flags & (VOLATILE | PASSING) != 0;
        self.required |= flags & (IF_PRESENT | GONE) == 0;
    }
}

/// 写一个节点，答连同子树一起定下的标志。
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
        children: impl FnOnce(&mut Vec<u8>) -> Branches,
    ) -> u8 {
        let start = out.len();
        out.extend_from_slice(&[0; 4]);
        put_text(out, self.name);
        let flags_at = out.len();
        out.push(0);
        out.extend_from_slice(&self.time.to_le_bytes());
        put_text(out, self.class);
        put(out, self.security);
        values(out);
        let count_at = out.len();
        out.extend_from_slice(&[0; 4]);
        let Branches { count, passing, required } = children(out);
        out[count_at..count_at + 4].copy_from_slice(&(count as u32).to_le_bytes());
        let flags = if required { self.flags & !IF_PRESENT } else { self.flags };
        out[flags_at] = flags | if passing { PASSING } else { 0 };
        let size = (out.len() - start) as u32;
        out[start..start + 4].copy_from_slice(&size.to_le_bytes());
        out[flags_at]
    }
}

fn none(out: &mut Vec<u8>) {
    put_number(out, 0);
    put_number(out, 0);
}

/// ADR 0318 第 4 条：只有跟原种子比差别的节点和缺席分支，才可能只剩删除。
/// 改名带过来的整棵子树即使没动过，也得原样建出来（regshare.c 的 rename）。
enum Basis<'a> {
    Seed(&'a Arc<Key>),
    Added,
    Replaced,
    Absent,
}

/// 写出一层改动，答这把键的标志。`keep` 是易失的也要。
fn differ(key: &Arc<Key>, basis: Basis<'_>, keep: bool, out: &mut Vec<u8>) -> u8 {
    let me = lock(key);
    let old = match basis {
        Basis::Seed(plain) => Some(lock(plain)),
        _ => None,
    };
    let whole = matches!(basis, Basis::Added | Basis::Replaced);
    let conditional = !whole && me.from_seed && !me.required && !me.link && !me.volatile;
    let flags = if me.touched || whole { OWN } else { 0 }
        | if matches!(basis, Basis::Replaced) { FRESH } else { 0 }
        | if me.volatile { VOLATILE } else { 0 }
        | if me.link { LINK } else { 0 }
        | if conditional { IF_PRESENT } else { 0 };
    let security = if flags & OWN != 0 { key.security.handed() } else { Vec::new() };
    let node = Node { name: &key.name(), flags, time: me.written, class: &key.class, security: &security };
    let values = |out: &mut Vec<u8>| {
        if flags & OWN == 0 {
            return none(out);
        }
        // ADR 0318 第 4 条：新种子的链接目标不属于原来的普通键，不记成程序删的值。
        let before = old.as_ref().filter(|old| !old.link).map_or(&[][..], |old| &old.values);
        // regshare.c 的 order_again、spell_again：已删的名字单列一次，即使
        // 同名写回后恰好还在原位，也要让下一份种子先删旧值、再按新拼法追加。
        let unset = me.overrides.as_ref().map(|o| &o.unset).filter(|names| !names.is_empty());
        // 依次找能沿用种子位置的开头几项。跳过的旧值删掉，剩下的新值按序追加。
        // ADR 0318 第 4 条：即使种类和数据一样，也不能省掉账上已经写过的值。
        let mut gone = Vec::new();
        let mut changed = Vec::new();
        let mut kept = 0;
        for old in before {
            if unset.is_some_and(|names| names.contains(&fold(&old.name))) {
                continue;
            }
            if let Some(value) = me.values.get(kept).filter(|v| v.name == old.name) {
                if value.recorded || old.kind != value.kind || old.data != value.data {
                    changed.push(value);
                }
                kept += 1;
            } else {
                gone.push(&old.name);
            }
        }
        put_number(out, gone.len() + unset.map_or(0, |names| names.len()));
        gone.into_iter().chain(unset.into_iter().flatten()).for_each(|name| put_text(out, name));
        let added = &me.values[kept..];
        put_number(out, changed.len() + added.len());
        for value in changed.into_iter().chain(added) {
            put_text(out, &value.name);
            put_number(out, value.kind as usize);
            put(out, &value.data);
        }
    };
    let children = |out: &mut Vec<u8>| {
        let mut branches = Branches::default();
        let old_children = old.as_ref().map_or(&[][..], |old| &old.children);
        let at = |all: &[Child], folded: &[u16]| all.binary_search_by(|child| child.folded[..].cmp(folded)).ok();
        let covered = |folded: &[u16]| me.overrides.as_ref()?.covered.get(folded);
        let missing = |folded: &[u16]| {
            at(&me.children, folded)
                .is_none_or(|i| !keep && raw_lock(&me.children[i].key).volatile && covered(folded).is_none())
        };
        let mut deleted = |name: &[u16]| {
            let node = Node { name, flags: GONE, time: 0, class: &[], security: &[] };
            branches.add(node.write(out, none, |_| Branches::default()));
        };
        for gone in old_children {
            if missing(&gone.folded) {
                deleted(&gone.key.name());
            }
        }
        // regshare.c 的 gone、back：没有重建的保留删除。只补本次种子没给的，
        // 删除标记按折叠名找，不会把这个拼法交给枚举。
        let removed = me.overrides.as_ref().map(|o| &o.removed);
        if let Some(removed) = removed {
            for folded in removed {
                if at(old_children, folded).is_none() && missing(folded) {
                    deleted(folded);
                }
            }
        }
        // 两边都按同一种大写名字排好。和列子键一起走一遍，免得每把都重新查删除表。
        let mut names = removed.into_iter().flatten().peekable();
        for child in &me.children {
            let there = at(old_children, &child.folded).map(|at| &old_children[at].key);
            // ADR 0318：只借名不算删掉再建。借名前若有删除记录，先写常驻键的差别，
            // 再写共享期间看得见的易失键。独占时只留下前者。
            if let Some(original) = covered(&child.folded) {
                if let Some(seed) = there {
                    let old = raw_lock(original);
                    if old.touched || old.below || old.seed.as_ref().is_some_and(|s| s.over.is_some()) {
                        drop(old);
                        branches.add(differ(original, Basis::Seed(seed), keep, out));
                    }
                }
                if keep {
                    branches.add(differ(&child.key, Basis::Added, true, out));
                }
                continue;
            }
            // regshare.c 的 back_new：即使拼法、类名都相同，也不能把新键当作旧键的修改。
            while names.next_if(|name| *name < &child.folded).is_some() {}
            let replaced = names.next_if(|name| *name == &child.folded).is_some();
            let (was, copied) = {
                let state = raw_lock(&child.key);
                if state.volatile && !keep {
                    continue;
                }
                // 名字的大小写、类名、易失、链接改不了：不一样的是删了、改名走了以后另建的。改名来的也是另一把
                let same = |was: &&Arc<Key>| {
                    let kind = !replaced && !state.volatile && !state.link && !state.moved;
                    kind && was.class == child.key.class && was.name() == child.key.name()
                };
                let was = there.filter(same);
                let over = state.seed.as_ref().and_then(|seed| seed.over.as_ref());
                if !(state.touched || state.below || over.is_some() || was.is_none()) {
                    continue;
                }
                // ADR 0318 第 4 条：真删过再建的上面已由 replaced 区分。
                // 仅种子变链接时仍按差别存，不能在下一版恢复普通键时丢掉新增的默认项。
                // 还没展开过的一整段原样抄过来
                let whole = state.seed.as_ref().is_some_and(|seed| was.is_some() || seed.base.is_none());
                let copied = over.filter(|_| whole).and_then(|over| over.copy_to(out, keep));
                (was, copied)
            };
            let basis = match was {
                Some(was) => Basis::Seed(was),
                None if replaced || there.is_some() => Basis::Replaced,
                None => Basis::Added,
            };
            branches.add(copied.unwrap_or_else(|| differ(&child.key, basis, keep, out)));
        }
        if let Some(changes) = &me.overrides {
            for child in changes.absent.values() {
                let copied = raw_lock(child)
                    .seed
                    .as_ref()
                    .and_then(|s| s.over.as_ref())
                    .and_then(|over| over.copy_to(out, keep));
                branches.add(copied.unwrap_or_else(|| differ(child, Basis::Absent, keep, out)));
            }
        }
        branches
    };
    node.write(out, values, children)
}

/// regshare.c 的 made、rename_old、rename_new 和 ADR 0318 第 4 条：换种子前已新建或改名，
/// 普通键按先压短再换种子的办法合并，链接保留整把。中途改走、删除时原键已经归位。
/// 只在开账时用，此时没有程序拿着旧键，也没有并发写入。
pub(super) fn finish_borrow(key: &Arc<Key>) {
    let Some(parent) = raw_lock(key).parent.upgrade() else { return };
    let folded = fold(&key.name());
    let (at, target) = {
        let mut state = lock(&parent);
        let Ok(at) = state.children.binary_search_by(|child| child.folded.cmp(&folded)) else { return };
        if !Arc::ptr_eq(&state.children[at].key, key) {
            return;
        }
        let Some(changes) = state.overrides.as_mut() else { return };
        // reglink.c 的 itself、other_value、unset：仍占名的链接整把留下。不混入
        // 普通键的值和子键，也不接收另一条链接的目标。下次压短和整把替换一样记。
        if lock(key).link {
            if changes.covered.remove(&folded).is_some() {
                changes.removed.insert(folded);
            }
            return;
        }
        let Some(target) = changes.covered.get(&folded) else { return };
        (at, Arc::clone(target))
    };
    // 只摆新建或移来的这一支。还原种子键后接上改动，沿用种子里的拼法和次序。
    let mut bytes = Vec::new();
    differ(key, Basis::Added, true, &mut bytes);
    let over = Over { bytes: Arc::new(bytes), at: 0 };
    if let Some(head) = over.head() {
        lock(&parent).remove_child(at, false);
        apply_child(&target, &over, &head);
    }
}

/// 这棵树里有没有易失的键
pub fn has_volatile(tree: &[u8]) -> bool {
    Rest { bytes: tree, at: 0 }.head().is_some_and(|head| head.flags & PASSING != 0)
}

impl Registry {
    /// 和 `plain`（只接了种子的一份）差在哪，摆成改动树。易失的键 `keep` 才要（环境里还有别的进程）
    pub fn tree(&self, plain: &Registry, keep: bool) -> Vec<u8> {
        let mut out = Vec::new();
        differ(&self.root, Basis::Seed(&plain.root), keep, &mut out);
        out
    }

    /// 盖上 [`Registry::tree`] 摆出来的那一棵，从 `at` 起。要在种子接好以后、程序碰注册表以前
    pub fn lay_tree(&self, bytes: Held, at: usize) {
        let over = Over { bytes, at };
        // 根键没有上一层替它读头。和 lay_level 一样，头读不全就沿用种子的时间。
        let time = over.head().map(|head| head.time);
        let mut state = raw_lock(&self.root);
        match &mut state.seed {
            Some(seed) => {
                seed.over = Some(over);
                state.written = time.unwrap_or(seed.time);
            }
            None => lay(&self.root, &mut state, &over),
        }
    }
}
