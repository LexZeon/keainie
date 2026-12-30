// SPDX-License-Identifier: LGPL-2.1-or-later
//! 几个进程共用一份注册表、关了再开也还在（ADR 0318）：每个进程照旧各有一棵树，树上每变一处记一笔账，
//! 账本（[`Ledger`]）大家共用、只往后加。要改的先拿账本的锁，把别人新记的照做一遍，再核对这次改动、写全后改本地，最后公布账尾；要读的先看一眼
//! 有没有新的（[`Registry::fresh`]）。每个进程照同一个次序做同样的事，树就一样：同一个键几个进程一起建，只有一个说是新建的
//! （tools/nt-answers/regshare.c 的 `race`）。
//!
//! 账上用整条路径说是哪把键：账是有次序的，照做到这一笔时路径指着的就是记账的那个进程手里的那把。改名、删了重建都对得上，
//! 开着的句柄跟着自己那把键走，不跟着名字走（`renamed_*`、`gone_*`）。
//!
//! 易失的键也记在同一本上（文档「RegCreateKeyExW」的 REG_OPTION_VOLATILE：别的进程看得到，系统关了就没了）：环境里一个进程
//! 都没有了、下一个头一个开的丢掉它们。
//!
//! 账长了压成一棵改动树（[`super::tree`]），接在账上当一笔（[`tree_entry`]）：开着的进程跳过它，新开的从它起、只照做它后面的。

use super::record::{put, put_text, Rest};
use super::*;

// 文档「ZwNotifyChangeKey」：先把账记完再通知。读账、写账都能改到多把键，
// 只在有 APC 要排时分配空间，用户的函数仍由登记的线程执行。
thread_local! {
    static AFTER: std::cell::Cell<Option<Vec<(Waiting, Status)>>> = const { std::cell::Cell::new(None) };
}

struct Notices(bool);

impl Notices {
    fn start() -> Self {
        let outer = AFTER.try_with(|slot| {
            let old = slot.take();
            let outer = old.is_none();
            slot.set(Some(old.unwrap_or_default()));
            outer
        });
        Self(outer.unwrap_or(false))
    }
}

impl Drop for Notices {
    fn drop(&mut self) {
        if self.0 {
            let pending = AFTER.try_with(std::cell::Cell::take).ok().flatten();
            for (one, status) in pending.into_iter().flatten() {
                one.finish(status);
            }
        }
    }
}

pub(super) fn defer(one: &Waiting, status: Status) -> bool {
    AFTER
        .try_with(|slot| {
            let Some(mut pending) = slot.take() else { return false };
            pending.push((one.clone(), status));
            slot.set(Some(pending));
            true
        })
        .unwrap_or(false)
}

/// 账本：放在哪、怎么锁由底座那边做（文件和共用内存）
pub trait Ledger: Send + Sync + std::fmt::Debug {
    /// 接上时先盖上的改动树（[`super::tree`]），从第几个字节起。[`Ledger::read`] 从它后面那一笔起
    fn tree(&self) -> Option<(tree::Held, usize)>;
    /// 有没有没照做过的。每个读注册表的调用都问，要快
    fn behind(&self) -> bool;
    /// ADR 0318 第 1 条：拿到写锁，追上别人的改动。写完或中途放弃时放锁。
    fn begin(&self, registry: &Registry) -> Option<Box<dyn Writer + '_>>;
    /// 不拿写锁，照做没读过的账。
    fn read(&self, registry: &Registry);
    /// 这个进程开始有人等着听了：以后别的进程记了新的，要来叫 [`Registry::fresh`]
    fn listen(&self);
    /// 写到盘上（文档「RegFlushKey」）
    fn flush(&self) -> bool;
}

/// ADR 0318：按追账后的路径占好地方。append 只写这一笔，不能回调、再进注册表或通知。
/// ADR 0393：把整笔交给写方，能原地暂存长度和补尾，不用再抄一份。写成的等本地改好、放下 Writer 时才交给别的进程。
pub trait Writer {
    fn reserve(&mut self, bytes: usize) -> bool;
    fn append(&mut self, bytes: Vec<u8>) -> bool;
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
const CREATE: u8 = 1;
const RENAME: u8 = 3;
const SECURITY: u8 = 7;
/// ADR 0369：旧版只取最低两位。第三位说类名后还有下一条描述符记录的头，两条一起收。
const WITH_SECURITY: u8 = 4;

/// 半笔、坏了的认得出来就行（机器忽然没电），不防人。八个字节一算：改动树几 MB 也要核对
fn mix(sum: u64, word: u64) -> u64 {
    const TIMES: u64 = 0x9e37_79b9_7f4a_7c15;
    (sum ^ word).wrapping_mul(TIMES).rotate_left(29)
}

fn add_words(sum: u64, bytes: &[u8]) -> u64 {
    let (words, rest) = bytes.as_chunks::<8>();
    let sum = words.iter().fold(sum, |sum, word| mix(sum, u64::from_le_bytes(*word)));
    rest.iter().fold(sum, |sum, &byte| mix(sum, u64::from(byte)))
}

fn finish_sum(sum: u64) -> u32 {
    let sum = mix(sum, 0);
    (sum ^ sum >> 32) as u32
}

fn sum(bytes: &[u8]) -> u32 {
    finish_sum(add_words(bytes.len() as u64, bytes))
}

/// ADR 0318、0394：已经开着的进程不用展开新树。按和整笔一样的次序核对，
/// 第一块含树头，末块以外都给整组八字节。避免为了跳过大树再留一份副本。
pub struct TreeCheck {
    left: usize,
    sum: u64,
    expected: u32,
}

impl TreeCheck {
    pub fn start(first: &[u8]) -> Option<Self> {
        let left = tree_length(first)?.checked_sub(HEAD)?;
        let expected = u32::from_le_bytes(first.get(4..HEAD)?.try_into().ok()?);
        let mut check = Self { left, sum: left as u64, expected };
        check.extend(first.get(HEAD..)?)?;
        Some(check)
    }

    pub fn extend(&mut self, part: &[u8]) -> Option<()> {
        let left = self.left.checked_sub(part.len())?;
        if left != 0 && !part.len().is_multiple_of(8) {
            return None;
        }
        self.sum = add_words(self.sum, part);
        self.left = left;
        Some(())
    }

