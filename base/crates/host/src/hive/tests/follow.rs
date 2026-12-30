// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 1、4、6 条和 regshare.c 的 rename、child_writes、hears_unvalue。
//! 两份打开共用临时账本，晚读的一份持有改名前的句柄。用第三把文件句柄模拟坏账。

use super::*;

enum Damage {
    Longer,
    Body,
    Marker,
    Past,
}

fn across_tree(name: &str, damage: Damage) -> io::Result<()> {
    let folder = Folder::new(name);
    let (a, b) = (process(&folder), process(&folder));
    let key = make(&a, r"\Old", 0).0;
    set(&a, r"\Old", "keep", b"one");
    let held = b.open(None, &path(r"\Old"), 0).unwrap();
    let event = Arc::new(base_nt::Event::new(true, false));
    let watch = OpenKey::new(held.clone(), 0);
    watch.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone()).unwrap();
    let log = book(&folder);
    // 先有一笔改名，再压短。失败后要能停在树前，原来的句柄跟到最后的新名。
    a.rename(&key, &wide("Middle")).unwrap();
    set(&a, r"\Middle", "pad", &vec![9; 2 * STEP as usize + 3]);
    b.fresh();
    assert!(event.is_set());
    a.rename(&key, &wide("Before")).unwrap();
    log.shorten(&plain)?;
    let (at, after) = log.tree_range()?.unwrap();
    let tree = log.bytes(at, after)?;
    a.rename(&key, &wide("New")).unwrap();
    let end = log.end();
    let marker = log.head.word(TREE);
    match damage {
        Damage::Longer => {
            // 两层长度同时多算下一笔，树头仍自洽。
            let len = (end - at) as u32;
            log.file.write_all_at(&len.to_le_bytes(), HEAD + at)?;
            log.file.write_all_at(&(len - ledger::TREE_AT as u32).to_le_bytes(), HEAD + at + ledger::TREE_AT as u64)?;
        }
        Damage::Body => log.file.write_all_at(&[tree[tree.len() - 1] ^ 1], HEAD + after - 1)?,
        Damage::Marker => marker.store(after + 1, Ordering::Release),
        Damage::Past => marker.store(u64::MAX, Ordering::Release),
    }
    let saved = std::fs::read(folder.ledger())?;
    let event = Arc::new(base_nt::Event::new(true, false));
    watch.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone()).unwrap();
    let delete = || b.delete_value(&held, &wide("keep"));
    for _ in 0..2 {
        b.fresh();
        let answer = delete();
        if answer.is_ok() && matches!(damage, Damage::Longer) {
            println!("原句柄 {:?}，改名方 {:?}", held.value(&wide("keep")), value(&a, r"\New", "keep"));
        }
        assert_eq!((answer, event.is_set(), log.end() > end), (Err(Status::REGISTRY_IO_FAILED), false, false));
        assert_eq!(held.value(&wide("keep")).unwrap().1, b"one");
    }
    assert!(std::fs::read(folder.ledger())? == saved);
    marker.store(at + 1, Ordering::Release);
    log.file.write_all_at(&tree, HEAD + at)?;
    delete().unwrap();
    assert!(event.is_set());
    assert!(Arc::ptr_eq(&held, &b.open(None, &path(r"\New"), 0).unwrap()));
    assert_eq!(value(&a, r"\New", "keep"), Err(Status::OBJECT_NAME_NOT_FOUND));
    drop((log, a, b, key, held, watch));
    let reopened = process(&folder);
    assert_eq!(value(&reopened, r"\New", "keep"), Err(Status::OBJECT_NAME_NOT_FOUND));
    assert!(value(&reopened, r"\New", "pad").unwrap() == vec![9; 2 * STEP as usize + 3]);
    Ok(())
}

#[test]
fn length_includes_rename() -> io::Result<()> {
    across_tree("follow-length", Damage::Longer)
}

#[test]
fn damaged_body() -> io::Result<()> {
    across_tree("follow-body", Damage::Body)
}

#[test]
fn marker_at_rename() -> io::Result<()> {
    across_tree("follow-marker", Damage::Marker)
}

#[test]
fn impossible_marker() -> io::Result<()> {
    across_tree("follow-past", Damage::Past)
}

#[test]
fn truncated_after_read() -> io::Result<()> {
    let folder = Folder::new("follow-cut");
    let a = process(&folder);
    let key = make(&a, r"\Old", 0).0;
    set(&a, r"\Old", "v", b"old");
    let log = book(&folder);
    let end = log.end();
    let saved = log.bytes(0, end)?;
    log.file.set_len(HEAD + end - 1)?;
    let write = || a.set_value(&key, &wide("v"), 3, b"new");
    assert_eq!(write(), Err(Status::REGISTRY_IO_FAILED));
    assert_eq!(log.file.metadata()?.len(), HEAD + end - 1);
    assert_eq!(value(&a, r"\Old", "v").unwrap(), b"old");
    log.file.write_all_at(&saved, HEAD)?;
    write().unwrap();
    drop((a, log, key));
    assert_eq!(value(&process(&folder), r"\Old", "v").unwrap(), b"new");
    Ok(())
}

