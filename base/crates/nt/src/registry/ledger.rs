// SPDX-License-Identifier: LGPL-2.1-or-later
//! 几个进程共用一份注册表、关了再开也还在（ADR 0319）：每个进程照旧各有一棵树，树上每变一处记一笔账，
//! 账本（[`Ledger`]）大家共用、只往后加。要改的先拿账本的锁，把别人新记的照做一遍，再改、再记；要读的先看一眼
//! 有没有新的（[`Registry::fresh`]）。每个进程照同一个次序做同样的事，树就一样：同一个键几个进程一起建，只有一个说是新建的
//! （tools/nt-answers/regshare.c 的 `together_*`）。
//!
//! 账上用整条路径说是哪把键：账是有次序的，照做到这一笔时路径指着的就是记账的那个进程手里的那把。改名、删了重建都对得上，
//! 开着的句柄跟着自己那把键走，不跟着名字走（`renamed_*`、`gone_*`）。
//!
//! 易失的键也记在同一本上（文档「RegCreateKeyExW」的 REG_OPTION_VOLATILE：别的进程看得到，系统关了就没了）：环境里一个进程
//! 都没有了、下一个头一个开的把账压短（[`Registry::digest`]）时丢掉。

use super::*;

/// 账本：放在哪、怎么锁由底座那边做（文件和共用内存）
pub trait Ledger: Send + Sync + std::fmt::Debug {
    /// 有没有没照做过的。每个读注册表的调用都问，要快
    fn behind(&self) -> bool;
    /// 拿着锁（几个进程里只有一个拿得到）：先把没照做过的一笔笔交给 `apply`，再叫 `change`，它答的那几笔记上。答记上没有
    fn write(&self, apply: &mut dyn FnMut(&[u8]), change: &mut dyn FnMut() -> Vec<u8>) -> bool;
    /// 不拿锁，把没照做过的一笔笔交给 `apply`
    fn read(&self, apply: &mut dyn FnMut(&[u8]));
    /// 这个进程开始有人等着听了：以后别的进程记了新的，要来叫 [`Registry::fresh`]
    fn listen(&self);
    /// 写到盘上（文档「RegFlushKey」）
    fn flush(&self) -> bool;
}

/// 一笔账
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 哪把键，从根的下一层写起（`MACHINE\SOFTWARE\…`），根自己是空的
    pub path: Vec<u16>,
    /// 什么时候（[`State::written`] 那样的数）
    pub time: u64,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// 建了这把键
    Create {
        class: Vec<u16>,
        volatile: bool,
        link: bool,
    },
    /// 删了这把键，连它下面的（程序一次只能删空的，压短以后的一笔可以是整棵）
    Delete,
    /// 名字换成这个
    Rename(Vec<u16>),
    Set {
        name: Vec<u16>,
        kind: u32,
        data: Vec<u8>,
    },
    Unset(Vec<u16>),
    /// 只改最后写的时间
    Written,
    /// 安全描述符的字节
    Security(Vec<u8>),
}

/// 一笔的开头：整笔多长、校验，各 4 个字节
const HEAD: usize = 8;