    pub fn complete(self) -> bool {
        self.left == 0 && finish_sum(self.sum) == self.expected
    }
}

/// 把整串账一笔笔拆开，交给 `each`；答好的到哪为止（后面的是半笔、坏的）
pub fn split(bytes: &[u8], mut each: impl FnMut(&[u8])) -> usize {
    scan(bytes, |entry, _| each(entry))
}

/// ADR 0369：核账只要整笔，回放还要其中的描述符。借用已核对的字节，不再拆一次路径。
fn scan(bytes: &[u8], mut each: impl FnMut(&[u8], &[u8])) -> usize {
    let mut at = 0;
    while let Some((entry, descriptor)) = group(&bytes[at..]) {
        each(entry, descriptor);
        at += entry.len();
    }
    at
}

/// 跳过时间和路径，不复制名字。标志在种类后面，类名在标志后面。
fn creation(entry: &[u8]) -> Option<(u8, Rest<'_>)> {
    let mut rest = Rest { bytes: entry, at: HEAD };
    rest.time()?;
    rest.data()?;
    let [CREATE, flags] = *rest.take(2)? else { return None };
    Some((flags, rest))
}

/// ADR 0318 第 6 条：两条都完整才回放。第一条还记着第二条的长度和校验，
/// 免得短写后接上预留区里碰巧完好的另一条。普通记录仍只核对一次。
fn group(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let first = one(bytes)?;
    let Some((flags, mut rest)) = creation(first) else { return Some((first, &[])) };
    if flags & WITH_SECURITY == 0 {
        return Some((first, &[]));
    }
    let kind = rest.at - 2;
    rest.data()?;
    let expected = rest.take(HEAD)?;
    let second = one(bytes.get(first.len()..)?)?;
    if rest.at != first.len()
        || second.get(..HEAD)? != expected
        || second.get(HEAD..kind)? != first.get(HEAD..kind)?
        || *second.get(kind)? != SECURITY
    {
        return None;
    }
    let mut tail = Rest { bytes: second, at: kind + 1 };
    let descriptor = tail.data()?;
    if descriptor.is_empty() || tail.at != second.len() {
        return None;
    }
    Some((bytes.get(..first.len() + second.len())?, descriptor))
}

/// ADR 0369、0394：第一笔跨块时还要读到哪里。带描述符的建键，首条里有第二条的头。
/// 这个长度只供补读，补全后仍由 group 核对两条。坏账不能让读方不断往后要字节。
pub fn incomplete_size(bytes: &[u8]) -> Option<usize> {
    let len = length(bytes)?;
    if len > bytes.len() {
        return Some(len);
    }
    let (flags, mut rest) = creation(one(bytes)?)?;
    if flags & WITH_SECURITY == 0 {
        return None;
    }
    rest.data()?;
    let total = len.checked_add(length(rest.take(HEAD)?)?)?;
    (rest.at == len && total > bytes.len()).then_some(total)
}

/// ADR 0318 第 4 条：独占时若有常驻建键（含链接）或改名，即使尾账短也要查换种子后是否重名。
/// 和 creation 一样只看种类，不复制路径。调用方已经核过长度和校验。
pub fn may_borrow_name(entry: &[u8]) -> bool {
    let mut rest = Rest { bytes: entry, at: HEAD + 8 };
    rest.data().is_some()
        && match rest.take(1) {
            Some([RENAME]) => true,
            Some([CREATE]) => matches!(rest.take(1), Some([flags]) if flags & 1 == 0),
            _ => false,
        }
}

/// ADR 0318 第 5 条：核对流水账时逐笔问，找到易失键后也要让 split 验完后面的账。
pub fn creates_volatile(entry: &[u8]) -> bool {
    creation(entry).is_some_and(|(flags, mut rest)| flags & 1 != 0 && rest.data().is_some())
}

/// 改动树在自己那一笔里从第几个字节起：开头、时间、空的路径、种类
pub const TREE_AT: usize = HEAD + 8 + 4 + 1;
const TREE: u8 = 8;

/// 把一棵改动树包成一笔
pub fn tree_entry(tree: &[u8]) -> Vec<u8> {
    // ADR 0393：共享压短时还要在整笔后面写四字节零。
    let mut out = Vec::with_capacity(TREE_AT + tree.len() + 4);
    out.resize(TREE_AT - 1, 0);
    out.push(TREE);
    out.extend_from_slice(tree);
    seal(&mut out, 0);
    out
}

/// 只读到根节点的长度就能核对两层长度，开门时不必读整棵树。
pub const TREE_HEADER: usize = TREE_AT + 4;

/// ADR 0318 第 4、6 条：只有树才能代替前面的账。照 tree_entry 写的，时间为零、路径为空，
/// 种类才在固定位置。普通记录在这个位置可能是路径首字的低字节（如「合」也是 8）。
/// 首页指到一段值里也可能碰上这个记号，再核对整笔长度和根节点的长度。
pub fn tree_length(start: &[u8]) -> Option<usize> {
    let mut rest = Rest { bytes: start, at: HEAD };
    if rest.time()? != 0 || rest.number()? != 0 || rest.take(1)?[0] != TREE {
        return None;
    }
    let root = rest.number()? as usize;
    let size = length(start)?;
    (root >= tree::MIN_NODE && size.checked_sub(TREE_AT)? == root).then_some(size)
}

/// `entry` 是包着改动树的完整一笔：树从第几个字节起
pub fn tree_in(entry: &[u8]) -> Option<usize> {
    (tree_length(entry)? == entry.len()).then_some(TREE_AT)
}

/// ADR 0318 第 4 条：沿长度找下一条记录。和 one 一样，头后面至少有一个字节。
/// 这里不查正文和校验，不能据此回放。成对的建键和描述符各有自己的长度。
pub fn length(entry: &[u8]) -> Option<usize> {
    let size = u32::from_le_bytes(*entry.first_chunk()?) as usize;
    (size > HEAD).then_some(size)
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
    let entry = bytes.get(..length(bytes)?)?;
    let check = u32::from_le_bytes(entry.get(4..HEAD)?.try_into().ok()?);
    (sum(&entry[HEAD..]) == check).then_some(entry)
}

impl Entry {
    pub fn write(&self, out: &mut Vec<u8>) {
        self.write_with_security(out, &[]);
    }

    /// ADR 0369：沿用旧版的建键、设描述符两条记录。旧版跳过类名后的八个字节，仍能读两条。
    fn write_with_security(&self, out: &mut Vec<u8>, descriptor: &[u8]) {
        let start = out.len();
        out.extend_from_slice(&[0; HEAD]);
        out.extend_from_slice(&self.time.to_le_bytes());
        put_text(out, &self.path);
        match &self.what {
            What::Create { class, volatile, link } => {
                let kind = out.len();
                out.push(CREATE);
                out.push(u8::from(*volatile) | u8::from(*link) << 1);
                put_text(out, class);
                if !descriptor.is_empty() {
                    out[kind + 1] |= WITH_SECURITY;
                    let copy = out.len();
                    out.extend_from_slice(&[0; HEAD]);
                    let second = out.len();
                    out.extend_from_within(start..kind);
                    out.push(SECURITY);
                    put(out, descriptor);
                    seal(out, second);
                    out.copy_within(second..second + HEAD, copy);
                    seal(&mut out[..second], start);
                    return;
                }
            }
            What::Delete => out.push(2),
            What::Rename(name) => {
                out.push(RENAME);
                put_text(out, name);
            }
            What::Set { name, kind, data: value } => {
                out.push(4);
                out.extend_from_slice(&kind.to_le_bytes());
                put_text(out, name);
                put(out, value);
            }
            What::Unset(name) => {
                out.push(5);
                put_text(out, name);
            }
            What::Written => out.push(6),
            What::Security(descriptor) => {
                out.push(SECURITY);
                put(out, descriptor);
            }
        }
        seal(out, start);
    }

