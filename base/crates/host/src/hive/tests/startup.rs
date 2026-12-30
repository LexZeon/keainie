// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 1、4、6 条，regshare.c 的 child_writes、died。验账和首次照做之间，
//! 按 Apple pwrite(2)、rename(2) 用另一把句柄制造故障。每次重试都另开注册表。

use super::*;
use std::fs;

fn seed(folder: &Folder) -> Arc<Registry> {
    let owner = process(folder);
    make(&owner, r"\Vendor", 0);
    set(&owner, r"\Vendor", "v", b"old");
    set(&owner, r"\Vendor", "v", b"new");
    owner
}

fn flip(log: &Book, end: u64) -> io::Result<()> {
    let at = HEAD + end - 1;
    let mut byte = [0];
    log.file.read_exact_at(&mut byte, at)?;
    log.file.write_all_at(&[byte[0] ^ 1], at)
}

fn stopped(log: Book, alone: Option<u64>) {
    let registry = plain();
    let mut began = false;
    let result = connect(&registry, log, alone, || false, |_, _| began = true);
    assert_eq!((result.is_err(), began, registry.is_kept()), (true, false, false));
}

#[test]
fn damaged_tail_before_first_read() -> io::Result<()> {
    for shared in [false, true] {
        let folder = Folder::new("start-tail");
        let owner = seed(&folder);
        let _keep = shared.then_some(owner);
        let (log, alone) = open(&folder.ledger(), &plain, false)?;
        assert_eq!(alone.is_none(), shared);
        let other = book(&folder);
        let end = other.end();
        flip(&other, end)?;
        stopped(log, alone);
        assert_eq!(other.end(), end);
        flip(&other, end)?;
        assert_eq!(value(&process(&folder), r"\Vendor", "v"), Ok(b"new".to_vec()));
    }
    Ok(())
}

#[test]
fn moved_before_first_read() -> io::Result<()> {
    let folder = Folder::new("start-move");
    drop(seed(&folder));
    let (log, alone) = open(&folder.ledger(), &plain, false)?;
    let saved = folder.0.join("saved");
    fs::rename(folder.ledger(), &saved)?;
    fs::copy(&saved, folder.ledger())?;
    stopped(log, alone);
    assert_eq!(fs::read(&saved)?, fs::read(folder.ledger())?);
    assert_eq!(value(&process(&folder), r"\Vendor", "v"), Ok(b"new".to_vec()));
    Ok(())
}

#[test]
fn damaged_tail_before_compaction() -> io::Result<()> {
    for shared in [false, true] {
        let folder = Folder::new("start-compact");
        let owner = seed(&folder);
        set(&owner, r"\Vendor", "long", &vec![7; LONG as usize]);
        let _keep = shared.then_some(owner);
        let log = book(&folder);
        let end = log.end();
        flip(&log, end)?;
        let before = fs::read(folder.ledger())?;
        let failed = if shared { log.shorten(&plain).is_err() } else { log.alone(&plain, end, false).is_err() };
        assert_eq!((failed, log.end()), (true, end));
        assert!(before == fs::read(folder.ledger())?);
        flip(&log, end)?;
        assert_eq!(value(&process(&folder), r"\Vendor", "long"), Ok(vec![7; LONG as usize]));
    }
    Ok(())
}

#[test]
fn damaged_tree_before_compaction() -> io::Result<()> {
    let folder = Folder::new("start-tree");
    let owner = seed(&folder);
    set(&owner, r"\Vendor", "long", &vec![1; LONG as usize]);
    let log = book(&folder);
    log.shorten(&plain)?;
    let end = log.end();
    set(&owner, r"\Vendor", "next", &vec![2; LONG as usize]);
    let before = log.end();
    flip(&log, end)?;
    assert_eq!((log.shorten(&plain).is_err(), log.end()), (true, before));
    flip(&log, end)?;
    log.shorten(&plain)?;
    let after = process(&folder);
    assert_eq!(value(&after, r"\Vendor", "long"), Ok(vec![1; LONG as usize]));
    assert_eq!(value(&after, r"\Vendor", "next"), Ok(vec![2; LONG as usize]));
    Ok(())
}

/// ADR 0318 第 4 条：只有整棵树才能代替前账。首笔就是树，头上的位置也不能消失。
#[test]
fn tree_changes_before_first_read() -> io::Result<()> {
    for missing in [true, false] {
        let folder = Folder::new("start-checked");
        let r = seed(&folder);
        make(&r, r"\Vendor\Now", REG_OPTION_VOLATILE);
        drop(r);
        let (log, alone) = open(&folder.ledger(), &plain, false)?;
        let other = book(&folder);
        let end = other.end();
        let change = |marker| {
            if missing {
                other.head.word(TREE).store(marker, Ordering::Release);
                Ok(())
            } else {
                flip(&other, end)
            }
        };
        assert_eq!(other.tree_range()?, Some((0, end)));
        change(0)?;
        stopped(log, alone);
        change(1)?;
        assert_eq!(value(&process(&folder), r"\Vendor", "v"), Ok(b"new".to_vec()));
    }
    Ok(())
}

/// ADR 0318 第 4 条：共享开门后对方接了新树，也要读到最后一次写入。
#[test]
fn shared_writer_advances_before_first_read() -> io::Result<()> {
    let folder = Folder::new("start-advance");
    let owner = seed(&folder);
    let (log, alone) = open(&folder.ledger(), &plain, false)?;
    assert!(alone.is_none());
    set(&owner, r"\Vendor", "large", &vec![2; LONG as usize]);
    book(&folder).shorten(&plain)?;
    set(&owner, r"\Vendor", "v", b"later");
    let registry = plain();
    assert!(connect(&registry, log, alone, || false, |_, _| ())?.is_none());
    assert_eq!(value(&registry, r"\Vendor", "v"), Ok(b"later".to_vec()));
    set(&registry, r"\Vendor", "v", b"reply");
    assert_eq!(value(&owner, r"\Vendor", "v"), Ok(b"reply".to_vec()));
    Ok(())
}

#[test]
fn registry_start_failure_reaches_parent() {
    let error = crate::load::Error::Registry(io::ErrorKind::InvalidData.into());
    assert_eq!(crate::child::status_of(&error), Status::REGISTRY_IO_FAILED);
    assert!(error.to_string().contains("注册表"));
}

/// ADR 0318 第 1、4 条：共享压短只追加。验过的账尾退到前一整笔，也不能接着读写。
#[test]
fn shared_end_retreats_to_valid_entry() -> io::Result<()> {
    let folder = Folder::new("start-retreat");
    let owner = seed(&folder);
    let (log, alone) = open(&folder.ledger(), &plain, false)?;
    assert!(alone.is_none());
    let other = book(&folder);
    let end = other.end();
    other.head.word(END).store(0, Ordering::Release);
    stopped(log, alone);
    other.head.word(END).store(end, Ordering::Release);
    set(&owner, r"\Vendor", "long", &vec![3; LONG as usize]);
    let previous = other.end();
    set(&owner, r"\Vendor", "v", b"last");
    let latest = other.end();
    let shared = book(&folder);
    other.head.word(END).store(previous, Ordering::Release);
    assert!(shared.shorten(&plain).is_err());
    assert_eq!(other.end(), previous);
    other.head.word(END).store(latest, Ordering::Release);
    assert_eq!(value(&process(&folder), r"\Vendor", "v"), Ok(b"last".to_vec()));
    Ok(())
}
