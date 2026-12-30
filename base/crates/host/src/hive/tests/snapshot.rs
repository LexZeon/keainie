// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 1、4 条、0391 和 regshare.c 的 child_reads、child_writes。
//! 用 Apple pwrite(2)、ftruncate(2) 模拟另一把句柄改了原账，不改映射的首页。

use super::*;

const KEY: &str = r"\Vendor\Settings\Cold";
const SIZE: usize = 2 * STEP as usize + 13;

fn seed(folder: &Folder) -> io::Result<()> {
    let r = process(folder);
    make(&r, r"\Vendor", 0);
    make(&r, r"\Vendor\Settings", 0);
    make(&r, KEY, 0);
    set(&r, KEY, "data", &vec![7; SIZE]);
    drop(r);
    // 独占开门先压成一棵树。
    drop(process(folder));
    let log = book(folder);
    assert_eq!(log.tree_range()?, Some((0, log.end())));
    Ok(())
}

fn alternate(end: u64) -> Vec<u8> {
    let r = plain();
    make(&r, r"\Vendor", 0);
    make(&r, r"\Vendor\Settings", 0);
    make(&r, KEY, 0);
    set(&r, KEY, "data", &vec![6; SIZE]);
    let other = ledger::tree_entry(&r.tree(&plain(), true));
    assert_eq!(other.len() as u64, end);
    other
}

fn sample(r: &Registry) -> Result<(usize, u8, u8), Status> {
    value(r, KEY, "data").map(|v| (v.len(), v[STEP as usize], v[SIZE - 1]))
}

#[test]
fn late_read_after_equal_rewrite() -> io::Result<()> {
    let folder = Folder::new("snapshot-equal");
    seed(&folder)?;
    let first = process(&folder);
    let second = process(&folder);
    let log = book(&folder);
    let end = log.end();
    let saved = log.bytes(0, end)?;
    log.file.write_all_at(&alternate(end), HEAD)?;
    let both = (sample(&first), sample(&second));
    log.file.write_all_at(&saved, HEAD)?;
    assert_eq!(both, (Ok((SIZE, 7, 7)), Ok((SIZE, 7, 7))));
    set(&second, KEY, "data", b"later");
    assert_eq!(value(&first, KEY, "data"), Ok(b"later".to_vec()));
    drop((log, first, second));
    assert_eq!(value(&process(&folder), KEY, "data"), Ok(b"later".to_vec()));
    Ok(())
}

#[test]
fn late_read_after_regrowth() -> io::Result<()> {
    let folder = Folder::new("snapshot-grow");
    seed(&folder)?;
    let r = process(&folder);
    let log = book(&folder);
    let end = log.end();
    let saved = log.bytes(0, end)?;
    log.file.set_len(HEAD + STEP)?;
    // 补回长度后再碰树。旧实现也不会去读文件范围外的页。
    log.file.set_len(HEAD + end)?;
    let answer = sample(&r);
    log.file.write_all_at(&saved, HEAD)?;
    assert_eq!(answer, Ok((SIZE, 7, 7)));
    Ok(())
}

#[test]
fn different_valid_tree_before_connect() -> io::Result<()> {
    for shared in [false, true] {
        let folder = Folder::new("snapshot-before");
        seed(&folder)?;
        let _owner = shared.then(|| process(&folder));
        let (log, alone) = open(&folder.ledger(), &plain, false)?;
        assert_eq!(alone.is_none(), shared);
        let other = book(&folder);
        let end = other.end();
        let saved = other.bytes(0, end)?;
        other.file.write_all_at(&alternate(end), HEAD)?;
        let r = plain();
        let mut began = false;
        let result = connect(&r, log, alone, || false, |_, _| began = true);
        let seen = sample(&r);
        other.file.write_all_at(&saved, HEAD)?;
        assert_eq!((result.is_err(), began, r.is_kept()), (true, false, false), "读到 {seen:?}");
        assert_eq!(sample(&process(&folder)), Ok((SIZE, 7, 7)));
    }
    Ok(())
}