/// 半笔、坏了的认得出来就行（机器忽然没电），不防人
fn sum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |sum: u32, &byte| (sum ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

/// 把整串账一笔笔拆开，交给 `each`；答好的到哪为止（后面的是半笔、坏的）
pub fn split(bytes: &[u8], mut each: impl FnMut(&[u8])) -> usize {
    let mut at = 0;
    while let Some(entry) = one(&bytes[at..]) {
        each(entry);
        at += entry.len();
    }
    at
}

/// 里面有没有建易失的键
pub fn has_volatile(bytes: &[u8]) -> bool {
    let mut found = false;
    split(bytes, |entry| {
        found |= matches!(Entry::read(entry), Some(Entry { what: What::Create { volatile: true, .. }, .. }));
    });
    found
}

/// 开头那一笔，连着头
fn one(bytes: &[u8]) -> Option<&[u8]> {
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let (length, check) = (word(0)? as usize, word(4)?);
    let entry = bytes.get(..length).filter(|_| length > HEAD)?;
    (sum(&entry[HEAD..]) == check).then_some(entry)
}

impl Entry {
    pub fn write(&self, out: &mut Vec<u8>) {
        fn text(out: &mut Vec<u8>, text: &[u16]) {
            data(out, &bytes(text));
        }
        fn data(out: &mut Vec<u8>, data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
        }
        let start = out.len();
        out.extend_from_slice(&[0; HEAD]);
        out.extend_from_slice(&self.time.to_le_bytes());
        text(out, &self.path);
        match &self.what {
            What::Create { class, volatile, link } => {
                out.push(1);
                out.push(u8::from(*volatile) | u8::from(*link) << 1);
                text(out, class);
            }
            What::Delete => out.push(2),
            What::Rename(name) => {
                out.push(3);
                text(out, name);
            }
            What::Set { name, kind, data: value } => {
                out.push(4);
                out.extend_from_slice(&kind.to_le_bytes());
                text(out, name);
                data(out, value);
            }
            What::Unset(name) => {
                out.push(5);
                text(out, name);
            }
            What::Written => out.push(6),
            What::Security(descriptor) => {
                out.push(7);
                data(out, descriptor);
            }
        }
        let length = (out.len() - start) as u32;
        let check = sum(&out[start + HEAD..]);
        out[start..start + 4].copy_from_slice(&length.to_le_bytes());
        out[start + 4..start + HEAD].copy_from_slice(&check.to_le_bytes());
    }

    /// [`split`] 交来的一笔。认不出来的（以后的底座写的）是 None
    pub fn read(entry: &[u8]) -> Option<Entry> {
        struct Rest<'a>(&'a [u8]);
        impl<'a> Rest<'a> {
            fn take(&mut self, size: usize) -> Option<&'a [u8]> {
                let (taken, rest) = self.0.split_at_checked(size)?;
                self.0 = rest;
                Some(taken)
            }
            fn number(&mut self) -> Option<u32> {
                Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
            }
            fn data(&mut self) -> Option<&'a [u8]> {
                let size = self.number()?;
                self.take(size as usize)
            }
            fn text(&mut self) -> Option<Vec<u16>> {
                Some(self.data()?.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect())
            }
        }
        let mut rest = Rest(entry.get(HEAD..)?);
        let time = u64::from_le_bytes(rest.take(8)?.try_into().ok()?);
        let path = rest.text()?;
        let what = match rest.take(1)?[0] {
            1 => {
                let flags = rest.take(1)?[0];
                What::Create { class: rest.text()?, volatile: flags & 1 != 0, link: flags & 2 != 0 }
            }
            2 => What::Delete,
            3 => What::Rename(rest.text()?),
            4 => {
                let kind = rest.number()?;
                What::Set { name: rest.text()?, kind, data: rest.data()?.to_vec() }
            }
            5 => What::Unset(rest.text()?),
            6 => What::Written,
            7 => What::Security(rest.data()?.to_vec()),
            _ => return None,
        };
        Some(Entry { path, time, what })
    }
}

/// 账上写的路径：从根的下一层写起
fn path_of(key: &Key) -> Vec<u16> {
    let whole = key.path();
    // `\REGISTRY\…`：去掉头一段
    let rest = whole.iter().skip(1).position(|&unit| unit == BACKSLASH).map(|at| &whole[at + 2..]);
    rest.unwrap_or(&[]).to_vec()
}

impl Registry {
    /// 接上账本，把上面记着的照做一遍。要在种子接好以后、程序碰注册表以前
    pub fn attach(&self, ledger: Box<dyn Ledger>) {
        if self.ledger.set(ledger).is_ok() {
            self.fresh();
        }
    }

    /// 别的进程改过的照做一遍，等着听的跟着响。每个读注册表的调用开头都叫，没有新的只看一个数
    pub fn fresh(&self) {
        let Some(ledger) = self.ledger.get().filter(|ledger| ledger.behind()) else { return };
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        ledger.read(&mut |entry| self.follow(entry));
    }

    /// 开始有人等着听（[`OpenKey::watch`]）了
    pub fn listen(&self) {
        if let Some(ledger) = self.ledger.get() {
            ledger.listen();
        }
    }

    /// 写到盘上（文档「RegFlushKey」）；没有账本的、写不了的答 false
    pub fn flush(&self) -> bool {
        self.ledger.get().is_some_and(|ledger| ledger.flush())
    }