#[test]
#[ignore = "手动量追账和续写"]
fn cost() -> io::Result<()> {
    for (size, count) in [(4, 1000u32), (262147, 4)] {
        let folder = Folder::new("follow-cost");
        let (a, b) = (process(&folder), process(&folder));
        let key = make(&a, r"\Key", 0).0;
        let log = book(&folder);
        let name = wide("v");
        let mut data = vec![9; size];
        let (mut write, mut read) = (Vec::new(), Vec::new());
        for batch in 0..9 {
            let start = Instant::now();
            for i in 0..count {
                data[..4].copy_from_slice(&(batch * count + i).to_le_bytes());
                a.set_value(&key, &name, 3, &data).unwrap();
            }
            write.push(start.elapsed().as_nanos() / u128::from(count));
            log.shorten(&plain)?;
            let start = Instant::now();
            b.fresh();
            read.push(start.elapsed().as_nanos() / u128::from(count));
            assert!(value(&b, r"\Key", "v").unwrap() == data);
        }
        write.sort_unstable();
        read.sort_unstable();
        println!("{size} 字节，每笔写 {}、追 {} 纳秒", write[4], read[4]);
    }
    Ok(())
}

// ADR 0318、0394：只改首页，不按上面的数真的申请空间。读写失败后可追上正常的新账。
#[test]
fn impossible_end() {
    let folder = Folder::new("follow-end");
    let (a, b) = (process(&folder), process(&folder));
    let key = make(&a, r"\Old", 0).0;
    let log = book(&folder);
    set(&a, r"\Old", "v", b"old");
    let held = b.open(None, &path(r"\Old"), 0).unwrap();
    a.rename(&key, &wide("New")).unwrap();
    let end = log.end();
    let write = || b.set_value(&held, &wide("v"), 3, b"new");
    for bad in [u64::MAX, 1 << 48, log.file.metadata().unwrap().len() - HEAD + 1, 0] {
        log.head.word(END).store(bad, Ordering::Release);
        b.fresh();
        assert_eq!(write(), Err(Status::REGISTRY_IO_FAILED));
        assert_eq!(log.end(), bad);
        assert_eq!(held.value(&wide("v")).unwrap().1, b"old");
    }
    log.head.word(END).store(end, Ordering::Release);
    write().unwrap();
    assert_eq!(value(&a, r"\New", "v").unwrap(), b"new");
}

// ADR 0318 第 4 条：写方先公布账尾，再公布树位置。只见到前一步时也能追完多棵树。
#[test]
fn earlier_trees_and_late_marker() -> io::Result<()> {
    let folder = Folder::new("follow-late");
    let (a, b, c) = (process(&folder), process(&folder), process(&folder));
    let log = book(&folder);
    make(&a, r"\Key", 0);
    for i in 0..3u8 {
        set(&a, r"\Key", "v", &vec![i; STEP as usize + 7]);
        log.shorten(&plain)?;
    }
    let marker = log.head.word(TREE);
    let latest = marker.swap(0, Ordering::AcqRel);
    assert!(latest > 0);
    assert!(value(&b, r"\Key", "v").unwrap() == vec![2; STEP as usize + 7]);
    marker.store(latest, Ordering::Release);
    assert!(value(&c, r"\Key", "v").unwrap() == vec![2; STEP as usize + 7]);
    set(&c, r"\Key", "v", b"next");
    assert_eq!(value(&b, r"\Key", "v").unwrap(), b"next");
    Ok(())
}

// ADR 0369、0394：第一条的尾部或第二条跨块，都不能先露出一把不带描述符的键。
#[test]
fn two_records_across_boundary() -> io::Result<()> {
    for units in [32720, 32768] {
        let folder = Folder::new("follow-pair");
        let (a, b) = (process(&folder), process(&folder));
        let log = book(&folder);
        let parent = make(&a, r"\Old", 0).0;
        let held = b.open(None, &path(r"\Old"), 0).unwrap();
        let at = log.end();
        let name = wide("Child");
        let given = base_nt::security::Given::default();
        a.create_secured(Some(&parent), &name, &vec![97; units], 0, 0, Some(given)).unwrap();
        let end = log.end();
        let bytes = log.bytes(at, end)?;
        let first = ledger::length(&bytes).unwrap();
        assert_eq!(first < STEP as usize, units == 32720);
        assert!(bytes.len() > STEP as usize && first < bytes.len());
        log.file.write_all_at(&[bytes[first + 4] ^ 1], HEAD + at + first as u64 + 4)?;
        assert_eq!(b.open(Some(&held), &name, 0).unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
        assert_eq!(b.set_value(&held, &name, 3, b"x"), Err(Status::REGISTRY_IO_FAILED));
        log.file.write_all_at(&bytes, HEAD + at)?;
        b.open(Some(&held), &name, 0).unwrap();
        b.set_value(&held, &name, 3, b"x").unwrap();
        assert_eq!(value(&a, r"\Old", "Child").unwrap(), b"x");
    }
    Ok(())
}