#[test]
fn read_and_retry_while_short() -> io::Result<()> {
    let folder = Folder::new("snapshot-short");
    seed(&folder)?;
    let r = process(&folder);
    let log = book(&folder);
    let end = log.end();
    let saved = log.bytes(0, end)?;
    log.file.set_len(HEAD + STEP)?;
    // 只有首页仍然共用。未展开的键读到原值，但不能在缺了一截的前账后面续写。
    assert!(value(&r, KEY, "data").unwrap() == vec![7; SIZE]);
    let key = r.open(None, &path(KEY), 0).unwrap();
    let write = || r.set_value(&key, &wide("data"), 3, b"next");
    assert_eq!(write(), Err(Status::REGISTRY_IO_FAILED));
    assert_eq!(log.end(), end);
    assert_eq!(log.file.metadata()?.len(), HEAD + STEP);
    assert_eq!(sample(&r), Ok((SIZE, 7, 7)));
    log.file.write_all_at(&saved, HEAD)?;
    write().unwrap();
    drop((key, r, log));
    assert_eq!(value(&process(&folder), KEY, "data"), Ok(b"next".to_vec()));
    Ok(())
}

#[test]
fn short_read_is_not_a_bad_checksum() -> io::Result<()> {
    let folder = Folder::new("snapshot-io");
    seed(&folder)?;
    let log = book(&folder);
    let end = log.end();
    let range = log.tree_range()?;
    for size in [STEP, end - 1] {
        let saved = log.bytes(size, end)?;
        log.file.set_len(HEAD + size)?;
        // 取过文件长度到读正文之间变短。读不到不等于原件校验不合，不能按断账收短。
        assert_eq!(log.whole_tree(range, end).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(log.end(), end);
        log.file.write_all_at(&saved, HEAD + size)?;
        assert!(log.whole_tree(range, end)?.is_some());
    }
    Ok(())
}

#[test]
fn new_tree_replaced_before_connect() -> io::Result<()> {
    for shared in [true, false] {
        let folder = Folder::new("snapshot-compact");
        seed(&folder)?;
        let owner = process(&folder);
        set(&owner, KEY, "data", &vec![8; SIZE]);
        let _keep = shared.then_some(owner);
        let (log, alone) = open(&folder.ledger(), &plain, false)?;
        assert_eq!(alone.is_none(), shared);
        let other = book(&folder);
        let (at, end) = other.tree_range()?.unwrap();
        assert_eq!(at != 0, shared);
        let saved = other.bytes(at, end)?;
        other.file.write_all_at(&alternate(end - at), HEAD + at)?;
        let r = plain();
        let result = connect(&r, log, alone, || false, |_, _| ());
        other.file.write_all_at(&saved, HEAD + at)?;
        assert_eq!((result.is_err(), r.is_kept()), (true, false));
        assert_eq!(sample(&process(&folder)), Ok((SIZE, 8, 8)));
    }
    Ok(())
}

#[test]
fn published_tree_advances_before_connect() -> io::Result<()> {
    let folder = Folder::new("snapshot-next");
    seed(&folder)?;
    let owner = process(&folder);
    let (log, alone) = open(&folder.ledger(), &plain, false)?;
    let other = book(&folder);
    set(&owner, KEY, "data", &vec![8; SIZE]);
    other.shorten(&plain)?;
    let (at, end) = other.tree_range()?.unwrap();
    assert!(at > 0);
    let r = plain();
    assert!(connect(&r, log, alone, || false, |_, _| ())?.is_none());
    other.file.write_all_at(&alternate(end - at), HEAD + at)?;
    assert_eq!(sample(&r), Ok((SIZE, 8, 8)));
    Ok(())
}

#[test]
fn published_tree_retreats_before_connect() -> io::Result<()> {
    let folder = Folder::new("snapshot-back");
    seed(&folder)?;
    let owner = process(&folder);
    set(&owner, KEY, "data", &vec![8; SIZE]);
    let other = book(&folder);
    other.shorten(&plain)?;
    let (log, alone) = open(&folder.ledger(), &plain, false)?;
    let (at, _) = other.tree_range()?.unwrap();
    assert!(at > 0);
    other.head.word(TREE).store(1, Ordering::Release);
    let r = plain();
    let result = connect(&r, log, alone, || false, |_, _| ());
    other.head.word(TREE).store(at + 1, Ordering::Release);
    assert_eq!((result.is_err(), r.is_kept()), (true, false));
    assert_eq!(sample(&process(&folder)), Ok((SIZE, 8, 8)));
    Ok(())
}
