// SPDX-License-Identifier: LGPL-2.1-or-later
//! 几个进程共用一份注册表、关了再开也还在（ADR 0318）：每个进程照旧各有一棵树，树上每变一处记一笔账，
//! 账本（[`Ledger`]）大家共用、只往后加。要改的先拿账本的锁，把别人新记的照做一遍，再改、再记；要读的先看一眼
//! 有没有新的（[`Registry::fresh`]）。每个进程照同一个次序做同样的事，树就一样：同一个键几个进程一起建，只有一个说是新建的
//! （tools/nt-answers/regshare.c 的 `together_*`）。
//!
//! 账上用整条路径说是哪把键：账是有次序的，照做到这一笔时路径指着的就是记账的那个进程手里的那把。改名、删了重建都对得上，
//! 开着的句柄跟着自己那把键走，不跟着名字走（`renamed_*`、`gone_*`）。
//!
//! 易失的键也记在同一本上（文档「RegCreateKeyExW」的 REG_OPTION_VOLATILE：别的进程看得到，系统关了就没了）：环境里一个进程
//! 都没有了、下一个头一个开的丢掉它们。
//!
//! 账长了压成一棵改动树（[`super::tree`]），接在账上当一笔（[`tree_entry`]）：开着的进程跳过它，新开的从它起、只照做它后面的。

use super::*;