    /// 改一处：先追上别人的，再叫 `change`，它答改成了什么样、要记的一笔（没变的不记）
    fn change<T>(&self, change: impl FnOnce() -> Result<(T, Option<Entry>), Status>) -> Result<T, Status> {
        let Some(ledger) = self.ledger.get() else { return change().map(|(value, _)| value) };
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut change, mut result) = (Some(change), None);
        let written = ledger.write(&mut |entry| self.follow(entry), &mut || {
            let mut out = Vec::new();
            let done = change.take().map(|change| change());
            if let Some(Ok((_, Some(entry)))) = &done {
                entry.write(&mut out);
            }
            result = done;
            out
        });
        let done = result.unwrap_or(Err(Status::REGISTRY_IO_FAILED));
        // 记不上（盘满了）：自己这棵已经改了，可是别的进程看不到、下次开也没有，不能说成了
        done.and_then(|(value, _)| if written { Ok(value) } else { Err(Status::REGISTRY_IO_FAILED) })
    }

    /// `NtCreateKey`（[`Registry::create_here`] 的规矩）。已经有的多数时候不用碰账本
    pub fn create(
        &self,
        start: Option<&Arc<Key>>,
        name: &[u16],
        class: &[u16],
        attributes: u32,
        options: u32,
    ) -> Result<(Arc<Key>, u32), Status> {
        self.fresh();
        if self.ledger.get().is_some() {
            if let Ok(key) = self.open_here(start, name, attributes) {
                return Ok((key, REG_OPENED_EXISTING_KEY));
            }
        }
        self.change(|| {
            let time = now();
            let (key, disposition) = self.create_here(start, name, class, attributes, options, time)?;
            let entry = (disposition == REG_CREATED_NEW_KEY).then(|| {
                key.touch();
                let (volatile, link) = (options & REG_OPTION_VOLATILE != 0, options & REG_OPTION_CREATE_LINK != 0);
                Entry { path: path_of(&key), time, what: What::Create { class: class.to_vec(), volatile, link } }
            });
            Ok(((key, disposition), entry))
        })
    }

    /// `NtSetValueKey`（[`Key::set_value`] 的规矩）
    pub fn set_value(&self, key: &Arc<Key>, name: &[u16], kind: u32, data: &[u8]) -> Result<(), Status> {
        self.fresh();
        // 写的和原来一样：什么都不用变
        if key.has(name, kind, data)? {
            return Ok(());
        }
        self.change(|| {
            let (time, path) = (now(), path_of(key));
            let entry = key.set_value_at(name, kind, data, time)?.then(|| {
                key.touch();
                Entry { path, time, what: What::Set { name: name.to_vec(), kind, data: data.to_vec() } }
            });
            Ok(((), entry))
        })
    }

    /// `NtDeleteValueKey`
    pub fn delete_value(&self, key: &Arc<Key>, name: &[u16]) -> Result<(), Status> {
        self.change(|| {
            let (time, path) = (now(), path_of(key));
            key.delete_value_at(name, time)?;
            key.touch();
            Ok(((), Some(Entry { path, time, what: What::Unset(name.to_vec()) })))
        })
    }

    /// `NtDeleteKey`
    pub fn delete(&self, key: &Arc<Key>) -> Result<(), Status> {
        self.change(|| {
            let (time, path, parent) = (now(), path_of(key), lock(key).parent.upgrade());
            key.delete_at(time)?;
            parent.iter().for_each(|parent| parent.touch());
            Ok(((), Some(Entry { path, time, what: What::Delete })))
        })
    }

    /// `NtRenameKey`（[`Key::rename_at`] 的规矩）
    pub fn rename(&self, key: &Arc<Key>, name: &[u16]) -> Result<(), Status> {
        self.change(|| {
            let (time, path) = (now(), path_of(key));
            key.rename_at(name, time)?;
            key.touch();
            Ok(((), Some(Entry { path, time, what: What::Rename(name.to_vec()) })))
        })
    }

    /// 改最后写的时间（`NtSetInformationKey/time_now`）
    pub fn set_written(&self, key: &Arc<Key>, time: u64) -> Result<(), Status> {
        self.change(|| {
            key.set_written(time)?;
            key.touch();
            Ok(((), Some(Entry { path: path_of(key), time, what: What::Written })))
        })
    }

    /// 建的时候给了安全描述符的：别的进程也换上
    pub fn note_security(&self, key: &Arc<Key>) {
        if !key.security.handed().is_empty() {
            self.secure(key, || Status::SUCCESS);
        }
    }

    /// 安全描述符换过了：别的进程也换上。`change` 是换的那一下
    pub fn secure(&self, key: &Arc<Key>, change: impl FnOnce() -> Status) -> Status {
        let done = self.change(|| {
            let status = change();
            let entry = (status == Status::SUCCESS).then(|| {
                key.touch();
                let what = What::Security(key.security.handed());
                Entry { path: path_of(key), time: lock(key).written, what }
            });
            Ok((status, entry))
        });
        done.unwrap_or_else(|status| status)
    }

    /// 照着整串账做一遍，不接账本
    pub fn follow_all(&self, bytes: &[u8]) {
        split(bytes, |entry| self.follow(entry));
    }

    /// 照着别人记的一笔做。做不成的（种子换过了，那把键没有）不管
    fn follow(&self, entry: &[u8]) {
        let Some(entry) = Entry::read(entry) else { return };
        let _ = self.redo(&entry);
    }

    /// 从根的下一层起的 `path` 指着的键。`make` 时没有的补上：换了运行时，程序自己写的不能因为原来那几层不在了就丢掉
    fn reach(&self, path: &[u16], make: bool, time: u64) -> Result<Arc<Key>, Status> {
        let mut key = Arc::clone(&self.root);
        for part in path.split(|&unit| unit == BACKSLASH).filter(|part| !part.is_empty()) {
            key = match key.child(part)? {
                Some(child) => child,
                None if make => self.create_here(Some(&key), part, &[], OBJ_OPENLINK, 0, time)?.0,
                None => return Err(Status::OBJECT_NAME_NOT_FOUND),
            };
        }
        Ok(key)
    }

    fn redo(&self, entry: &Entry) -> Result<(), Status> {
        let time = entry.time;
        let there = |make: bool| self.reach(&entry.path, make, time);
        match &entry.what {
            What::Create { class, volatile, link } => {
                let at = entry.path.iter().rposition(|&unit| unit == BACKSLASH);
                let (above, name) =
                    at.map_or((&[][..], &entry.path[..]), |at| (&entry.path[..at], &entry.path[at + 1..]));
                let parent = self.reach(above, true, time)?;
                let options =
                    if *volatile { REG_OPTION_VOLATILE } else { 0 } | if *link { REG_OPTION_CREATE_LINK } else { 0 };
                self.create_here(Some(&parent), name, class, OBJ_OPENLINK, options, time)?.0.touch();
            }
            What::Delete => {
                let key = there(false)?;
                let parent = lock(&key).parent.upgrade();
                key.delete_tree_at(time)?;
                parent.iter().for_each(|parent| parent.touch());
            }
            What::Rename(name) => {
                let key = there(false)?;
                key.rename_at(name, time)?;
                key.touch();
            }
            What::Set { name, kind, data } => {
                let key = there(true)?;
                key.set_value_at(name, *kind, data, time)?;
                key.touch();
            }
            What::Unset(name) => {
                let key = there(false)?;
                key.delete_value_at(name, time)?;
                key.touch();
            }
            What::Written => {
                let key = there(false)?;
                key.set_written(time)?;
                key.touch();
            }
            What::Security(descriptor) => {
                let key = there(true)?;
                key.security.take_over(descriptor);
                key.touch();
            }
        }
        Ok(())
    }

    /// 把账压短：和 `plain`（只接了种子、没照过账的一份）比，差在哪几处就记哪几笔，照做一遍还是现在的样子。易失的不要。
    /// 只在没有别的进程时用：别的进程照的是旧的那一串
    pub fn digest(&self, plain: &Registry) -> Vec<u8> {
        let mut out = Vec::new();
        differ(&self.root, Some(&plain.root), &mut Vec::new(), &mut out);
        out
    }
}