    /// [`split`] 交来的一笔。认不出来的（以后的底座写的）是 None
    pub fn read(entry: &[u8]) -> Option<Entry> {
        let mut rest = Rest { bytes: entry, at: HEAD };
        let time = rest.time()?;
        let path = rest.text()?;
        let what = match rest.take(1)?[0] {
            CREATE => {
                let flags = rest.take(1)?[0];
                What::Create { class: rest.text()?, volatile: flags & 1 != 0, link: flags & 2 != 0 }
            }
            2 => What::Delete,
            RENAME => What::Rename(rest.text()?),
            4 => {
                let kind = rest.number()?;
                What::Set { name: rest.text()?, kind, data: rest.data()?.to_vec() }
            }
            5 => What::Unset(rest.text()?),
            6 => What::Written,
            SECURITY => What::Security(rest.data()?.to_vec()),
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

/// ADR 0318、ZwNotifyChangeKey：按字段次序先放文件锁、再放本进程的锁，最后才通知。
struct Edit<'a> {
    writer: Option<Box<dyn Writer + 'a>>,
    turn: Option<MutexGuard<'a, ()>>,
    _notices: Option<Notices>,
}

impl Edit<'_> {
    /// Entry::write 中固定部分最长的是 Set：头、时间、路径长度、种类、值类型、值名长度、数据长度。
    /// parts 是除路径以外的变长字节数。按这次实际要记的路径算，别拿追账前的名字猜。
    fn reserve(&mut self, path: &[u16], parts: usize) -> Result<(), Status> {
        const FIXED: usize = HEAD + 8 + 4 + 1 + 4 + 4 + 4;
        let size = FIXED + 2 * path.len() + parts;
        if self.writer.as_mut().is_some_and(|writer| !writer.reserve(size)) {
            return Err(Status::REGISTRY_IO_FAILED);
        }
        Ok(())
    }

    /// ADR 0369：建键时路径可能要写两次。按追账后拼出的整笔占地方，只追加一次。
    fn pending_creation(&mut self, path: Vec<u16>, new: &Creation<'_>) -> Result<Pending<'_>, Status> {
        let Some(writer) = &mut self.writer else { return Ok(Pending::Local) };
        let volatile = new.options & REG_OPTION_VOLATILE != 0;
        let link = new.options & REG_OPTION_CREATE_LINK != 0;
        let what = What::Create { class: new.class.to_vec(), volatile, link };
        let mut bytes = Vec::new();
        Entry { path, time: new.time, what }.write_with_security(&mut bytes, new.descriptor);
        if !writer.reserve(bytes.len()) {
            return Err(Status::REGISTRY_IO_FAILED);
        }
        Ok(Pending::Write(writer.as_mut(), bytes))
    }

    /// 先在键锁外拼好。追账时可能已经改成了要写的值，或是目标已经删了，
    /// 所以到键上最后一次核对通过才写，不能先写一笔无效的再指望重开时跳过。
    fn pending(&mut self, entry: Entry) -> Pending<'_> {
        let Some(writer) = &mut self.writer else { return Pending::Local };
        let mut bytes = Vec::new();
        entry.write(&mut bytes);
        Pending::Write(writer.as_mut(), bytes)
    }
}

/// ADR 0318：核对和改动之间只做一次账本写入。借用 Edit，不能在放键锁以前交账或发通知。
pub(super) enum Pending<'a> {
    Local,
    /// ADR 0318：回放的是已经成功的建键、改名，可能遇到新版种子新增的常驻键。
    Replay,
    /// 开门回放整段尾账。先让新建或改来的键占住名字，最后才接同名的默认项。
    Opening(&'a mut Vec<Weak<Key>>),
    Write(&'a mut dyn Writer, Vec<u8>),
}

impl Pending<'_> {
    pub(super) fn write(self) -> Result<(), Status> {
        if let Self::Write(writer, bytes) = self {
            if !writer.append(bytes) {
                return Err(Status::REGISTRY_IO_FAILED);
            }
        }
        Ok(())
    }
}

/// ZwSetSecurityObject：先追账并占好地方，写好新描述符才改键。
#[must_use]
pub(crate) struct SecurityEdit<'a> {
    edit: Edit<'a>,
    key: &'a Key,
    path: Vec<u16>,
}

impl SecurityEdit<'_> {
    pub(crate) fn record(&mut self, descriptor: Vec<u8>) -> Result<(), Status> {
        let path = std::mem::take(&mut self.path);
        let time = lock(self.key).written;
        self.edit.pending(Entry { path, time, what: What::Security(descriptor) }).write()?;
        self.key.touch();
        Ok(())
    }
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
        let _notices = Notices::start();
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        ledger.read(self);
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

