// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 1、4、6 条，0391，regshare 的 child_reads、child_writes。
//! 普通值里也能放一棵从另一份注册表导出的树。只改首页的位置，不碰树或包着它的那笔账。

use super::*;

const KEY: &str = r"\Vendor";

fn binary(owner: &Registry, log: &Book, pad: usize) -> io::Result<(u64, Vec<u8>)> {
    let other = plain();
    make(&other, KEY, 0);
    set(&other, KEY, "v", b"foreign");
    let mut data = vec![7; pad];
    data.extend(ledger::tree_entry(&other.tree(&plain(), true)));
    set(owner, KEY, "data", &data);
    let at = log.end() - (data.len() - pad) as u64;
    assert_eq!(log.bytes(at, log.end())?, &data[pad..]);
    Ok((at + 1, data))
}

fn seed(folder: &Folder) -> Arc<Registry> {
    let r = process(folder);
    make(&r, KEY, 0);
    set(&r, KEY, "v", b"keep");
    r
}

fn recover(name: &str, reboot: bool, first_tree: bool) -> io::Result<()> {
    let folder = Folder::new(name);
    let mut r = seed(&folder);
    if first_tree {
        make(&r, r"\Now", REG_OPTION_VOLATILE);
        drop(r);
        r = process(&folder);
    }
    let log = book(&folder);
    let range = log.tree_range()?;
    assert_eq!(range.is_some(), first_tree);
    let (marker, data) = binary(&r, &log, 3)?;
    set(&r, KEY, "next", b"two");
    let end = log.end();
    set(&r, KEY, "next", b"later");
    drop(r);
    log.head.word(END).store(end, Ordering::Release);
    log.head.word(TREE).store(marker, Ordering::Release);
    if reboot {
        log.head.word(BOOT).store(0, Ordering::Release);
    }
    let check = |r: &Registry| {
        assert_eq!(value(r, KEY, "v"), Ok(b"keep".to_vec()));
        assert_eq!(value(r, KEY, "data").as_ref(), Ok(&data));
        assert_eq!(value(r, KEY, "next"), Ok(if reboot { b"later".to_vec() } else { b"two".to_vec() }));
    };
    let original = std::fs::read(folder.ledger())?;
    let r = process(&folder);
    check(&r);
    assert_eq!(log.tree_range()?, range);
    if reboot {
        assert_eq!(left_aside(&folder), 0);
    } else {
        assert_kept(&folder, &original);
    }
    set(&r, KEY, "after", b"three");
    drop(r);
    let next = process(&folder);
    check(&next);
    assert_eq!(value(&next, KEY, "after"), Ok(b"three".to_vec()));
    Ok(())
}

#[test]
fn same_boot() -> io::Result<()> {
    recover("boundary-same", false, false)
}

#[test]
fn earlier_tree() -> io::Result<()> {
    recover("boundary-old", false, true)
}

#[test]
fn next_boot() -> io::Result<()> {
    recover("boundary-reboot", true, true)
}

#[test]
fn shared_open() -> io::Result<()> {
    let folder = Folder::new("boundary-shared");
    let owner = seed(&folder);
    let log = book(&folder);
    let (marker, _) = binary(&owner, &log, 0)?;
    log.head.word(TREE).store(marker, Ordering::Release);
    assert_shared_refuses(&folder, &std::fs::read(folder.ledger())?);
    log.head.word(TREE).store(0, Ordering::Release);
    assert_eq!(value(&process(&folder), KEY, "v"), Ok(b"keep".to_vec()));
    Ok(())
}

#[test]
fn appended_after_check() -> io::Result<()> {
    let folder = Folder::new("boundary-new");
    let owner = seed(&folder);
    let (checked, alone) = open(&folder.ledger(), &plain, false)?;
    let log = book(&folder);
    let (marker, _) = binary(&owner, &log, STEP as usize + 1)?;
    log.head.word(TREE).store(marker, Ordering::Release);
    let r = plain();
    let result = connect(&r, checked, alone, || false, |_, _| ());
    log.head.word(TREE).store(0, Ordering::Release);
    assert_eq!((result.is_err(), r.is_kept()), (true, false), "读到 {:?}", value(&r, KEY, "v"));
    assert_eq!(value(&process(&folder), KEY, "v"), Ok(b"keep".to_vec()));
    Ok(())
}

#[test]
fn shared_compaction() -> io::Result<()> {
    let folder = Folder::new("boundary-compact");
    let owner = seed(&folder);
    let log = book(&folder);
    let (marker, _) = binary(&owner, &log, 1)?;
    set(&owner, KEY, "later", &vec![5; LONG as usize]);
    log.head.word(TREE).store(marker, Ordering::Release);
    let before = std::fs::read(folder.ledger())?;
    let result = log.shorten(&plain);
    assert_eq!((result.is_err(), std::fs::read(folder.ledger())? == before), (true, true));
    log.head.word(TREE).store(0, Ordering::Release);
    assert!(log.shorten(&plain)?.is_some());
    assert_eq!(value(&process(&folder), KEY, "v"), Ok(b"keep".to_vec()));
    Ok(())
}

