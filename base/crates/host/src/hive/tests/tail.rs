// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 1、4、6 条、0391 和 regshare.c 的 child_reads、child_writes。
//! 用另一把句柄按 Apple pwrite(2) 把末笔换成前一笔。两笔都由注册表写出，长度和校验都对。

use super::*;

const KEY: &str = r"\Vendor";

struct Change {
    other: Book,
    at: u64,
    old: Vec<u8>,
    new: Vec<u8>,
}

impl Change {
    fn prepare(owner: &Registry, folder: &Folder) -> io::Result<Self> {
        let other = book(folder);
        let start = other.end();
        set(owner, KEY, "v", b"old");
        let at = other.end();
        set(owner, KEY, "v", b"new");
        let old = other.bytes(start, at)?;
        let new = other.bytes(at, other.end())?;
        assert_eq!(old.len(), new.len());
        assert_ne!(old, new);
        Ok(Self { other, at, old, new })
    }

    fn put(&self, bytes: &[u8]) -> io::Result<()> {
        self.other.file.write_all_at(bytes, HEAD + self.at)
    }

    fn refuse(&self, log: Book, alone: Option<u64>) -> io::Result<()> {
        let r = plain();
        let mut began = false;
        let result = connect(&r, log, alone, || false, |_, _| began = true);
        let seen = value(&r, KEY, "v");
        self.put(&self.new)?;
        assert_eq!((result.is_err(), began, r.is_kept()), (true, false, false), "读到 {seen:?}");
        Ok(())
    }
}

fn replaced(shared: bool, tree: bool, recover: bool) -> io::Result<()> {
    let folder = Folder::new("tail-before");
    let owner = process(&folder);
    make(&owner, KEY, 0);
    if tree {
        set(&owner, KEY, "large", &vec![1; LONG as usize]);
        book(&folder).shorten(&plain)?;
    }
    let change = Change::prepare(&owner, &folder)?;
    let _keep = shared.then_some(owner);
    if recover {
        change.other.head.word(BOOT).store(0, Ordering::Release);
    }
    let (log, alone) = open(&folder.ledger(), &plain, false)?;
    assert_eq!((alone.is_none(), log.tree_range()?.is_some()), (shared, tree));
    change.put(&change.old)?;
    change.refuse(log, alone)?;
    assert_eq!(value(&process(&folder), KEY, "v"), Ok(b"new".to_vec()));
    Ok(())
}

#[test]
fn before_first() -> io::Result<()> {
    replaced(false, false, false)
}

#[test]
fn after_tree() -> io::Result<()> {
    replaced(true, true, false)
}

#[test]
fn after_recovery() -> io::Result<()> {
    replaced(false, true, true)
}

#[test]
fn before_shared_append() -> io::Result<()> {
    let folder = Folder::new("tail-append");
    let owner = process(&folder);
    make(&owner, KEY, 0);
    let change = Change::prepare(&owner, &folder)?;
    let (log, alone) = open(&folder.ledger(), &plain, false)?;
    change.put(&change.old)?;
    set(&owner, KEY, "later", b"other");
    change.refuse(log, alone)?;
    let r = process(&folder);
    assert_eq!(value(&r, KEY, "v"), Ok(b"new".to_vec()));
    assert_eq!(value(&r, KEY, "later"), Ok(b"other".to_vec()));
    Ok(())
}

fn before_compaction(shared: bool) -> io::Result<()> {
    let folder = Folder::new("tail-compact");
    let owner = process(&folder);
    make(&owner, KEY, 0);
    set(&owner, KEY, "large", &vec![1; 2 * STEP as usize]);
    let change = Change::prepare(&owner, &folder)?;
    let end = change.other.end();
    let _keep = shared.then_some(owner);
    // ADR 0391：验过账以后，第一次照做以前，正好要准备两份种子。
    let seed = || {
        change.put(&change.old).unwrap();
        plain()
    };
    let r = plain();
    let mut began = false;
    let result = attach(&r, &folder.0, seed, || false, false, |_, _| began = true);
    let seen = value(&r, KEY, "v");
    let published = change.other.end() != end || !same(&folder.ledger(), &change.other.file)?;
    assert_eq!((result.is_err(), began, r.is_kept(), published), (true, false, false, false), "读到 {seen:?}");
    change.put(&change.new)?;
    let retry = process(&folder);
    assert_eq!(value(&retry, KEY, "v"), Ok(b"new".to_vec()));
    assert!(book(&folder).tree_range()?.is_some());
    Ok(())
}

#[test]
fn before_exclusive_compaction() -> io::Result<()> {
    before_compaction(false)
}

#[test]
fn before_shared_compaction() -> io::Result<()> {
    before_compaction(true)
}