    fn begin(&self) -> Result<Edit<'_>, Status> {
        let Some(ledger) = self.ledger.get() else {
            return Ok(Edit { writer: None, turn: None, _notices: None });
        };
        let notices = Notices::start();
        let turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let writer = ledger.begin(self).ok_or(Status::REGISTRY_IO_FAILED)?;
        Ok(Edit { writer: Some(writer), turn: Some(turn), _notices: Some(notices) })
    }

    /// regshare.c 的 rename：句柄跟着改名走。改名和删除自己记的也是动手前、追账后的名字。
    fn prepare(&self, key: &Key, parts: usize) -> Result<(Edit<'_>, Vec<u16>), Status> {
        let mut edit = self.begin()?;
        let path = path_of(key);
        edit.reserve(&path, parts)?;
        Ok((edit, path))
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
        self.create_secured(start, name, class, attributes, options, None)
    }

    /// 文档「ZwCreateKey」「OBJECT_ATTRIBUTES」：只在真建新键时采用给的描述符。
    pub fn create_secured(
        &self,
        start: Option<&Arc<Key>>,
        name: &[u16],
        class: &[u16],
        attributes: u32,
        options: u32,
        given: Option<crate::security::Given>,
    ) -> Result<(Arc<Key>, u32), Status> {
        self.fresh();
        let lookup = Lookup::for_call(attributes, options);
        let find = || self.find_for_create(start, name, lookup, options);
        let (key, last) = find()?;
        if last.is_none() {
            return Ok((key, REG_OPENED_EXISTING_KEY));
        }
        // reglink.c 的 make_through、make_missing：等账本期间链接能改指，连末段也可能不是给的名字。
        let mut edit = self.begin()?;
        let (parent, last) = find()?;
        let Some(last) = last else { return Ok((parent, REG_OPENED_EXISTING_KEY)) };
        let mut path = path_of(&parent);
        if !path.is_empty() {
            path.push(BACKSLASH);
        }
        path.extend_from_slice(&last);
        let descriptor = given.map_or_else(Vec::new, crate::security::Given::for_key);
        let new = Creation { class, options, time: now(), descriptor: &descriptor };
        let pending = edit.pending_creation(path, &new)?;
        let (key, disposition) = Self::create_child(&parent, &last, new, pending)?;
        if disposition == REG_CREATED_NEW_KEY {
            key.touch();
        }
        Ok((key, disposition))
    }

    /// `NtSetValueKey`（[`Key::set_value`] 的规矩）
    pub fn set_value(&self, key: &Arc<Key>, name: &[u16], kind: u32, data: &[u8]) -> Result<(), Status> {
        self.fresh();
        key.takes(name, kind, data)?;
        // 写的和原来一样：什么都不用变
        if key.has(name, kind, data)? {
            return Ok(());
        }
        let (mut edit, path) = self.prepare(key, 2 * name.len() + data.len())?;
        let time = now();
        let entry = Entry { path, time, what: What::Set { name: name.to_vec(), kind, data: data.to_vec() } };
        let pending = edit.pending(entry);
        if key.set_owned_value_at(
            Value { name: name.to_vec(), recorded: true, kind, data: data.to_vec() },
            time,
            pending,
        )? {
            key.touch();
        }
        Ok(())
    }

    /// `NtDeleteValueKey`
    pub fn delete_value(&self, key: &Arc<Key>, name: &[u16]) -> Result<(), Status> {
        let (mut edit, path) = self.prepare(key, 2 * name.len())?;
        let time = now();
        let pending = edit.pending(Entry { path, time, what: What::Unset(name.to_vec()) });
        key.delete_value_at(name, time, pending)?;
        key.mark_change(false);
        Ok(())
    }

    /// `NtDeleteKey`
    pub fn delete(&self, key: &Arc<Key>) -> Result<(), Status> {
        let (mut edit, path) = self.prepare(key, 0)?;
        let (time, parent) = (now(), lock(key).parent.upgrade());
        let pending = edit.pending(Entry { path, time, what: What::Delete });
        key.delete_at(time, pending)?;
        parent.iter().for_each(|parent| parent.mark_change(false));
        Ok(())
    }

    /// `NtRenameKey`（[`Key::rename_at`] 的规矩）
    pub fn rename(&self, key: &Arc<Key>, name: &[u16]) -> Result<(), Status> {
        let (mut edit, path) = self.prepare(key, 2 * name.len())?;
        let time = now();
        let pending = edit.pending(Entry { path, time, what: What::Rename(name.to_vec()) });
        key.rename_at(name, time, pending)?;
        key.touch();
        lock(key).moved = true;
        Ok(())
    }

    /// 改最后写的时间（`NtSetInformationKey/time_now`）
    pub fn set_written(&self, key: &Arc<Key>, time: u64) -> Result<(), Status> {
        let (mut edit, path) = self.prepare(key, 0)?;
        let pending = edit.pending(Entry { path, time, what: What::Written });
        key.set_written(time, pending)?;
        key.touch();
        Ok(())
    }

    /// regshare.c 的 gone_guard：键已经删了，答 1018，什么都不换。
    pub(crate) fn prepare_security<'a>(&'a self, key: &'a Key) -> Result<SecurityEdit<'a>, Status> {
        // 一份描述符里两张表，各最长 64 KB（文档「ACL」的 AclSize 是 16 位）
        let (mut edit, path) = self.prepare(key, 160 << 10)?;
        // ZwSetSecurityObject 只换指定的几项。没接账本时也要从读旧副本到换上新副本都占着这一轮。
        edit.turn.get_or_insert_with(|| self.turn.lock().unwrap_or_else(PoisonError::into_inner));
        if lock(key).deleted {
            return Err(Status::KEY_DELETED);
        }
        Ok(SecurityEdit { edit, key, path })
    }

    /// ADR 0318 第 4 条：只拿新种子预查短账。没有改名时，种子里没有的路径
    /// 不会凭空多出一把未改过的种子键。按账上的路径逐层查，不跟链接、不补键。
    /// 这里只决定是否提前试压，接入仍整段回放、核对是否借过名字。
    pub fn may_overlap_seed(&self, bytes: &[u8]) -> bool {
        let mut overlap = false;
        let used = split(bytes, |entry| {
            if overlap || !may_borrow_name(entry) {
                return;
            }
            let Some(Entry { path, what: What::Create { .. }, .. }) = Entry::read(entry) else {
                overlap = true;
                return;
            };
            let mut key = Arc::clone(&self.root);
            for part in path.split(|&unit| unit == BACKSLASH).filter(|part| !part.is_empty()) {
                let Ok(Some(child)) = key.child(part) else { return };
                key = child;
            }
            overlap = true;
        });
        overlap || used != bytes.len()
    }

    /// 照着整串账做一遍，不接账本。答完整的账到哪。
    pub fn follow_all(&self, bytes: &[u8]) -> usize {
        self.replay_entries(bytes).0
    }

    /// ADR 0318 第 4 条：第二项说有没有借过新版种子的名字。交给程序前要
    /// 先把这一轮的结果存好，否则下次会把新程序的删除当成上轮借名后又改走。
    pub fn replay_entries(&self, bytes: &[u8]) -> (usize, bool) {
        let mut borrowed_keys = Vec::new();
        let used = scan(bytes, |entry, descriptor| {
            // 种子换过、那把键没有等做不成的照旧跳过。旧账的描述符单独回放。
            if let Some(change) = Entry::read(entry) {
                let _ = self.redo(change, descriptor, &mut borrowed_keys);
            }
        });
        // ADR 0318 第 4 条：接账前一次回放整段。运行中按块追账时不做这种合并。
        let borrowed = !borrowed_keys.is_empty();
        for key in borrowed_keys.into_iter().filter_map(|key| key.upgrade()) {
            tree::finish_borrow(&key);
        }
        (used, borrowed)
    }

    /// 从根的下一层起的 `path` 指着的键。`make` 时没有的补上：换了运行时，程序自己写的不能因为原来那几层不在了就丢掉
    fn reach(&self, path: &[u16], make: bool, time: u64) -> Result<Arc<Key>, Status> {
        let mut key = Arc::clone(&self.root);
        for part in path.split(|&unit| unit == BACKSLASH).filter(|part| !part.is_empty()) {
            // reglink.c 的 make_through：账上写的是那头的路径，不能再解一遍链接。
            let next = {
                let mut parent = lock(&key);
                if parent.deleted {
                    return Err(Status::KEY_DELETED);
                }
                parent.restore_plain();
                parent.find_child(part)
            };
            key = match next {
                Some(child) => child,
                None if make => {
                    let (child, how) =
                        self.create_here(Some(&key), part, Lookup::Stored, Creation { time, ..Default::default() })?;
                    // ADR 0318 第 4 条：回放改值时补的是旧路径，后面若有删除也得记。
                    // 程序自己新建的末段由 What::Create 另建，不在这里补。
                    if how == REG_CREATED_NEW_KEY {
                        raw_lock(&child).from_seed = true;
                    }
                    child
                }
                None => return Err(Status::OBJECT_NAME_NOT_FOUND),
            };
        }
        Ok(key)
    }

    /// ADR 0318 第 4 条：删的是旧种子上的值或子键，沿途也可能有几层暂缺。
    /// 只沿普通键记下删除，不走断链，不发布空键，不改可见键的时间和通知。
    fn missing_deletion(&self, path: &[u16], name: &[u16], value: bool, time: u64) -> Result<(), Status> {
        let mut key = Arc::clone(&self.root);
        let mut anchor = None;
        for part in path.split(|&unit| unit == BACKSLASH).filter(|part| !part.is_empty()) {
            let next = {
                let mut state = lock(&key);
                state.restore_plain();
                if state.link || state.deleted {
                    return Err(Status::OBJECT_NAME_NOT_FOUND);
                }
                if let Some(child) = state.find_child(part) {
                    child
                } else {
                    anchor.get_or_insert_with(|| Arc::clone(&key));
                    let absent = &mut state.overrides.get_or_insert_default().absent;
                    Arc::clone(absent.entry(fold(part)).or_insert_with(|| {
                        let child = Key::new(part, &[], Weak::new(), false, false);
                        let mut waiting = raw_lock(&child);
                        waiting.from_seed = true;
                        waiting.written = time;
                        drop(waiting);
                        child
                    }))
                }
            };
            key = next;
        }
        let mut state = lock(&key);
        state.restore_plain();
        if state.link || state.deleted || (!value && name.is_empty()) {
            return Err(Status::OBJECT_NAME_NOT_FOUND);
        }
        let changes = state.overrides.get_or_insert_default();
        if value {
            changes.unset.insert(fold(name));
        } else {
            // 先删里面的再删整把，早先那段已经不用保留。
            let folded = fold(name);
            changes.absent.remove(&folded);
            changes.removed.insert(folded);
        }
        if anchor.is_some() {
            state.written = time;
        }
        drop(state);
        key.mark_change(false);
        Key::mark_above(anchor);
        Ok(())
    }

    fn redo(&self, entry: Entry, descriptor: &[u8], borrowed_keys: &mut Vec<Weak<Key>>) -> Result<(), Status> {
        let time = entry.time;
        let there = |make: bool| self.reach(&entry.path, make, time);
        // reglink.c 的 point、unset 和 wrong_kind_again：改指、清掉目标都操作链接本身。
        // 其余值一定写在普通键上。清掉目标的记录只有名字，不能由此断定它是普通键。
        let holding = |make: bool, name: &[u16], kind: Option<u32>| {
            let key = there(make)?;
            static TARGET: OnceLock<Vec<u16>> = OnceLock::new();
            if kind.is_some_and(|kind| kind != REG_LINK)
                || !same_name(name, TARGET.get_or_init(|| wide(view::LINK_VALUE)))
            {
                lock(&key).restore_plain();
            }
            Ok::<_, Status>(key)
        };
        let split = || {
            let at = entry.path.iter().rposition(|&unit| unit == BACKSLASH);
            at.map_or((&[][..], &entry.path[..]), |at| (&entry.path[..at], &entry.path[at + 1..]))
        };
        match entry.what {
            What::Create { class, volatile, link } => {
                let (above, name) = split();
                let parent = self.reach(above, true, time)?;
                lock(&parent).restore_plain();
                let options =
                    if volatile { REG_OPTION_VOLATILE } else { 0 } | if link { REG_OPTION_CREATE_LINK } else { 0 };
                let new = Creation { class: &class, options, time, descriptor };
                // ADR 0318 第 4 条：换种子后多出的同名键也保留原账的描述符。
                // 旧账的第二条直接按存下的路径找，建链接遇到同名键时也一样。
                // regshare.c 的 passing：回放新建的易失键，不能按今天的同名键答「已打开」。
                let created = if volatile && !name.is_empty() && !lock(&parent).link {
                    Self::create_child(&parent, name, new, Pending::Replay)
                } else if !volatile && !self.is_kept() && !name.is_empty() && !lock(&parent).link {
                    // regshare.c 的 made、gone：同名的新版默认项不该随旧程序新建的键一起删掉。
                    // reglink.c 的 on_plain_open：链接也要从建键时就区分，不能靠随后写的值认。
                    Self::create_child(&parent, name, new, Pending::Opening(borrowed_keys))
                } else {
                    self.create_here(Some(&parent), name, Lookup::Stored, new)
                };
                let (key, how) = match created {
                    Err(Status::OBJECT_NAME_COLLISION) if !descriptor.is_empty() => {
                        (there(false)?, REG_OPENED_EXISTING_KEY)
                    }
                    other => other?,
                };
                if how == REG_OPENED_EXISTING_KEY && !link && !volatile {
                    lock(&key).restore_plain();
                }
                if how == REG_OPENED_EXISTING_KEY && !descriptor.is_empty() {
                    key.security.take_over(descriptor);
                }
                key.touch();
            }
            What::Delete => {
                let key = match there(false) {
                    Err(Status::OBJECT_NAME_NOT_FOUND) => {
                        let (above, name) = split();
                        return self.missing_deletion(above, name, false, time);
                    }
                    other => other?,
                };
                let parent = lock(&key).parent.upgrade();
                key.delete_tree_at(time)?;
                parent.iter().for_each(|parent| parent.mark_change(false));
            }
            What::Rename(name) => {
                let key = there(false)?;
                let pending = if self.is_kept() { Pending::Replay } else { Pending::Opening(borrowed_keys) };
                key.rename_at(&name, time, pending)?;
                key.touch();
                lock(&key).moved = true;
            }
            What::Set { name, kind, data } => {
                let key = holding(true, &name, Some(kind))?;
                // ADR 0318 第 7 条：迟填的默认值不能盖掉已经记下的写入。
                if let Some(o) = lock(&key).overrides.as_mut().filter(|o| o.deferred) {
                    o.unset.insert(fold(&name));
                }
                // regshare.c 的 spell_other：照常按名覆盖，直接交出读账时已经分配的名字和数据。
                key.set_owned_value_at(Value { name, recorded: true, kind, data }, time, Pending::Local)?;
                key.touch();
            }
            What::Unset(name) => {
                let key = match holding(false, &name, None) {
                    Err(Status::OBJECT_NAME_NOT_FOUND) => {
                        return self.missing_deletion(&entry.path, &name, true, time);
                    }
                    other => other?,
                };
                match key.delete_value_at(&name, time, Pending::Local) {
                    // ADR 0318 第 4 条：账里是一次成功的删除。新种子暂缺这个值，
                    // 只留下删除记录，不动时间、不通知。新请求删不到仍答找不到。
                    Err(Status::OBJECT_NAME_NOT_FOUND) => lock(&key).remember_unset(&name),
                    other => other?,
                }
                key.mark_change(false);
            }
            What::Written => {
                let key = there(false)?;
                key.set_written(time, Pending::Local)?;
                key.touch();
            }
            What::Security(descriptor) => {
                let key = there(false)?;
                key.security.take_over(&descriptor);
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
        fn catch_up(&self, bytes: &[u8], registry: &Registry) {
            let from = self.1.load(Ordering::Relaxed);
            let used = registry.follow_all(&bytes[from..]);
            assert_eq!(from + used, bytes.len(), "账上有拆不开的");
            self.1.store(from + used, Ordering::Relaxed);
        }
    }
    struct InMemory<'a> {
        bytes: MutexGuard<'a, Vec<u8>>,
        followed: &'a AtomicUsize,
        reserved: usize,
    }
    impl Writer for InMemory<'_> {
        fn reserve(&mut self, bytes: usize) -> bool {
            self.reserved = bytes;
            true
        }
        fn append(&mut self, bytes: Vec<u8>) -> bool {
            assert!(bytes.len() <= self.reserved, "{} > {}", bytes.len(), self.reserved);
            self.bytes.extend_from_slice(&bytes);
            self.followed.store(self.bytes.len(), Ordering::Relaxed);
            true
        }
    }
    impl Ledger for Reader {
        fn tree(&self) -> Option<(tree::Held, usize)> {
            None
        }
        fn behind(&self) -> bool {
            self.0 .0.lock().unwrap().len() != self.1.load(Ordering::Relaxed)
        }
        fn begin(&self, registry: &Registry) -> Option<Box<dyn Writer + '_>> {
            let bytes = self.0 .0.lock().unwrap();
            self.catch_up(&bytes, registry);
            Some(Box::new(InMemory { bytes, followed: &self.1, reserved: 0 }))
        }
        fn read(&self, registry: &Registry) {
            self.catch_up(&self.0 .0.lock().unwrap().clone(), registry);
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
    /// 文档「ZwNotifyChangeKey」：完成时能再进注册表。自己写和照做别人的都先放锁。
    #[test]
    fn registry_apcs_run_after_unlocking_the_ledger() -> Result<(), Status> {
        let book = Book::default();
        let mine = Arc::new(process(&book));
        let other = process(&book);
        let key = open(&mine, "")?;
        let handle = OpenKey::new(key.clone(), 0);
        for (i, writer) in [mine.as_ref(), &other].into_iter().enumerate() {
            let event = Arc::new(crate::Event::default());
            let locks = (Arc::downgrade(&mine), book.clone());
            let notify = NotifyApc(Arc::new(move |status| {
                assert_eq!(status, Status::SUCCESS);
                assert!(locks.0.upgrade().is_some_and(|r| r.turn.try_lock().is_ok()));
                assert!(locks.1 .0.try_lock().is_ok());
            }));
            handle.notify(None, None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone(), Some(notify))?;
            writer.set_value(&open(writer, "")?, &wide("v"), 4, &(i as u32).to_le_bytes())?;
            mine.fresh();
            assert!(event.is_set());
        }
        Ok(())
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
    fn set_dacl(registry: &Registry, key: &Arc<Key>, mask: u8) -> Status {
        use crate::security::{self, Handed, DACL};
        let object: Object<crate::bare::Bare<crate::bare::NoProcess>> =
            Object::Key(Arc::new(OpenKey::new(key.clone(), 0)));
        security::set(&Handed(&descriptor(mask)), Ok((object, KEY_ALL_ACCESS)), DACL, 0, 0x2000, registry)
    }
    fn vendor(registry: &Registry, volatile: bool) -> Vec<String> {
        tell(&open(registry, "").unwrap(), volatile, false)
    }

    /// wowmark.c 的 made_system_none_next 和 ADR 0318：两种名字写同一处，流水账和压短的树都能重开。
    #[test]
    fn control_set_survives_replay_and_compaction() -> Result<(), Status> {
        let book = Book::default();
        let (a, b) = (process(&book), process(&book));
        let current = wide(r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet");
        let numbered = wide(r"\REGISTRY\MACHINE\SYSTEM\ControlSet001");
        let (parent, _) = a.create(None, &current, &[], 0, 0)?;
        let other = b.open(None, &numbered, 0)?;
        let name = wide("KeainieProbe");
        let (child, _) = b.create(Some(&other), &name, &[], 0, 0)?;
        b.set_value(&child, &wide("v"), 3, &[8])?;
        let mine = a.open(Some(&parent), &name, 0)?;
        assert_eq!(mine.value(&wide("v"))?, (3, vec![8]));
        a.rename(&mine, &wide("Moved"))?;
        let restored = from_tree(a.tree(&plain(), true));
        for r in [&b, &process(&book), &restored] {
            let first = r.open(None, &current, 0)?;
            assert!(Arc::ptr_eq(&first, &r.open(None, &numbered, 0)?));
            let moved = r.open(Some(&first), &wide("Moved"), 0)?;
            assert_eq!(moved.value(&wide("v"))?, (3, vec![8]));
            assert_eq!(path_of(&moved), wide(r"MACHINE\SYSTEM\CurrentControlSet\Moved"));
        }
        Ok(())
    }

    /// ADR 0318：旧账里两把各有值，不能把它们合并，也不能让按编号删旧键的记录删掉另一把。
    #[test]
    fn control_set_keeps_distinct_old_entries() -> Result<(), Status> {
        let r = plain();
        let mut log = Vec::new();
        let key = |part: &str| wide(&format!(r"MACHINE\SYSTEM\{part}"));
        let names = ["CurrentControlSet", "ControlSet001"];
        for (n, part) in names.iter().enumerate() {
            for what in [
                What::Create { class: vec![], volatile: false, link: false },
                What::Set { name: wide("v"), kind: 3, data: vec![n as u8] },
            ] {
                Entry { path: key(part), time: 7, what }.write(&mut log);
            }
        }
        r.follow_all(&log);
        for copy in [&r, &from_tree(r.tree(&plain(), true))] {
            for (n, part) in names.iter().enumerate() {
                let path = wide(&format!(r"\REGISTRY\MACHINE\SYSTEM\{part}"));
                let found = copy.open(None, &path, 0)?;
                assert_eq!(found.value(&wide("v"))?, (3, vec![n as u8]));
                assert_eq!(found.query_key(KEY_NAME_INFORMATION)?.bytes[4..], bytes(&path));
            }
        }
        let mut remove = Vec::new();
        Entry { path: key(names[1]), time: 8, what: What::Delete }.write(&mut remove);
        r.follow_all(&remove);
        r.follow_all(&remove);
        let kept = r.open(None, &wide(r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet"), 0)?;
        assert_eq!(kept.value(&wide("v"))?, (3, vec![0]));
        Ok(())
    }

    /// 一个进程写的，别的马上读得到；只有一个说是新建的；开着的句柄看得到，删了、改名了的跟着走
    /// （regshare.c 的 child_、race、gone_、rename_）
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

    /// ADR 0200、0318：追账前已经查过。改名、删掉种子项再同名新建，压短后也要报新的最长名字和类名。
    #[test]
    fn key_sizes_follow_replay_and_compaction() -> Result<(), Status> {
        let book = Book::default();
        let (writer, reader) = (process(&book), process(&book));
        let parent = open(&reader, "")?;
        let check = |count, name, class| -> Result<(), Status> {
            reader.fresh();
            let restored = from_tree(writer.tree(&plain(), true));
            for key in [&parent, &open(&writer, "")?, &open(&restored, "")?] {
                let full = key.query_key(KEY_FULL_INFORMATION)?;
                let fields = [count, name, class].map(u32::to_le_bytes);
                assert_eq!(&full.bytes[20..32], fields.as_flattened());
                let cached = key.query_key(KEY_CACHED_INFORMATION)?;
                assert_eq!(&cached.bytes[12..20], &full.bytes[20..28]);
            }
            Ok(())
        };
        check(3, 10, 0)?;
        let other = open(&writer, r"\Other")?;
        writer.rename(&other, &wide("X"))?;
        check(3, 6, 0)?;
        writer.delete(&open(&writer, r"\Two")?)?;
        check(2, 6, 0)?;
        let (new, _) = make(&writer, r"\Two", 0)?;
        check(3, 6, 10)?;
        writer.rename(&new, &wide("LongName"))?;
        check(3, 16, 10)?;
        writer.delete(&new)?;
        check(2, 6, 0)
    }

    /// 盘满了、记不上：答错误，不能说成了（别的进程看不到、下次开也没有）
    #[test]
    fn a_change_that_cannot_be_written_down_fails() {
        #[derive(Debug)]
        struct Full(bool);
        impl Writer for Full {
            fn reserve(&mut self, _: usize) -> bool {
                self.0
            }
            fn append(&mut self, _: Vec<u8>) -> bool {
                false
            }
        }
        impl Ledger for Full {
            fn tree(&self) -> Option<(tree::Held, usize)> {
                None
            }
            fn behind(&self) -> bool {
                false
            }
            fn begin(&self, _: &Registry) -> Option<Box<dyn Writer + '_>> {
                Some(Box::new(Full(self.0)))
            }
            fn read(&self, _: &Registry) {}
            fn listen(&self) {}
            fn flush(&self) -> bool {
                false
            }
        }
        let a = plain();
        a.attach(Box::new(Full(false)));
        let key = open(&a, "").unwrap();
        let failed = Err(Status::REGISTRY_IO_FAILED);
        // 再试一次还是做不成：自己这棵也没改
        assert_eq!([(); 2].map(|()| a.set_value(&key, &wide("a"), 1, &[9])), [failed; 2]);
        assert_eq!(key.value(&wide("a")), Ok((1, vec![1, 2, 3])));
        assert_eq!(a.delete_value(&key, &wide("b")), failed);
        assert_eq!(key.value(&wide("b")), Ok((1, vec![1, 2, 3])));
        assert_eq!(a.rename(&key, &wide("Moved")), failed);
        assert!(Arc::ptr_eq(&key, &open(&a, "").unwrap()));
        assert_eq!(a.prepare_security(&key).err(), Some(Status::REGISTRY_IO_FAILED));
        assert_eq!([(); 2].map(|()| make(&a, r"\New", 0).map(|_| ())), [failed; 2]);
        assert_eq!([(); 2].map(|()| a.delete(&open(&a, r"\Two").unwrap())), [failed; 2]);
        assert_eq!(a.set_value(&key, &wide("c"), 1, &[1, 2, 3]), Ok(()), "没变的用不着记");

        // ADR 0318、regshare.c 的 gone_guard：改描述符也要跟着同一把键、同一笔账走。
        let b = plain();
        b.attach(Box::new(Full(true)));
        let key = open(&b, "").unwrap();
        // 随建键给的描述符和名字共用一次预留和追加，哪一步失败都不能留下键。
        for registry in [&a, &b] {
            let path = wide(&format!(r"{HOME}\New"));
            let given = crate::security::Given::nobody();
            let result = registry.create_secured(None, &path, &[], 0, 0, Some(given));
            assert_eq!(result.err(), Some(Status::REGISTRY_IO_FAILED));
            assert_eq!(open(registry, r"\New").err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        }
        let before = key.security.handed();
        assert_eq!(set_dacl(&b, &key, 1), Status::REGISTRY_IO_FAILED);
        assert_eq!(key.security.handed(), before);
        key.security.take_over(&descriptor(2));
        let before = key.security.handed();
        assert!(!before.is_empty());
        assert_eq!(set_dacl(&b, &key, 1), Status::REGISTRY_IO_FAILED);
        assert_eq!(key.security.handed(), before);
    }

    /// ADR 0394：树的尾块可能有零到七个零头字节。整笔和分块用同一套校验。
    #[test]
    fn tree_in_pieces() {
        for tail in 0..16 {
            let mut root = vec![13; 1024 + tail];
            let size = root.len() as u32;
            root[..4].copy_from_slice(&size.to_le_bytes());
            let mut bytes = tree_entry(&root);
            let check = |bytes: &[u8]| {
                let mut parts = bytes.chunks(32);
                let mut check = TreeCheck::start(parts.next().unwrap()).unwrap();
                parts.all(|part| check.extend(part).is_some()) && check.complete()
            };
            assert!(check(&bytes));
            assert!(!check(&bytes[..bytes.len() - 1]));
            assert!(TreeCheck::start(&bytes[..33]).is_none());
            assert!(TreeCheck::start(&bytes).unwrap().extend(&[0]).is_none());
            bytes[513] ^= 1;
            assert!(!check(&bytes));
        }
    }

    /// ADR 0318 第 6 条：两条合起来才是一笔。就算第一条完好、第二条也有自己的校验，
    /// 仍要认出只写到两条之间，后面接着上一次留下的另一份描述符。
    #[test]
    fn secured_creation_is_one_change() {
        let descriptor = |mask| crate::security::Given::everyone(mask).for_key();
        let path = wide(r"MACHINE\SOFTWARE\Vendor\New");
        let what = What::Create { class: wide("类别"), volatile: true, link: true };
        let create = Entry { path, time: 123, what };
        let security = Entry { what: What::Security(descriptor(1)), ..create.clone() };
        let mut bytes = Vec::new();
        create.write_with_security(&mut bytes, &descriptor(1));
        let mut seen = 0;
        assert_eq!(
            split(&bytes, |entry| {
                seen += 1;
                assert!(creates_volatile(entry));
            }),
            bytes.len()
        );
        assert_eq!(seen, 1);
        let first_len = length(&bytes).unwrap();
        assert_eq!(incomplete_size(&bytes), None);
        for at in 0..bytes.len() {
            let need = if at < 4 {
                None
            } else if at < first_len {
                Some(first_len)
            } else {
                Some(bytes.len())
            };
            assert_eq!(incomplete_size(&bytes[..at]), need);
            assert_eq!(split(&bytes[..at], |_| {}), 0, "只写到 {at}");
            bytes[at] ^= 1;
            assert_eq!(split(&bytes, |_| {}), 0, "坏在 {at}");
            bytes[at] ^= 1;
        }

        // 旧读法只认每条自己的长度和校验。第一条的类名、易失和链接两位，第二条的权限都得在。
        let first = one(&bytes).unwrap();
        let second = one(&bytes[first.len()..]).unwrap();
        assert_eq!(first.len() + second.len(), bytes.len());
        assert_eq!(Entry::read(first), Some(create.clone()));
        assert_eq!(Entry::read(second), Some(security.clone()));
        let mut other = first.to_vec();
        Entry { what: What::Security(descriptor(2)), ..security.clone() }.write(&mut other);
        assert_eq!(other.len(), bytes.len());
        assert_eq!(split(&other, |_| {}), 0);

        // 旧账没有配对标志，两次独立的操作仍可各自回放。
        let mut old = Vec::new();
        create.write(&mut old);
        let end = old.len();
        security.write(&mut old);
        assert_eq!(split(&old[..old.len() - 1], |_| {}), end);
        assert_eq!(split(&old, |_| {}), old.len());
        // 换种子后多了同名键，旧式分开写和新版一起写的描述符都要保留。
        for records in [&old, &bytes] {
            let registry = seeded(&[(r"\New", "extra")]);
            assert_eq!(registry.follow_all(records), records.len());
            // NtOpenKeyEx/link_without_target、link_itself_with_attribute：这里建的是尚无目标的链接。
            assert_eq!(open(&registry, r"\New").err(), Some(Status::OBJECT_NAME_NOT_FOUND));
            let link = registry.open(None, &wide(&format!(r"{HOME}\New")), OBJ_OPENLINK).unwrap();
            assert_eq!(link.security.handed(), descriptor(1));
            let seed = || seeded(&[(r"\New", "extra")]);
            let next = seed();
            next.lay_tree(Arc::new(registry.tree(&seed(), false)), 0);
            assert_eq!(vendor(&next, true), vendor(&seed(), true));
        }
    }

    /// ZwCreateKey、regshare.c 的 race：等到写锁时已经有人建好，用先到者的描述符。
    /// 追账、从头读、压成树、换了种子也一样。通知回调能在锁外看到完整的新键。
    #[test]
    fn secured_creation_keeps_the_first_descriptor() -> Result<(), Status> {
        use crate::security::Given;
        let book = Book::default();
        let a = Arc::new(process(&book));
        let b = plain();
        b.attach(Box::new(Late(Reader(book.clone(), AtomicUsize::new(0)))));
        let expected = Given::everyone(0x2_0019).for_key();
        let watch = OpenKey::new(open(&a, "")?, 0);
        let event = Arc::new(crate::Event::default());
        let check = (Arc::downgrade(&a), book.clone(), expected.clone());
        let notify = NotifyApc(Arc::new(move |status| {
            assert_eq!(status, Status::SUCCESS);
            let registry = check.0.upgrade().unwrap();
            assert!(registry.turn.try_lock().is_ok() && check.1 .0.try_lock().is_ok());
            assert_eq!(open(&registry, r"\New").unwrap().security.handed(), check.2);
        }));
        watch.notify(None, None, REG_NOTIFY_CHANGE_NAME, false, event.clone(), Some(notify))?;
        let path = wide(&format!(r"{HOME}\New"));
        // Registry Key Security and Access Rights：GENERIC_READ 展开成 KEY_READ。
        let first = Given::everyone(0x8000_0000);
        let (key, how) = a.create_secured(None, &path, &wide("类"), 0, 0, Some(first))?;
        assert_eq!(how, REG_CREATED_NEW_KEY);
        assert!(event.is_set());
        assert_eq!(key.security.handed(), expected);
        let bytes = book.0.lock().unwrap().clone();
        let (other, how) = b.create_secured(None, &path, &[], 0, 0, Some(Given::nobody()))?;
        assert_eq!(how, REG_OPENED_EXISTING_KEY);
        assert_eq!(other.security.handed(), expected);
        assert_eq!(*book.0.lock().unwrap(), bytes);
        let extra = seeded(&[(r"\New", "extra")]);
        assert_eq!(extra.follow_all(&bytes), bytes.len());
        for registry in [process(&book), from_tree(a.tree(&plain(), false)), extra] {
            assert_eq!(open(&registry, r"\New")?.security.handed(), expected);
        }
        Ok(())
    }

    /// ADR 0318：改描述符要先读旧的再换上，没接文件账时也要让两次修改排队。
    #[test]
    fn security_edits_take_turns() -> Result<(), Status> {
        let local = plain();
        let key = open(&local, "")?;
        let edit = local.prepare_security(&key)?;
        assert!(local.turn.try_lock().is_err());
        drop(edit);
        assert!(local.turn.try_lock().is_ok());

        let book = Book::default();
        let (a, b) = (process(&book), process(&book));
        let key = open(&a, "")?;
        let peer = open(&b, "")?;
        for mask in [1, 2] {
            let old = key.security.handed();
            assert_eq!(set_dacl(&a, &key, mask), Status::SUCCESS);
            b.fresh();
            assert_ne!(key.security.handed(), old);
            assert_eq!(peer.security.handed(), key.security.handed());
            assert_eq!(open(&process(&book), "")?.security.handed(), key.security.handed());
        }
        Ok(())
    }

    /// regshare.c 的 hears_same_value：预查之后才追到别人写的同一个值，不能再记第二笔。
    #[test]
    fn caught_up_value_is_not_written_twice() -> Result<(), Status> {
        let book = Book::default();
        let (a, b) = (process(&book), plain());
        b.attach(Box::new(Late(Reader(book.clone(), AtomicUsize::new(0)))));
        let held = open(&b, "")?;
        a.set_value(&open(&a, "")?, &wide("a"), 3, b"after")?;
        let end = book.0.lock().unwrap().len();
        b.set_value(&held, &wide("A"), 3, b"after")?;
        assert_eq!(book.0.lock().unwrap().len(), end);
        assert_eq!(tell(&held, true, true), tell(&open(&a, "")?, true, true));
        Ok(())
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
                                assert_eq!(set_dacl(r, &key, data[0] + 1), Status::SUCCESS);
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

    mod absent_paths;
    mod create_seed;
    mod created_link;
    mod link_seed;
    mod rename_seed;
    mod replaced_keys;
    mod seed_values;
    mod unset_values;
    mod volatile_seed;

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
        fn begin(&self, registry: &Registry) -> Option<Box<dyn Writer + '_>> {
            self.0.begin(registry)
        }
        fn read(&self, registry: &Registry) {
            self.0.read(registry);
        }
        fn listen(&self) {}
        fn flush(&self) -> bool {
            true
        }
    }

    /// ADR 0318、regshare.c 的 rename：旧句柄跟着键走。连续三层改名后才追账，删值要记新路径。
    #[test]
    fn reserve_after_ancestor_renames() -> Result<(), Status> {
        let book = Book::default();
        let (a, b) = (process(&book), process(&book));
        let old = open(&b, r"\One\Deep")?;
        let mut next = String::new();
        for (part, letter) in [(r"\One\Deep", 'd'), (r"\One", 'o'), ("", 'v')] {
            let name = letter.to_string().repeat(250);
            a.rename(&open(&a, part)?, &wide(&name))?;
            next = format!(r"\{name}{next}");
        }
        b.delete_value(&old, &wide("y"))?;
        let path = wide(&format!(r"\REGISTRY\MACHINE\SOFTWARE{next}"));
        for r in [&a, &process(&book)] {
            let found = r.open(None, &path, 0)?;
            assert_eq!(found.value(&wide("y")), Err(Status::OBJECT_NAME_NOT_FOUND));
        }
        Ok(())
    }

    /// reglink.c 的 make_through：初查时链接指向短路径，在等账本时换到长路径，建键和预留都跟新目标。
    #[test]
    fn reserve_after_link_changes_target() -> Result<(), Status> {
        let book = Book::default();
        let (a, b) = (process(&book), plain());
        b.attach(Box::new(Late(Reader(book.clone(), AtomicUsize::new(0)))));
        let link = make(&b, r"\Link", REG_OPTION_CREATE_LINK)?.0;
        let target = wide(view::LINK_VALUE);
        b.set_value(&link, &target, REG_LINK, &bytes(&wide(&format!(r"{HOME}\One"))))?;
        let mut next = String::from(HOME);
        for letter in ["a", "b", "c"] {
            next = format!(r"{next}\{}", letter.repeat(250));
            a.create(None, &wide(&next), &[], 0, 0)?;
        }
        let other = a.open(None, &link.path(), OBJ_OPENLINK)?;
        a.set_value(&other, &target, REG_LINK, &bytes(&wide(&next)))?;
        let (made, how) = make(&b, r"\Link\New", 0)?;
        assert_eq!(how, REG_CREATED_NEW_KEY);
        let path = wide(&format!(r"{next}\New"));
        assert_eq!(made.path(), path);
        for r in [&a, &process(&book)] {
            r.open(None, &path, 0)?;
            assert_eq!(open(r, r"\One\New").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        }
        Ok(())
    }

    /// 找完到拿到账本之间别的进程先建了同名的链接：照样答已经有了（reglink.c 的 make_link_again），不跟着它走
    #[test]
    fn a_link_made_meanwhile_is_a_collision() {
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
        assert_eq!(set_dacl(&a, &held, 1), Status::KEY_DELETED);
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

    /// ADR 0318 第 5 条、regshare.c 的 passing：查易失键要和照做时认出同一笔。
    /// 类名也得放得下，光是标志还在不算。这里直接给半笔，另由 split 核对整笔。
    #[test]
    fn volatile_scan_matches_replay() {
        let check = |bytes: &[u8]| {
            let expected = matches!(Entry::read(bytes), Some(Entry { what: What::Create { volatile: true, .. }, .. }));
            assert_eq!(creates_volatile(bytes), expected, "长度 {}", bytes.len());
        };
        for what in [
            What::Create { class: wide("分类"), volatile: true, link: false },
            What::Create { class: vec![], volatile: true, link: true },
            What::Create { class: vec![1], volatile: false, link: true },
            What::Create { class: vec![], volatile: false, link: false },
            What::Set { name: vec![1], kind: 1, data: vec![1; 16] },
            What::Security(vec![1; 16]),
        ] {
            let mut bytes = Vec::new();
            Entry { path: vec![1, 1, 0xd800], time: 1, what }.write(&mut bytes);
            for end in 0..=bytes.len() {
                check(&bytes[..end]);
            }
            bytes[HEAD + 8..HEAD + 12].copy_from_slice(&u32::MAX.to_le_bytes());
            check(&bytes);
        }
        check(&tree_entry(&plain().tree(&plain(), false)));
    }

    /// regshare.c 的 spell_other、spell_again、order_again：重放时换数据留原名，删后另写才换名次。
    #[test]
    fn replay_keeps_value_spelling_and_bytes() -> Result<(), Status> {
        let book = Book::default();
        let writer = process(&book);
        let key = open(&writer, "")?;
        let large = vec![7; 64 * 1024];
        writer.set_value(&key, &wide("Model"), 3, &[])?;
        writer.set_value(&key, &[], 3, &[0, 1])?;
        writer.set_value(&key, &wide("MODEL"), 3, &large)?;
        let reader = process(&book);
        let read = open(&reader, "")?;
        assert_eq!(read.value(&wide("model"))?, (3, large));
        assert_eq!(lock(&read).values[3].name, wide("Model"));
        writer.delete_value(&key, &wide("Model"))?;
        writer.set_value(&key, &wide("model"), 3, &[])?;
        reader.fresh();
        assert_eq!(read.value(&wide("MODEL"))?, (3, vec![]));
        assert_eq!(read.value(&[])?, (3, vec![0, 1]));
        assert_eq!(lock(&read).values[4].name, wide("model"));
        Ok(())
    }

    /// ADR 0318 第 1、4 条：七种改动，路径第一个字的低字节正好等于 TREE 也都要照做。
    /// 名字按 UTF-16 单元存，类名和二进制值按各自的长度读，不能吃进下一笔。
    #[test]
    fn tree_tag_in_an_ordinary_path() {
        let mut all = Vec::new();
        let mut expected = Vec::new();
        for what in [
            What::Create { class: wide("分类"), volatile: true, link: false },
            What::Delete,
            What::Rename(wide("改名")),
            What::Set { name: vec![0xd800, 0], kind: 3, data: vec![0, 8, 255] },
            What::Unset(Vec::new()),
            What::Written,
            What::Security(vec![8, 0, 1]),
        ] {
            let entry = Entry { path: wide(r"合\配置"), time: 0, what };
            let start = all.len();
            entry.write(&mut all);
            for end in start..all.len() {
                assert!(Entry::read(&all[start..end]).is_none());
            }
            expected.push(entry);
        }
        let mut seen = Vec::new();
        let used = split(&all, |entry| {
            assert_eq!(tree_in(entry), None);
            seen.push(Entry::read(entry));
        });
        assert_eq!(used, all.len());
        assert!(seen.into_iter().eq(expected.into_iter().map(Some)));
    }

    /// ADR 0318：账本原来的摆法。只对照开头八字节以后的内容，长度和校验另由 split 核对。
    #[test]
    fn old_value_layout() {
        let entry = Entry {
            path: wide("合"),
            time: 0x0807_0605_0403_0201,
            what: What::Set { name: wide("A"), kind: 3, data: vec![0, 8, 255] },
        };
        let mut out = Vec::new();
        entry.write(&mut out);
        assert_eq!(
            out[HEAD..],
            [1, 2, 3, 4, 5, 6, 7, 8, 2, 0, 0, 0, 8, 84, 4, 3, 0, 0, 0, 2, 0, 0, 0, 65, 0, 3, 0, 0, 0, 0, 8, 255]
        );
        assert_eq!(split(&out, |bytes| assert_eq!(Entry::read(bytes).as_ref(), Some(&entry))), out.len());
    }

    /// ADR 0318 第 4 条：照原格式摆一棵只在根上写过一个值的树，读和写分别核对。
    /// 开门只读到根节点的长度，映射后交来的是完整一笔，两处都要认得出它。
    #[test]
    fn old_tree_layout_and_header() -> Result<(), Status> {
        let old = [
            70, 0, 0, 0, 16, 0, 0, 0, b'R', 0, b'E', 0, b'G', 0, b'I', 0, b'S', 0, b'T', 0, b'R', 0, b'Y', 0,
            // 自己动过、时间、空类名和空描述符
            1, 1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0, 0, 0, 0, 0,
            // 没有删值，写了一个「合」，没有子节点
            0, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 8, 84, 3, 0, 0, 0, 3, 0, 0, 0, 0, 8, 255, 0, 0, 0, 0,
        ];
        let entry = tree_entry(&old);
        assert_eq!(tree_length(&entry[..TREE_HEADER]), Some(entry.len()));
        assert_eq!(tree_in(&entry), Some(TREE_AT));
        for cut in 0..entry.len() {
            assert_eq!(tree_in(&entry[..cut]), None);
            if cut < TREE_HEADER {
                assert_eq!(tree_length(&entry[..cut]), None);
            }
        }
        for at in [0, HEAD, HEAD + 8, TREE_AT - 1, TREE_AT] {
            let mut bad = entry.clone();
            bad[at] ^= 1;
            assert_eq!(tree_length(&bad), None, "第 {at} 字节");
        }
        assert_eq!(tree_in(&tree_entry(&[4, 0, 0, 0])), None);
        let name = wide("合");
        let read = from_tree(old.to_vec());
        assert_eq!(read.root.value(&name), Ok((3, vec![0, 8, 255])));
        // 只放根键，免得把初始化时建的 MACHINE、USER 等也写进来。
        let empty = || Registry {
            root: Key::new(&wide("REGISTRY"), &[], Weak::new(), false, false),
            ledger: OnceLock::new(),
            turn: Mutex::new(()),
        };
        let write = empty();
        write.set_value(&write.root, &name, 3, &[0, 8, 255])?;
        write.set_written(&write.root, 0x0807_0605_0403_0201)?;
        assert_eq!(write.tree(&empty(), false), old);
        Ok(())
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