// ADR 0318 第 6 条：前面一笔的长度坏了，后面可能还有唯一可用的树。
// 无从判断它是树还是值的一部分时，不能猜着覆盖。
#[test]
fn broken_length_before_tree() -> io::Result<()> {
    let folder = Folder::new("boundary-length");
    two_trees(&folder);
    let log = book(&folder);
    let length = log.bytes(0, 4)?;
    for size in [0, 1, 8, u32::MAX] {
        log.file.write_all_at(&size.to_le_bytes(), HEAD)?;
        let before = std::fs::read(folder.ledger())?;
        assert!(open(&folder.ledger(), &plain, false).is_err());
        assert!(std::fs::read(folder.ledger())? == before);
        assert_eq!(left_aside(&folder), 0);
    }
    log.file.write_all_at(&length, HEAD)?;
    assert_eq!(value(&process(&folder), KEY, "old"), Ok(b"one".to_vec()));
    Ok(())
}

#[test]
#[ignore = "手动量重开共享账的时间"]
fn cost() -> io::Result<()> {
    for (count, size) in [(1, 1024 * 1024), (2048, 4)] {
        let folder = Folder::new("boundary-cost");
        let owner = seed(&folder);
        let mut data = vec![0; size];
        for i in 0..count {
            data[0] = i as u8;
            set(&owner, KEY, "pad", &data);
        }
        let log = book(&folder);
        assert!(log.shorten(&plain)?.is_some());
        let (at, _) = log.tree_range()?.unwrap();
        assert!(at > STEP);
        let mut times = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            for _ in 0..40 {
                drop(process(&folder));
            }
            times.push(start.elapsed().as_micros() / 40);
        }
        println!("{count}×{size} 树前 {at} 字节，重开微秒 {times:?}");
    }
    Ok(())
}

// ADR 0318 第 4 条：压短后，值里的树也跟着进了真正的树。错指向内层时
// 要找回外层整笔，末尾的设置也要留下。
#[test]
fn inside_compacted_tree() -> io::Result<()> {
    let folder = Folder::new("boundary-inner");
    let r = seed(&folder);
    let (_, data) = binary(&r, &book(&folder), 0)?;
    make(&r, r"\Now", REG_OPTION_VOLATILE);
    drop(r);
    let owner = process(&folder);
    let log = book(&folder);
    let end = log.end();
    let tree = log.bytes(0, end)?;
    let at = tree.windows(data.len()).position(|part| part == data).unwrap();
    assert!(at > 0);
    set(&owner, KEY, "last", b"later");
    drop(owner);
    log.head.word(TREE).store(at as u64 + 1, Ordering::Release);
    assert_shared_refuses(&folder, &std::fs::read(folder.ledger())?);
    let after = process(&folder);
    assert_eq!(log.tree_range()?, Some((0, end)));
    assert_eq!(value(&after, KEY, "v"), Ok(b"keep".to_vec()));
    assert_eq!(value(&after, KEY, "data"), Ok(data));
    assert_eq!(value(&after, KEY, "last"), Ok(b"later".to_vec()));
    assert_eq!(left_aside(&folder), 0);
    Ok(())
}

// ADR 0369：建键、描述符各有自己的长度。让建键的前四字节分在两块，
// 正常共享压短的新树在两条之后，刚验过旧账的读方和后来者都能接上。
#[test]
fn split_length_and_paired_records() -> io::Result<()> {
    for left in 0..=4 {
        let folder = Folder::new("boundary-pair");
        let owner = seed(&folder);
        let log = book(&folder);
        let (checked, alone) = open(&folder.ledger(), &plain, false)?;
        let before = log.end();
        set(&owner, KEY, "pad", b"");
        let overhead = log.end() - before;
        let pad = vec![7; (STEP - left - log.end() - overhead) as usize];
        set(&owner, KEY, "pad", &pad);
        assert_eq!(log.end(), STEP - left);
        let parent = owner.open(None, &path(KEY), 0).unwrap();
        let given = base_nt::security::Given::default();
        owner.create_secured(Some(&parent), &wide("Child"), &[], 0, 0, Some(given)).unwrap();
        let at = log.end();
        assert!(log.shorten(&plain)?.is_some());
        assert_eq!(log.tree_range()?, Some((at, log.end())));
        let first = plain();
        assert!(connect(&first, checked, alone, || false, |_, _| ())?.is_none());
        let second = process(&folder);
        for registry in [&first, &second] {
            assert!(registry.open(None, &path(r"\Vendor\Child"), 0).is_ok());
            assert!(value(registry, KEY, "pad").unwrap() == pad);
        }
    }
    Ok(())
}