// ADR 0318 第 6 条：恢复时发现树位置坏了，公布的账尾又落在半笔里面。
// 从头找到树、补读最后一笔，两次读到的尾账都要核对。
#[test]
fn recovered_in_two_parts() -> io::Result<()> {
    for last in [false, true] {
        let folder = Folder::new("tail-split");
        let owner = process(&folder);
        make(&owner, KEY, 0);
        set(&owner, KEY, "large", &vec![1; LONG as usize]);
        let other = book(&folder);
        other.shorten(&plain)?;
        let tree = other.tree_range()?;
        let first = Change::prepare(&owner, &folder)?;
        let second = Change::prepare(&owner, &folder)?;
        drop(owner);
        let end = other.end();
        other.head.word(TREE).store(u64::MAX, Ordering::Release);
        other.head.word(END).store(end - 1, Ordering::Release);
        let (log, alone) = open(&folder.ledger(), &plain, false)?;
        assert_eq!((alone, log.tree_range()?), (Some(end), tree));
        let change = if last { second } else { first };
        change.put(&change.old)?;
        change.refuse(log, alone)?;
        assert_eq!(value(&process(&folder), KEY, "v"), Ok(b"new".to_vec()));
    }
    Ok(())
}

#[test]
fn append_during_open() -> io::Result<()> {
    let folder = Folder::new("tail-next");
    let owner = process(&folder);
    make(&owner, KEY, 0);
    let change = Change::prepare(&owner, &folder)?;
    let (log, alone) = open(&folder.ledger(), &plain, false)?;
    set(&owner, KEY, "large", &vec![2; STEP as usize + 1]);
    let r = plain();
    assert!(connect(&r, log, alone, || false, |_, _| ())?.is_none());
    assert_eq!(value(&r, KEY, "v"), Ok(b"new".to_vec()));
    assert!(value(&r, KEY, "large").unwrap() == vec![2; STEP as usize + 1]);
    set(&r, KEY, "v", b"reply");
    assert_eq!(value(&owner, KEY, "v"), Ok(b"reply".to_vec()));
    let next = process(&folder);
    assert!(change.other.tree_range()?.is_some());
    assert_eq!(value(&next, KEY, "v"), Ok(b"reply".to_vec()));
    Ok(())
}

// ADR 0318 第 4 条：先公布账尾再公布树。首次核对能读到新树的整笔，
// 但用的仍是旧位置。接入时按新位置读，只照做树后的账。
#[test]
fn tree_marker_arrives_late() -> io::Result<()> {
    let folder = Folder::new("tail-marker");
    let owner = process(&folder);
    make(&owner, KEY, 0);
    let change = Change::prepare(&owner, &folder)?;
    let other = &change.other;
    set(&owner, KEY, "large", &vec![2; STEP as usize + 1]);
    other.shorten(&plain)?;
    let marker = other.head.word(TREE).swap(0, Ordering::AcqRel);
    assert_ne!(marker, 0);
    let mut log = book(&folder);
    assert!(log.valid_shared()?);
    other.head.word(TREE).store(marker, Ordering::Release);
    set(&owner, KEY, "v", b"later");
    let r = plain();
    assert!(connect(&r, log, None, || false, |_, _| ())?.is_none());
    assert_eq!(value(&r, KEY, "v"), Ok(b"later".to_vec()));
    Ok(())
}

// ADR 0318 第 4 条：晚到的树位置必须指着整笔。普通二进制值可以恰好存了一棵完整的树。
#[test]
fn tree_inside_checked_value() -> io::Result<()> {
    let folder = Folder::new("tail-binary");
    let owner = process(&folder);
    make(&owner, KEY, 0);
    set(&owner, KEY, "v", b"keep");
    let other = book(&folder);
    let empty = ledger::tree_entry(&plain().tree(&plain(), true));
    set(&owner, KEY, "data", &empty);
    let (log, alone) = open(&folder.ledger(), &plain, false)?;
    let at = other.end() - empty.len() as u64;
    assert_eq!(other.bytes(at, other.end())?, empty);
    other.head.word(TREE).store(at + 1, Ordering::Release);
    let r = plain();
    let result = connect(&r, log, alone, || false, |_, _| ());
    other.head.word(TREE).store(0, Ordering::Release);
    let seen = value(&r, KEY, "v");
    assert_eq!((result.is_err(), r.is_kept()), (true, false), "读到 {seen:?}");
    let retry = process(&folder);
    assert_eq!(value(&retry, KEY, "v"), Ok(b"keep".to_vec()));
    assert_eq!(value(&retry, KEY, "data"), Ok(empty));
    Ok(())
}