/// `key` 和种子里的 `plain`（没有的是 None）差在哪，记进 `out`。`path` 是它的路径
fn differ(key: &Arc<Key>, plain: Option<&Arc<Key>>, path: &mut Vec<u16>, out: &mut Vec<u8>) {
    let (written, children, whole) = {
        let me = lock(key);
        (me.written, me.children.clone(), me.touched || plain.is_none())
    };
    let old_children = plain.map_or(Vec::new(), |plain| lock(plain).children.clone());
    let mut say = |path: &[u16], what: What| Entry { path: path.to_vec(), time: written, what }.write(out);
    if whole {
        let (me, old) = (lock(key), plain.map(|plain| lock(plain)));
        if old.is_none() {
            say(path, What::Create { class: key.class.clone(), volatile: false, link: me.link });
        }
        let before = old.as_ref().map_or(&[][..], |old| &old.values);
        let named = |all: &[Value], name: &[u16]| all.iter().any(|value| same_name(&value.name, name));
        // 列出来照先后次序（regshare.c 的 order_values）：种子里还在的照原来的次序，从头一个对不上的起都去掉再写一遍
        let (gone, kept): (Vec<&Value>, Vec<&Value>) = before.iter().partition(|old| !named(&me.values, &old.name));
        let in_order = kept.iter().zip(&me.values).take_while(|(old, new)| same_name(&old.name, &new.name)).count();
        for value in gone.iter().chain(&kept[in_order..]) {
            say(path, What::Unset(value.name.clone()));
        }
        for (i, value) in me.values.iter().enumerate() {
            let same = i < in_order && kept[i].kind == value.kind && kept[i].data == value.data;
            if !same {
                say(path, What::Set { name: value.name.clone(), kind: value.kind, data: value.data.clone() });
            }
        }
        let descriptor = key.security.handed();
        if !descriptor.is_empty() {
            say(path, What::Security(descriptor));
        }
    }
    // 名字的大小写、类名改不了：不一样的是删了、改名走了以后另建的，整把重来
    let find = |child: &Child, children: &[Child]| {
        let at = children.binary_search_by(|c| c.folded.cmp(&child.folded)).ok()?;
        let found = &children[at].key;
        (found.class == child.key.class && found.name() == child.key.name()).then(|| Arc::clone(found))
    };
    let length = path.len();
    let step = |path: &mut Vec<u16>, name: &[u16]| {
        if length != 0 {
            path.push(BACKSLASH);
        }
        path.extend_from_slice(name);
    };
    for gone in old_children.iter().filter(|gone| find(gone, &children).is_none()) {
        step(path, &gone.key.name());
        say(path, What::Delete);
        path.truncate(length);
    }
    for child in &children {
        let plain = find(child, &old_children);
        let changed = {
            let state = raw_lock(&child.key);
            !state.volatile && (state.touched || state.below || plain.is_none())
        };
        if changed {
            step(path, &child.key.name());
            differ(&child.key, plain.as_ref(), path, out);
            path.truncate(length);
        }
    }
    // 最后才写时间：上面写值、建子键、删子键都动它
    Entry { path: path.clone(), time: written, what: What::Written }.write(out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// 假的账本：一串字节，几个「进程」（[`Registry`]）各记着自己读到哪
    #[derive(Debug, Default, Clone)]
    struct Book(Arc<Mutex<Vec<u8>>>);
    #[derive(Debug)]
    struct Reader(Book, AtomicUsize);

    impl Reader {
        fn catch_up(&self, bytes: &[u8], apply: &mut dyn FnMut(&[u8])) {
            let from = self.1.load(Ordering::Relaxed);
            let used = split(&bytes[from..], apply);
            assert_eq!(from + used, bytes.len(), "账上有拆不开的");
            self.1.store(from + used, Ordering::Relaxed);
        }
    }
    impl Ledger for Reader {
        fn behind(&self) -> bool {
            self.0 .0.lock().unwrap().len() != self.1.load(Ordering::Relaxed)
        }
        fn write(&self, apply: &mut dyn FnMut(&[u8]), change: &mut dyn FnMut() -> Vec<u8>) -> bool {
            let mut bytes = self.0 .0.lock().unwrap();
            self.catch_up(&bytes, apply);
            bytes.extend(change());
            self.1.store(bytes.len(), Ordering::Relaxed);
            true
        }
        fn read(&self, apply: &mut dyn FnMut(&[u8])) {
            self.catch_up(&self.0 .0.lock().unwrap().clone(), apply);
        }
        fn listen(&self) {}
        fn flush(&self) -> bool {
            true
        }
    }

    const USER: &str = "S-1-5-21-1-2-3-1000";
    const HOME: &str = r"\REGISTRY\MACHINE\SOFTWARE\Vendor";

    /// 只接了种子的一份：Vendor 下面有两层、几个值
    fn plain() -> Registry {
        let first = Registry::new(USER);
        for (path, value) in [("", "a"), ("", "b"), ("", "c"), (r"\One", "x"), (r"\One\Deep", "y"), (r"\Two", "z")] {
            let mut key = first.create(None, &wide(HOME), &[], 0, 0).unwrap().0;
            for part in path.split('\\').filter(|part| !part.is_empty()) {
                key = first.create(Some(&key), &wide(part), &[], 0, 0).unwrap().0;
            }
            key.set_value(&wide(value), 1, &[1, 2, 3]).unwrap();
        }
        let registry = Registry::new(USER);
        assert!(registry.attach_seed(first.to_seed().into(), 77));
        registry
    }
    fn process(book: &Book) -> Registry {
        let registry = plain();
        registry.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
        registry
    }
    fn open(registry: &Registry, path: &str) -> Result<Arc<Key>, Status> {
        registry.fresh();
        registry.open(None, &wide(&format!("{HOME}{path}")), 0)
    }
    fn make(registry: &Registry, path: &str, options: u32) -> Result<(Arc<Key>, u32), Status> {
        registry.create(None, &wide(&format!("{HOME}{path}")), &wide("class"), 0, options)
    }
    /// 整棵树写成字：名字、类名、时间、值、安全描述符，照列出来的次序。易失的写不写看 `volatile`
    fn tell(key: &Arc<Key>, volatile: bool, times: bool) -> Vec<String> {
        let path = String::from_utf16_lossy(&key.path());
        let (mut out, children) = {
            let me = lock(key);
            let values: Vec<_> =
                me.values.iter().map(|v| (String::from_utf16_lossy(&v.name), v.kind, &v.data)).collect();
            let time = if times { me.written } else { 0 };
            let line = format!(
                "{path} {} {time} {} {values:?} {:?}",
                String::from_utf16_lossy(&key.class),
                me.volatile,
                key.security.handed()
            );
            (vec![line], me.children.clone())
        };
        for child in children.iter().filter(|child| volatile || !raw_lock(&child.key).volatile) {
            out.extend(tell(&child.key, volatile, times));
        }
        out
    }
    fn vendor(registry: &Registry, volatile: bool) -> Vec<String> {
        tell(&open(registry, "").unwrap(), volatile, false)
    }

    /// 一个进程写的，别的马上读得到；只有一个说是新建的；开着的句柄看得到，删了、改名了的跟着走
    /// （regshare.c 的 child_、together_、gone_、renamed_）
    #[test]
    fn what_one_process_writes_the_others_read() {
        let book = Book::default();
        let (a, b) = (process(&book), process(&book));
        let (mine, first) = make(&a, r"\New", 0).unwrap();
        a.set_value(&mine, &wide("v"), 4, &[7, 0, 0, 0]).unwrap();
        let (theirs, second) = make(&b, r"\New", 0).unwrap();
        assert_eq!((first, second), (REG_CREATED_NEW_KEY, REG_OPENED_EXISTING_KEY));
        assert_eq!(theirs.value(&wide("V")), Ok((4, vec![7, 0, 0, 0])));
        assert_eq!(vendor(&a, true), vendor(&b, true));
        // 对面开着的句柄：值、改名、删
        b.set_value(&theirs, &wide("v"), 4, &[8, 0, 0, 0]).unwrap();
        b.delete_value(&open(&b, "").unwrap(), &wide("b")).unwrap();
        a.fresh();
        assert_eq!(mine.value(&wide("v")), Ok((4, vec![8, 0, 0, 0])));
        assert_eq!(open(&a, "").unwrap().value(&wide("b")), Err(Status::OBJECT_NAME_NOT_FOUND));
        b.rename(&theirs, &wide("Other")).unwrap();
        assert_eq!(open(&a, r"\New").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        assert!(Arc::ptr_eq(&open(&a, r"\Other").unwrap(), &mine));
        b.delete(&theirs).unwrap();
        a.fresh();
        assert_eq!(mine.value(&wide("v")), Err(Status::KEY_DELETED));
        assert_eq!(a.set_value(&mine, &wide("v"), 4, &[]), Err(Status::KEY_DELETED));
        // 重建的是另一把
        make(&b, r"\Other", 0).unwrap();
        assert!(!Arc::ptr_eq(&open(&a, r"\Other").unwrap(), &mine));
        assert_eq!(mine.value(&wide("v")), Err(Status::KEY_DELETED));
        // 开得晚的照着账做一遍，时间也一样
        assert_eq!(tell(&open(&process(&book), "").unwrap(), true, true), tell(&open(&a, "").unwrap(), true, true));
    }

    /// 没变的不记账：写一样的值、打开已经有的
    #[test]
    fn nothing_is_written_down_when_nothing_changes() {
        let book = Book::default();
        let a = process(&book);
        make(&a, "", 0).unwrap();
        a.set_value(&open(&a, "").unwrap(), &wide("A"), 1, &[1, 2, 3]).unwrap();
        assert_eq!(make(&a, r"\One\None\Deeper", 0).unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        assert_eq!(a.delete_value(&open(&a, "").unwrap(), &wide("none")), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(a.delete(&open(&a, r"\One").unwrap()), Err(Status::CANNOT_DELETE));
        assert_eq!(book.0.lock().unwrap().len(), 0);
    }

    /// 别的进程改的，等着听的也响：值、建子键、删子键；只听这一层的，下面的不响（regshare.c 的 hears_）
    #[test]
    fn watches_hear_other_processes() {
        let book = Book::default();
        let (a, b) = (process(&book), process(&book));
        for (tree, filter, change, rings) in [
            (false, REG_NOTIFY_CHANGE_LAST_SET, 0, true),
            (false, REG_NOTIFY_CHANGE_NAME, 0, false),
            (false, REG_NOTIFY_CHANGE_NAME, 1, true),
            (false, REG_NOTIFY_CHANGE_NAME, 2, true),
            (false, REG_NOTIFY_CHANGE_LAST_SET, 3, false),
            (true, REG_NOTIFY_CHANGE_LAST_SET, 3, true),
        ] {
            let opened = OpenKey::new(open(&a, "").unwrap());
            let event = Arc::new(crate::Event::new(true, false));
            opened.watch(None, filter, tree, Arc::clone(&event)).unwrap();
            let there = open(&b, "").unwrap();
            match change {
                0 => b.set_value(&there, &wide("a"), 4, &[u8::from(tree), filter as u8]).unwrap(),
                1 => drop(make(&b, r"\Heard", 0).unwrap()),
                2 => b.delete(&open(&b, r"\Heard").unwrap()).unwrap(),
                _ => b.set_value(&open(&b, r"\Two").unwrap(), &wide("z"), 4, &[u8::from(tree)]).unwrap(),
            }
            assert!(!event.is_set());
            a.fresh();
            assert_eq!(event.is_set(), rings, "{tree} {filter} {change}");
        }
        // 听着的那把键自己被删了，等什么的都响
        make(&b, r"\Heard", 0).unwrap();
        for filter in [REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME] {
            let opened = OpenKey::new(make(&a, r"\Heard", 0).unwrap().0);
            let event = Arc::new(crate::Event::new(true, false));
            opened.watch(None, filter, false, Arc::clone(&event)).unwrap();
            b.delete(&open(&b, r"\Heard").unwrap()).unwrap();
            a.fresh();
            assert!(event.is_set(), "{filter}");
        }
    }

    /// 易失的：别的进程看得到；下面只能建易失的（regshare.c 的 volatile_）；压短时丢掉，不易失的留着
    #[test]
    fn volatile_keys_are_shared_but_not_kept() {
        let book = Book::default();
        let (a, b) = (process(&book), process(&book));
        let (key, _) = make(&a, r"\Gone", REG_OPTION_VOLATILE).unwrap();
        a.set_value(&key, &wide("v"), 1, &[1]).unwrap();
        assert_eq!(make(&b, r"\Gone\Stays", 0).unwrap_err(), Status::CHILD_MUST_BE_VOLATILE);
        make(&b, r"\Gone\Too", REG_OPTION_VOLATILE).unwrap();
        make(&b, r"\Stays", 0).unwrap();
        let kept = b.digest(&plain());
        let after = process(&Book(Arc::new(Mutex::new(kept))));
        assert_eq!(vendor(&after, true), vendor(&b, false));
        assert_eq!(open(&after, r"\Gone").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        open(&after, r"\Stays").unwrap();
    }

    /// 乱改一通：两个进程轮流来，几棵树一直一样；压短的账照做一遍，和一直开着的一样（连次序、时间），再压一次不变
    #[test]
    fn short_and_long_ledgers_end_the_same() {
        let mut seed = 0x1234_5678_9abc_def1u64;
        let mut roll = move |most: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % most
        };
        let mut kinds = [0; 7];
        for _ in 0..60 {
            let book = Book::default();
            let two = [process(&book), process(&book)];
            for _ in 0..80 {
                let r = &two[roll(2) as usize];
                let parts = ["One", "Two", "deep", "New", "ONE"];
                let path: String = (0..roll(3)).map(|_| format!("\\{}", parts[roll(5) as usize])).collect();
                let name = wide(["a", "B", "c", "x", ""][roll(5) as usize]);
                let Ok(key) = open(r, &path) else {
                    let _ = make(r, &path, if roll(6) == 0 { REG_OPTION_VOLATILE } else { 0 });
                    continue;
                };
                let kind = roll(7) as usize;
                let done = match kind {
                    0 | 1 => r.set_value(&key, &name, roll(3) as u32, &vec![roll(4) as u8; roll(4) as usize]).is_ok(),
                    2 => r.delete_value(&key, &name).is_ok(),
                    3 => !path.is_empty() && r.delete(&key).is_ok(),
                    4 => !path.is_empty() && r.rename(&key, &wide(parts[roll(5) as usize])).is_ok(),
                    5 => r.set_written(&key, roll(1 << 40)).is_ok(),
                    _ => make(r, &format!("{path}\\{}", parts[roll(5) as usize]), 0).is_ok(),
                };
                kinds[kind] += usize::from(done);
            }
            let all = |r: &Registry, volatile| tell(&open(r, "").unwrap(), volatile, true);
            assert_eq!(all(&two[0], true), all(&two[1], true));
            assert_eq!(all(&process(&book), true), all(&two[0], true));
            let short = Book(Arc::new(Mutex::new(two[0].digest(&plain()))));
            let after = process(&short);
            assert_eq!(all(&after, true), all(&two[0], false));
            assert_eq!(after.digest(&plain()), *short.0.lock().unwrap());
        }
        assert!(kinds.iter().all(|&n| n > 50), "每一种都要真的做成过：{kinds:?}");
    }

    /// 种子换过了（换了运行时）：程序写的还在，原来那几层没有了也补上
    #[test]
    fn what_programs_wrote_survives_a_new_seed() {
        let book = Book::default();
        let a = process(&book);
        a.set_value(&open(&a, r"\One\Deep").unwrap(), &wide("mine"), 1, &[9]).unwrap();
        make(&a, r"\One\Deep\Mine", 0).unwrap();
        a.delete(&open(&a, r"\Two").unwrap()).unwrap();
        let fresh = Registry::new(USER);
        fresh.attach(Box::new(Reader(book, AtomicUsize::new(0))));
        assert_eq!(open(&fresh, r"\One\Deep").unwrap().value(&wide("mine")), Ok((1, vec![9])));
        open(&fresh, r"\One\Deep\Mine").unwrap();
    }

    /// 半笔、坏了的停在它前面，前面的都在；以后的底座多写的一种跳过去
    #[test]
    fn torn_entries_end_the_ledger() {
        let set = |n: u8| Entry {
            path: wide(r"MACHINE\SOFTWARE\Vendor"),
            time: 5,
            what: What::Set { name: wide("a"), kind: 3, data: vec![n; 9] },
        };
        let mut bytes = Vec::new();
        set(1).write(&mut bytes);
        let first = bytes.len();
        set(2).write(&mut bytes);
        let mut seen = Vec::new();
        assert_eq!(split(&bytes, |entry| seen.push(Entry::read(entry).unwrap())), bytes.len());
        assert_eq!(seen, [set(1), set(2)]);
        for cut in first..bytes.len() {
            assert_eq!(split(&bytes[..cut], |_| {}), first);
        }
        for at in first..bytes.len() {
            let mut bad = bytes.clone();
            bad[at] ^= 0x40;
            assert_eq!(split(&bad, |_| {}), first, "第 {at} 个字节坏了");
        }
        assert_eq!(split(&[0; 64], |_| {}), 0);
    }
}