/// 账本：放在哪、怎么锁由底座那边做（文件和共用内存）
pub trait Ledger: Send + Sync + std::fmt::Debug {
    /// 接上时先盖上的改动树（[`super::tree`]），从第几个字节起。[`Ledger::read`] 从它后面那一笔起
    fn tree(&self) -> Option<(tree::Held, usize)>;
    /// 有没有没照做过的。每个读注册表的调用都问，要快
    fn behind(&self) -> bool;
    /// 拿着锁（几个进程里只有一个拿得到）：先把没照做过的一笔笔交给 `apply`，再叫 `change`，它答的那一笔记上，
    /// 不会长过 `most` 个字节。答记上没有。盘满了、锁不上的要在叫 `change` 以前就看出来：叫了就改了，收不回
    fn write(&self, most: usize, apply: &mut dyn FnMut(&[u8]), change: &mut dyn FnMut() -> Vec<u8>) -> bool;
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

/// 半笔、坏了的认得出来就行（机器忽然没电），不防人。八个字节一算：改动树几 MB 也要核对
fn sum(bytes: &[u8]) -> u32 {
    const TIMES: u64 = 0x9e37_79b9_7f4a_7c15;
    let mix = |sum: u64, word: u64| (sum ^ word).wrapping_mul(TIMES).rotate_left(29);
    let (words, rest) = bytes.as_chunks::<8>();
    let sum = words.iter().fold(bytes.len() as u64, |sum, word| mix(sum, u64::from_le_bytes(*word)));
    let sum = mix(rest.iter().fold(sum, |sum, &byte| mix(sum, u64::from(byte))), 0);
    (sum ^ sum >> 32) as u32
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

/// 改动树在自己那一笔里从第几个字节起：开头、时间、空的路径、种类
const TREE_AT: usize = HEAD + 8 + 4 + 1;
const TREE: u8 = 8;

/// 把一棵改动树包成一笔
pub fn tree_entry(tree: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(TREE_AT + tree.len());
    out.resize(TREE_AT - 1, 0);
    out.push(TREE);
    out.extend_from_slice(tree);
    seal(&mut out, 0);
    out
}

/// `entry` 是包着改动树的一笔：树从第几个字节起
pub fn tree_in(entry: &[u8]) -> Option<usize> {
    (*entry.get(TREE_AT - 1)? == TREE).then_some(TREE_AT)
}

/// 开头写着这一笔多长：不核对，只用来跳过
pub fn length(entry: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(entry.get(..4)?.try_into().ok()?) as usize)
}

/// 从 `start` 起是一笔，把开头的长度、校验填上
fn seal(out: &mut [u8], start: usize) {
    let length = (out.len() - start) as u32;
    let check = sum(&out[start + HEAD..]);
    out[start..start + 4].copy_from_slice(&length.to_le_bytes());
    out[start + 4..start + HEAD].copy_from_slice(&check.to_le_bytes());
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
        seal(out, start);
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
        if let Some((tree, at)) = ledger.tree() {
            self.lay_tree(tree, at);
        }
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

    /// 改的记在账本上，留得到下一次
    pub fn is_kept(&self) -> bool {
        self.ledger.get().is_some()
    }

    /// 改一处：先追上别人的，再叫 `change`，它答改成了什么样、要记的一笔（没变的不记）。`parts` 是这一笔里长短不定的几样
    /// 一共多少字节，路径不算
    fn change<T>(
        &self,
        key: &Key,
        parts: usize,
        change: impl FnOnce() -> Result<(T, Option<Entry>), Status>,
    ) -> Result<T, Status> {
        let Some(ledger) = self.ledger.get() else { return change().map(|(value, _)| value) };
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut change, mut result) = (Some(change), None);
        // 路径在照做别人的时候还会变（上面的改了名）：一段名字最长 255 个字，留够
        let most = 1024 + 4 * key.path().len() + parts;
        let written = ledger.write(most, &mut |entry| self.follow(entry), &mut || {
            let mut out = Vec::new();
            let done = change.take().map(|change| change());
            if let Some(Ok((_, Some(entry)))) = &done {
                entry.write(&mut out);
                debug_assert!(out.len() <= most, "{} > {most}", out.len());
            }
            result = done;
            out
        });
        let done = result.unwrap_or(Err(Status::REGISTRY_IO_FAILED));
        // 记不上：别的进程看不到、下次开也没有，不能说成了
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
        let link = options & REG_OPTION_CREATE_LINK != 0;
        // 建在哪把下面：可能穿过了链接，路径比给的长
        let above = match self.find(start, name, attributes | if link { OBJ_OPENLINK } else { 0 }, 0)? {
            (_, None) if link => return Err(Status::OBJECT_NAME_COLLISION),
            (key, None) => return Ok((key, REG_OPENED_EXISTING_KEY)),
            (above, Some(_)) => above,
        };
        self.change(&above, 2 * (name.len() + class.len()), || {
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
        key.takes(name, kind, data)?;
        // 写的和原来一样：什么都不用变
        if key.has(name, kind, data)? {
            return Ok(());
        }
        self.change(key, 2 * name.len() + data.len(), || {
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
        self.change(key, 2 * name.len(), || {
            let (time, path) = (now(), path_of(key));
            key.delete_value_at(name, time)?;
            key.touch();
            Ok(((), Some(Entry { path, time, what: What::Unset(name.to_vec()) })))
        })
    }

    /// `NtDeleteKey`
    pub fn delete(&self, key: &Arc<Key>) -> Result<(), Status> {
        self.change(key, 0, || {
            let (time, path, parent) = (now(), path_of(key), lock(key).parent.upgrade());
            key.delete_at(time)?;
            parent.iter().for_each(|parent| parent.touch());
            Ok(((), Some(Entry { path, time, what: What::Delete })))
        })
    }

    /// `NtRenameKey`（[`Key::rename_at`] 的规矩）
    pub fn rename(&self, key: &Arc<Key>, name: &[u16]) -> Result<(), Status> {
        self.change(key, 2 * name.len(), || {
            let (time, path) = (now(), path_of(key));
            key.rename_at(name, time)?;
            key.touch();
            lock(key).moved = true;
            Ok(((), Some(Entry { path, time, what: What::Rename(name.to_vec()) })))
        })
    }

    /// 改最后写的时间（`NtSetInformationKey/time_now`）
    pub fn set_written(&self, key: &Arc<Key>, time: u64) -> Result<(), Status> {
        self.change(key, 0, || {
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
        // 一份描述符里两张表，各最长 64 KB（文档「ACL」的 AclSize 是 16 位）
        let done = self.change(key, 160 << 10, || {
            // 键删了：答 1018，什么都不换（regshare.c 的 gone_guard）
            if lock(key).deleted {
                return Err(Status::KEY_DELETED);
            }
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
                // 链接下面没有自己的键：以前的账记的时候它还是平常的键（以前的种子），照现在的走到那头去
                None if make => self.create_here(Some(&key), part, &[], OBJ_OPENLINK, 0, time)?.0,
                None => self.open_here(Some(&key), part, OBJ_OPENLINK)?,
            };
        }
        Ok(key)
    }

    fn redo(&self, entry: &Entry) -> Result<(), Status> {
        let time = entry.time;
        let there = |make: bool| self.reach(&entry.path, make, time);
        // 链接自己只有目标那一个值，别的值是它还是平常的键时写的：照现在的写到那头去
        let holding = |make: bool, name: &[u16]| {
            let key = there(make)?;
            if same_name(name, &wide(view::LINK_VALUE)) {
                Ok(key)
            } else {
                self.open_here(Some(&key), &[], 0)
            }
        };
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
                lock(&key).moved = true;
            }
            What::Set { name, kind, data } => {
                let key = holding(true, name)?;
                lock(&key).before_filled(name);
                key.set_value_at(name, *kind, data, time)?;
                key.touch();
            }
            What::Unset(name) => {
                let key = holding(false, name)?;
                let unfilled = lock(&key).before_filled(name);
                let done = key.delete_value_at(name, time);
                if done.is_ok() || unfilled {
                    key.touch();
                }
                done?;
            }
            What::Written => {
                let key = there(false)?;
                key.set_written(time)?;
                key.touch();
            }
            What::Security(descriptor) => {
                let key = there(false)?;
                key.security.take_over(descriptor);
                key.touch();
            }
        }
        Ok(())
    }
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
        fn tree(&self) -> Option<(tree::Held, usize)> {
            None
        }
        fn behind(&self) -> bool {
            self.0 .0.lock().unwrap().len() != self.1.load(Ordering::Relaxed)
        }
        fn write(&self, most: usize, apply: &mut dyn FnMut(&[u8]), change: &mut dyn FnMut() -> Vec<u8>) -> bool {
            let mut bytes = self.0 .0.lock().unwrap();
            self.catch_up(&bytes, apply);
            let change = change();
            assert!(change.len() <= most);
            bytes.extend(change);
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
        seeded(&[])
    }
    /// 种子里还多着 `more` 的
    fn seeded(more: &[(&str, &str)]) -> Registry {
        let first = Registry::new(USER);
        let own = [("", "a"), ("", "b"), ("", "c"), (r"\One", "x"), (r"\One\Deep", "y"), (r"\Two", "z")];
        for (path, value) in own.iter().chain(&[(r"\Other\Deep", "w")]).chain(more).copied() {
            let mut key = first.create(None, &wide(HOME), &[], 0, 0).unwrap().0;
            for part in path.split('\\').filter(|part| !part.is_empty()) {
                key = first.create(Some(&key), &wide(part), &[], 0, 0).unwrap().0;
            }
            key.set_value(&wide(value), 1, &[1, 2, 3]).unwrap();
        }
        // 登记字体的那把上面的几层
        for (at, _) in FONTS_KEY.match_indices('\\').skip(3) {
            first.create(None, &wide(&FONTS_KEY[..at]), &[], 0, 0).unwrap();
        }
        let registry = Registry::new(USER);
        assert!(registry.attach_seed(std::sync::Arc::new(first.to_seed()), 77));
        registry.create_font_replacements_key(USER, 77);
        registry.create_fonts_key(77);
        registry
    }
    fn process(book: &Book) -> Registry {
        let registry = plain();
        registry.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
        registry
    }
    /// 接着一棵改动树的
    fn from_tree(tree: Vec<u8>) -> Registry {
        let registry = plain();
        registry.lay_tree(Arc::new(tree), 0);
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
    /// 一份安全描述符：谁都行，权限是 `mask`（文档「SECURITY_DESCRIPTOR_RELATIVE」「ACL」「ACCESS_ALLOWED_ACE」的摆法）
    fn descriptor(mask: u8) -> Vec<u8> {
        let everyone = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        let head = [1, 0, 4, 0x80, 20, 0, 0, 0, 32, 0, 0, 0, 0, 0, 0, 0, 44, 0, 0, 0];
        let list = [2, 0, 28, 0, 1, 0, 0, 0, 0, 0, 20, 0, mask, 0, 0, 0];
        [&head[..], &everyone, &everyone, &list, &everyone].concat()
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
        b.rename(&theirs, &wide("Moved")).unwrap();
        assert_eq!(open(&a, r"\New").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        assert!(Arc::ptr_eq(&open(&a, r"\Moved").unwrap(), &mine));
        b.delete(&theirs).unwrap();
        a.fresh();
        assert_eq!(mine.value(&wide("v")), Err(Status::KEY_DELETED));
        assert_eq!(a.set_value(&mine, &wide("v"), 4, &[]), Err(Status::KEY_DELETED));
        // 重建的是另一把
        make(&b, r"\Moved", 0).unwrap();
        assert!(!Arc::ptr_eq(&open(&a, r"\Moved").unwrap(), &mine));
        assert_eq!(mine.value(&wide("v")), Err(Status::KEY_DELETED));
        // 开得晚的照着账做一遍，时间也一样
        assert_eq!(tell(&open(&process(&book), "").unwrap(), true, true), tell(&open(&a, "").unwrap(), true, true));
    }

    /// 盘满了、记不上：答错误，不能说成了（别的进程看不到、下次开也没有）
    #[test]
    fn a_change_that_cannot_be_written_down_fails() {
        #[derive(Debug)]
        struct Full;
        impl Ledger for Full {
            fn tree(&self) -> Option<(tree::Held, usize)> {
                None
            }
            fn behind(&self) -> bool {
                false
            }
            fn write(&self, _: usize, _: &mut dyn FnMut(&[u8]), _: &mut dyn FnMut() -> Vec<u8>) -> bool {
                false
            }
            fn read(&self, _: &mut dyn FnMut(&[u8])) {}
            fn listen(&self) {}
            fn flush(&self) -> bool {
                false
            }
        }
        let a = plain();
        a.attach(Box::new(Full));
        let key = open(&a, "").unwrap();
        let failed = Err(Status::REGISTRY_IO_FAILED);
        // 再试一次还是做不成：自己这棵也没改
        assert_eq!([(); 2].map(|()| a.set_value(&key, &wide("a"), 1, &[9])), [failed; 2]);
        assert_eq!(key.value(&wide("a")), Ok((1, vec![1, 2, 3])));
        assert_eq!(a.delete_value(&key, &wide("b")), failed);
        assert_eq!([(); 2].map(|()| make(&a, r"\New", 0).map(|_| ())), [failed; 2]);
        assert_eq!([(); 2].map(|()| a.delete(&open(&a, r"\Two").unwrap())), [failed; 2]);
        assert_eq!(a.set_value(&key, &wide("c"), 1, &[1, 2, 3]), Ok(()), "没变的用不着记");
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
            let opened = OpenKey::new(open(&a, "").unwrap(), 0);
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
            let opened = OpenKey::new(make(&a, r"\Heard", 0).unwrap().0, 0);
            let event = Arc::new(crate::Event::new(true, false));
            opened.watch(None, filter, false, Arc::clone(&event)).unwrap();
            b.delete(&open(&b, r"\Heard").unwrap()).unwrap();
            a.fresh();
            assert!(event.is_set(), "{filter}");
        }
    }

    /// 易失的：别的进程看得到；下面只能建易失的（regshare.c 的 passing_）；还有别的进程时压短的也有它，都关了才丢掉
    #[test]
    fn volatile_keys_are_shared_but_not_kept() {
        let book = Book::default();
        let (a, b) = (process(&book), process(&book));
        let (key, _) = make(&a, r"\Gone", REG_OPTION_VOLATILE).unwrap();
        a.set_value(&key, &wide("v"), 1, &[1]).unwrap();
        assert_eq!(make(&b, r"\Gone\Stays", 0).unwrap_err(), Status::CHILD_MUST_BE_VOLATILE);
        make(&b, r"\Gone\Too", REG_OPTION_VOLATILE).unwrap();
        make(&b, r"\Stays", 0).unwrap();
        let whole = b.tree(&plain(), true);
        assert!(tree::has_volatile(&whole));
        let after = from_tree(whole);
        assert_eq!(vendor(&after, true), vendor(&b, true));
        // 没展开过的一整段里也要挑出来
        a.fresh();
        for from in [b, after, from_tree(a.tree(&plain(), true))] {
            let kept = from.tree(&plain(), false);
            assert!(!tree::has_volatile(&kept));
            let after = from_tree(kept);
            assert_eq!(vendor(&after, true), vendor(&from, false));
            assert_eq!(open(&after, r"\Gone").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
            open(&after, r"\Stays").unwrap();
        }
    }

    /// 种子里的键删了、同名另建一把易失的：都关了以后是删了，不是种子里那把又回来
    #[test]
    fn a_volatile_key_in_place_of_a_seeded_one() {
        let a = process(&Book::default());
        a.delete(&open(&a, r"\Two").unwrap()).unwrap();
        let path = wide(&format!(r"{HOME}\Two"));
        a.create(None, &path, &[], 0, REG_OPTION_VOLATILE).unwrap();
        for keep in [true, false] {
            let after = from_tree(a.tree(&plain(), keep));
            assert_eq!(vendor(&after, true), vendor(&a, keep));
            assert_eq!(open(&after, r"\Two").is_ok(), keep);
        }
    }

    /// 乱改一通：两个进程轮流来，几棵树一直一样；压成改动树、接上它的，和一直开着的一样（连次序、时间），再压一次不变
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
                let parts = ["One", "Two", "deep", "Other", "ONE"];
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
            for keep in [true, false] {
                let short = two[0].tree(&plain(), keep);
                assert_eq!(from_tree(short.clone()).tree(&plain(), keep), short, "没展开过的原样抄");
                // 只展开几把，再压：展开过的重写、没展开过的抄，合起来还是那一棵
                let some = from_tree(short.clone());
                let _ =
                    open(&some, ["", r"\One", r"\Two", r"\New\One"][roll(4) as usize]).map(|key| lock(&key).written);
                assert_eq!(some.tree(&plain(), keep), short);
                assert_eq!(all(&some, true), all(&two[0], keep));
                assert_eq!(some.tree(&plain(), keep), short);
            }
        }
        assert!(kinds.iter().all(|&n| n > 50), "每一种都要真的做成过：{kinds:?}");
    }

    /// 接着改动树的接着改，再压、再接、再改：和从头到尾一棵树的一直一样。没展开过的下层跟着改名、删了重建都在里面
    #[test]
    fn a_tree_can_be_changed_and_made_again() {
        let mut seed = 0x9876_5432_1234_5679u64;
        let mut roll = move |most: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % most as u64) as usize
        };
        let parts = ["One", "Two", "deep", "Other", "ONE"];
        for _ in 0..150 {
            let whole = plain();
            let mut again = plain();
            for _ in 0..4 {
                for _ in 0..6 {
                    let path: String = (0..roll(3)).map(|_| format!("\\{}", parts[roll(5)])).collect();
                    let (kind, name, data) = (roll(7), wide(["a", "x", "y", ""][roll(4)]), [roll(3) as u8]);
                    let to = wide(parts[roll(5)]);
                    let act = |r: &Registry| -> Result<(), Status> {
                        let key = match open(r, &path) {
                            Ok(key) => key,
                            Err(_) => return make(r, &path, 0).map(|_| ()),
                        };
                        match kind {
                            0 | 1 => r.set_value(&key, &name, 3, &data),
                            2 => r.delete_value(&key, &name),
                            3 if !path.is_empty() => r.delete(&key),
                            4 if !path.is_empty() => r.rename(&key, &to),
                            5 => {
                                let change = || {
                                    key.security.take_over(&descriptor(data[0] + 1));
                                    Status::SUCCESS
                                };
                                assert_eq!(r.secure(&key, change), Status::SUCCESS);
                                assert!(!key.security.handed().is_empty());
                                Ok(())
                            }
                            _ => r.set_written(&key, 1 + u64::from(data[0])),
                        }
                    };
                    assert_eq!(act(&whole), act(&again));
                }
                // 有时先看一遍（都展开了），有时一把没碰就压
                if roll(2) == 0 {
                    assert_eq!(vendor(&whole, true), vendor(&again, true));
                }
                again = from_tree(again.tree(&plain(), true));
            }
            assert_eq!(vendor(&whole, true), vendor(&again, true));
        }
    }

    /// 种子换过了（换了运行时）：程序写的还在，原来那几层没有了也补上
    #[test]
    fn what_programs_wrote_survives_a_new_seed() {
        let book = Book::default();
        let a = process(&book);
        a.set_value(&open(&a, r"\One\Deep").unwrap(), &wide("mine"), 1, &[9]).unwrap();
        make(&a, r"\One\Deep\Mine", 0).unwrap();
        a.delete(&open(&a, r"\Two").unwrap()).unwrap();
        let [by_ledger, by_tree] = [(), ()].map(|()| Registry::new(USER));
        by_ledger.attach(Box::new(Reader(book, AtomicUsize::new(0))));
        by_tree.lay_tree(Arc::new(a.tree(&plain(), false)), 0);
        for fresh in [by_ledger, by_tree] {
            assert_eq!(open(&fresh, r"\One\Deep").unwrap().value(&wide("mine")), Ok((1, vec![9])));
            open(&fresh, r"\One\Deep\Mine").unwrap();
            // 种子里原来有、程序没动过的不算程序写的
            assert!(open(&fresh, r"\One\Deep").unwrap().value(&wide("y")).is_err());
        }
    }

    /// 种子里新添了一把链接，以前那里是平常的键（用户的 `Software\Classes` 就是这样变的）：程序写过的都还在，删过的不回来，
    /// 接着改、再压都一样
    #[test]
    fn a_link_in_a_new_seed_hides_nothing() {
        let linked = || {
            let registry = seeded(&[]);
            let link = make(&registry, r"\Mine", REG_OPTION_CREATE_LINK).unwrap().0;
            let to: Vec<u8> = format!(r"{HOME}\Two").encode_utf16().flat_map(u16::to_le_bytes).collect();
            registry.set_value(&link, &wide(view::LINK_VALUE), crate::registrar::REG_LINK, &to).unwrap();
            // 当成种子：重新接一遍，没有哪把算是程序写的
            let again = Registry::new(USER);
            assert!(again.attach_seed(Arc::new(registry.to_seed()), 77));
            again
        };
        assert!(open(&linked(), r"\Mine").unwrap().value(&wide("z")).is_ok(), "没人写过的跟着链接走");
        let book = Book::default();
        let a = process(&book);
        let mine = make(&a, r"\Mine", 0).unwrap().0;
        a.set_value(&mine, &wide("own"), 1, &[9]).unwrap();
        a.set_value(&mine, &wide("dropped"), 1, &[9]).unwrap();
        a.delete_value(&mine, &wide("dropped")).unwrap();
        a.set_value(&make(&a, r"\Mine\Kept", 0).unwrap().0, &wide("own"), 1, &[8]).unwrap();
        let gone = make(&a, r"\Mine\Gone", 0).unwrap().0;
        a.set_value(&gone, &wide("own"), 1, &[7]).unwrap();
        let again = make(&a, r"\Mine\Old", 0).unwrap().0;
        let tree = Arc::new(a.tree(&plain(), false));
        let [by_ledger, by_tree, one_value] = [(), (), ()].map(|()| linked());
        by_tree.lay_tree(tree, 0);
        a.delete(&gone).unwrap();
        a.rename(&again, &wide("New")).unwrap();
        by_ledger.attach(Box::new(Reader(book, AtomicUsize::new(0))));
        for (name, fresh) in [("账", &by_ledger), ("树", &by_tree)] {
            let read = |path: &str| open(fresh, path).and_then(|key| key.value(&wide("own")));
            assert_eq!(read(r"\Mine"), Ok((1, vec![9])), "{name}");
            assert_eq!(read(r"\Mine\Kept"), Ok((1, vec![8])), "{name}");
            let dropped = open(fresh, r"\Mine").unwrap().value(&wide("dropped"));
            assert_eq!(dropped, Err(Status::OBJECT_NAME_NOT_FOUND), "{name}：写了又删的");
        }
        assert!(open(&by_ledger, r"\Mine\Gone").is_err() && open(&by_ledger, r"\Mine\Old").is_err());
        open(&by_ledger, r"\Mine\New").unwrap();
        // 树里的成了平常的键：不再跟着走，再压一回也还是
        for _ in 0..2 {
            assert!(open(&by_tree, r"\Mine").unwrap().value(&wide("z")).is_err());
        }
        let target = open(&by_tree, r"\Mine").unwrap().value(&wide(view::LINK_VALUE));
        assert_eq!(target, Err(Status::OBJECT_NAME_NOT_FOUND), "平常的键列不出链接的目标");
        let twice = linked();
        twice.lay_tree(Arc::new(by_tree.tree(&linked(), false)), 0);
        assert_eq!(open(&twice, r"\Mine\Kept").unwrap().value(&wide("own")), Ok((1, vec![8])));
        // 只写过一个值、下面什么也没有的
        let b = plain();
        b.set_value(&make(&b, r"\Mine", 0).unwrap().0, &wide("own"), 1, &[9]).unwrap();
        one_value.lay_tree(Arc::new(b.tree(&plain(), false)), 0);
        assert_eq!(open(&one_value, r"\Mine").unwrap().value(&wide("own")), Ok((1, vec![9])));
        // 自己一个值也没写过、下面有东西的
        let b = plain();
        make(&b, r"\Mine", 0).unwrap();
        b.set_value(&make(&b, r"\Mine\Kept", 0).unwrap().0, &wide("own"), 1, &[8]).unwrap();
        let only_below = linked();
        only_below.lay_tree(Arc::new(b.tree(&plain(), false)), 0);
        assert_eq!(open(&only_below, r"\Mine\Kept").unwrap().value(&wide("own")), Ok((1, vec![8])));
        // 程序自己删了种子里的链接，另建一把平常的同名键
        let c = linked();
        let link = c.open(None, &wide(&format!(r"{HOME}\Mine")), OBJ_OPENLINK).unwrap();
        c.delete(&link).unwrap();
        c.set_value(&make(&c, r"\Mine\", 0).unwrap().0, &wide("own"), 1, &[9]).unwrap();
        make(&c, r"\Mine\Below", 0).unwrap();
        let after = linked();
        after.lay_tree(Arc::new(c.tree(&linked(), false)), 0);
        assert_eq!(open(&after, r"\Mine").unwrap().value(&wide("own")), Ok((1, vec![9])));
        open(&after, r"\Mine\Below").unwrap();
        // 没动过的链接，动了别处再压：还是链接；谁也没动过就什么也不用写
        assert_eq!(linked().tree(&linked(), false).len(), plain().tree(&plain(), false).len());
        let d = linked();
        make(&d, r"\Else", 0).unwrap();
        let after = linked();
        after.lay_tree(Arc::new(d.tree(&linked(), false)), 0);
        assert!(open(&after, r"\Mine").unwrap().value(&wide("z")).is_ok());
    }

    /// 一个进程建的链接、改的目标，别的进程跟着走；穿过链接写在那头，那头的路径比给的长得多，一笔账也放得下
    #[test]
    fn links_made_by_one_process_lead_the_others() {
        let book = Book::default();
        let (a, b) = (process(&book), process(&book));
        let link = make(&a, r"\Link", REG_OPTION_CREATE_LINK).unwrap().0;
        let point = |to: &str| {
            let to: Vec<u8> = format!("{HOME}{to}").encode_utf16().flat_map(u16::to_le_bytes).collect();
            a.set_value(&link, &wide(view::LINK_VALUE), crate::registrar::REG_LINK, &to).unwrap();
        };
        for (to, has, not) in [(r"\Two", "z", "x"), (r"\One", "x", "z")] {
            point(to);
            let there = open(&b, r"\Link").unwrap();
            assert!(there.value(&wide(has)).is_ok() && there.value(&wide(not)).is_err(), "{to}");
        }
        let mut deep = String::new();
        for part in ["d", "e", "f"] {
            deep = format!(r"{deep}\{}", part.repeat(250));
            make(&a, &deep, 0).unwrap();
        }
        point(&deep);
        let new = make(&b, r"\Link\New", 0).unwrap().0;
        b.set_value(&new, &wide("v"), 1, &[1]).unwrap();
        assert_eq!(open(&a, &format!(r"{deep}\New")).unwrap().value(&wide("v")), Ok((1, vec![1])));
        assert_eq!(vendor(&a, true), vendor(&b, true));
    }

    /// 找完到拿到账本之间别的进程先建了同名的链接：照样答已经有了（reglink.c 的 make_link_again），不跟着它走
    #[test]
    fn a_link_made_meanwhile_is_a_collision() {
        /// 头一眼看不出账长了，写的时候才追上
        #[derive(Debug)]
        struct Late(Reader);
        impl Ledger for Late {
            fn tree(&self) -> Option<(tree::Held, usize)> {
                None
            }
            fn behind(&self) -> bool {
                false
            }
            fn write(&self, most: usize, apply: &mut dyn FnMut(&[u8]), change: &mut dyn FnMut() -> Vec<u8>) -> bool {
                self.0.write(most, apply, change)
            }
            fn read(&self, apply: &mut dyn FnMut(&[u8])) {
                self.0.read(apply);
            }
            fn listen(&self) {}
            fn flush(&self) -> bool {
                true
            }
        }
        let book = Book::default();
        let (a, b) = (process(&book), plain());
        b.attach(Box::new(Late(Reader(book.clone(), AtomicUsize::new(0)))));
        let link = make(&a, r"\Link", REG_OPTION_CREATE_LINK).unwrap().0;
        let to: Vec<u8> = format!(r"{HOME}\Nowhere").encode_utf16().flat_map(u16::to_le_bytes).collect();
        a.set_value(&link, &wide(view::LINK_VALUE), crate::registrar::REG_LINK, &to).unwrap();
        let again = make(&b, r"\Link", REG_OPTION_CREATE_LINK);
        assert_eq!(again.unwrap_err(), Status::OBJECT_NAME_COLLISION);
        // 平常的键一样，说打开了已经有的
        make(&a, r"\Plain", 0).unwrap();
        assert_eq!(make(&b, r"\Plain", 0).unwrap().1, REG_OPENED_EXISTING_KEY);
    }

    /// 新种子里多出来的键正好和程序建过的同名：两边的都在，照账做、接树一样
    #[test]
    fn a_new_seed_adds_to_what_programs_made() {
        let book = Book::default();
        let a = process(&book);
        a.set_value(&make(&a, r"\Mine", 0).unwrap().0, &wide("own"), 1, &[9]).unwrap();
        let [by_ledger, by_tree] = [(), ()].map(|()| seeded(&[(r"\Mine", "theirs"), (r"\Mine\Theirs", "t")]));
        by_ledger.attach(Box::new(Reader(book, AtomicUsize::new(0))));
        by_tree.lay_tree(Arc::new(a.tree(&plain(), false)), 0);
        for fresh in [by_ledger, by_tree] {
            let mine = open(&fresh, r"\Mine").unwrap();
            assert_eq!(mine.value(&wide("own")), Ok((1, vec![9])));
            assert_eq!(mine.value(&wide("theirs")), Ok((1, vec![1, 2, 3])));
            open(&fresh, r"\Mine\Theirs").unwrap();
        }
    }

    /// 改名占了种子里另一把的名字：下面没动过的是原来那把的，压成树、再压一回都还是
    #[test]
    fn a_renamed_key_brings_its_own_children() {
        let a = plain();
        a.delete(&open(&a, r"\Other\Deep").unwrap()).unwrap();
        a.delete(&open(&a, r"\Other").unwrap()).unwrap();
        a.rename(&open(&a, r"\One").unwrap(), &wide("Other")).unwrap();
        let mut b = from_tree(a.tree(&plain(), false));
        for _ in 0..2 {
            let deep = open(&b, r"\Other\Deep").unwrap();
            assert!(deep.value(&wide("y")).is_ok() && deep.value(&wide("w")).is_err());
            assert_eq!(vendor(&b, true), vendor(&a, true));
            b = from_tree(b.tree(&plain(), false));
        }
    }

    /// 键删了，手里还拿着它的：设安全描述符答 1018，不能在别的进程里把它变回来（regshare.c 的 gone_guard）
    #[test]
    fn a_gone_key_does_not_come_back() {
        let book = Book::default();
        let [a, b] = [(), ()].map(|()| process(&book));
        let held = open(&a, r"\Two").unwrap();
        b.delete(&open(&b, r"\Two").unwrap()).unwrap();
        assert_eq!(a.secure(&held, || panic!("没有可换的")), Status::KEY_DELETED);
        assert!(open(&b, r"\Two").is_err() && open(&process(&book), r"\Two").is_err());
    }

    /// 名字的大小写：换数据的留着原来的（spell_other），删了再写的是新的（spell_again）
    #[test]
    fn names_keep_their_case() {
        let a = plain();
        let key = open(&a, "").unwrap();
        a.set_value(&key, &wide("B"), 1, &[5]).unwrap();
        a.delete_value(&key, &wide("c")).unwrap();
        a.set_value(&key, &wide("C"), 1, &[1, 2, 3]).unwrap();
        let names = |r: &Registry| -> Vec<String> {
            lock(&open(r, "").unwrap()).values.iter().map(|value| String::from_utf16_lossy(&value.name)).collect()
        };
        assert_eq!(names(&a), ["a", "b", "C"]);
        assert_eq!(names(&from_tree(a.tree(&plain(), false))), ["a", "b", "C"]);
    }

    /// 头一回打开才填的键（登记字体的）：程序改过的、删过的、加的都还在，照账做、接树、压了又压都一样
    #[test]
    fn what_is_filled_later_does_not_undo_programs() {
        let book = Book::default();
        let fonts = |r: &Registry| r.open(None, &wide(FONTS_KEY), 0).unwrap();
        let ours = || ["Arial", "Bold", "Cur"].map(|name| (wide(name), 1, vec![1])).to_vec();
        let a = process(&book);
        let key = fonts(&a);
        key.fill(ours());
        a.set_value(&key, &wide("arial"), 1, &[2]).unwrap();
        a.delete_value(&key, &wide("bold")).unwrap();
        a.set_value(&key, &wide("New"), 1, &[3]).unwrap();
        // 写了又删的，填的时候也不能回来
        a.set_value(&key, &wide("Cur"), 1, &[4]).unwrap();
        a.delete_value(&key, &wide("Cur")).unwrap();
        let by_ledger = process(&book);
        let by_tree = from_tree(by_ledger.tree(&plain(), false));
        let twice = from_tree(by_tree.tree(&plain(), false));
        for fresh in [by_ledger, by_tree, twice] {
            let key = fonts(&fresh);
            key.fill(ours());
            let values =
                lock(&key).values.iter().map(|v| (String::from_utf16_lossy(&v.name), v.data[0])).collect::<Vec<_>>();
            assert_eq!(values, [("arial".to_string(), 2), ("New".to_string(), 3)]);
        }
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
        // 改动树那一笔：照着账做的跳过去；树坏在哪里都不崩
        let a = process(&Book::default());
        make(&a, r"\New", 0).unwrap();
        a.set_value(&open(&a, r"\New").unwrap(), &wide("v"), 1, &[1; 40]).unwrap();
        let (tree, whole) = (a.tree(&plain(), true), vendor(&a, true));
        let entry = tree_entry(&tree);
        assert_eq!((split(&entry, |_| {}), length(&entry)), (entry.len(), Some(entry.len())));
        assert_eq!(entry[tree_in(&entry).unwrap()..], tree);
        assert!(Entry::read(&entry).is_none() && tree_in(&bytes).is_none());
        let after = plain();
        after.lay_tree(Arc::new(entry), TREE_AT);
        assert_eq!(vendor(&after, true), whole);
        for at in 0..tree.len() {
            let _ = from_tree(tree[..at].to_vec()).tree(&plain(), false);
            for bit in [1, 0x80] {
                let mut bad = tree.clone();
                bad[at] ^= bit;
                let bad = from_tree(bad);
                tell(&bad.root, true, true);
                bad.tree(&plain(), false);
            }
        }
    }
}
