// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 4、6 条和 regshare.c 的 child_writes、died。按 Apple pwrite(2) 用另一把句柄
//! 在压短算好新树后、写出新树后改文件。只改本线程的测试账，不让写锁里的代码回调。

use super::*;

enum Edit {
    Entry(u64, Vec<u8>),
    Last,
    Cut,
    Listener,
    Alias,
    Marker,
}

thread_local! {
    static EDIT: std::cell::Cell<Option<(bool, Edit)>> = const { std::cell::Cell::new(None) };
}

pub(in crate::hive) fn change(book: &Book, written: bool, end: u64, length: usize) -> io::Result<()> {
    let Some((late, edit)) = EDIT.take() else { return Ok(()) };
    if written != late {
        EDIT.set(Some((late, edit)));
        return Ok(());
    }
    let other = File::options().read(true).write(true).open(&book.path)?;
    match edit {
        Edit::Entry(at, bytes) => other.write_all_at(&bytes, HEAD + at),
        Edit::Cut => other.set_len(HEAD + end + length as u64 - 1),
        Edit::Last => {
            let last = HEAD + end + length as u64 - 1;
            let mut byte = [0];
            other.read_exact_at(&mut byte, last)?;
            other.write_all_at(&[byte[0] ^ 1], last)
        }
        Edit::Listener => {
            book.head.word(LISTENERS).fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        Edit::Alias => std::fs::hard_link(&book.path, book.path.with_extension("alias")),
        Edit::Marker => {
            book.head.word(TREE).store(0, Ordering::Release);
            Ok(())
        }
    }
}

fn seed(folder: &Folder, size: usize) -> Arc<Registry> {
    let owner = process(folder);
    make(&owner, r"\Vendor", 0);
    set(&owner, r"\Vendor", "large", &vec![7; size]);
    owner
}

fn read(r: &Registry) -> Result<Vec<u8>, Status> {
    value(r, r"\Vendor", "v")
}

// 最后一笔换成等长、校验也对的另一笔。不能靠文件号、长度或只查校验有没有坏。
fn changed_tail(late: bool) -> io::Result<()> {
    let folder = Folder::new("shared-tail");
    let owner = seed(&folder, LONG as usize);
    let log = book(&folder);
    let from = log.end();
    set(&owner, r"\Vendor", "v", b"new");
    let at = log.end();
    let incoming = log.bytes(from, at)?;
    set(&owner, r"\Vendor", "v", b"old");
    let end = log.end();
    assert_eq!(end - at, incoming.len() as u64);
    let mut expected = std::fs::read(folder.ledger())?;
    expected[(HEAD + at) as usize..(HEAD + end) as usize].copy_from_slice(&incoming);
    EDIT.set(Some((late, Edit::Entry(at, incoming))));
    let refused = log.shorten(&plain).is_err();
    assert!(EDIT.take().is_none());
    let after = std::fs::read(folder.ledger())?;
    let published = log.end() != end || log.tree_range()?.is_some();
    if late {
        // 同次开机另一份接入能压短重试。换次开机的题另用刚失败时的原样。
        let joined = process(&folder);
        assert_eq!(read(&joined), Ok(b"new".to_vec()));
        set(&joined, r"\Vendor", "v", b"next");
        assert_eq!(read(&owner), Ok(b"next".to_vec()));
    }
    drop((owner, log));
    let restarted = after_power_loss(&folder, &after, |_| {});
    assert_eq!((refused, published, read(&restarted)), (true, false, Ok(b"new".to_vec())));
    assert!(after.starts_with(&expected[..(HEAD + end) as usize]));
    if !late {
        assert!(expected == after);
    }
    Ok(())
}

#[test]
fn before_adding_tree() -> io::Result<()> {
    changed_tail(false)
}

#[test]
fn after_adding_tree() -> io::Result<()> {
    changed_tail(true)
}

// 已经接过一次树。只换有效树里的值，后面新写的尾账仍然完整。
#[test]
fn different_previous_tree() -> io::Result<()> {
    let folder = Folder::new("shared-previous");
    let owner = seed(&folder, LONG as usize);
    set(&owner, r"\Vendor", "v", b"old");
    let log = book(&folder);
    log.shorten(&plain)?;
    let (at, first) = log.tree_range()?.ok_or(io::ErrorKind::InvalidData)?;
    let other = Folder::new("shared-incoming");
    let incoming = seed(&other, LONG as usize);
    set(&incoming, r"\Vendor", "v", b"new");
    let replacement = ledger::tree_entry(&incoming.tree(&plain(), true));
    assert_eq!(first - at, replacement.len() as u64);
    set(&owner, r"\Vendor", "later", &vec![8; LONG as usize]);
    let end = log.end();
    EDIT.set(Some((true, Edit::Entry(at, replacement))));
    let failed = log.shorten(&plain).is_err();
    assert_eq!((failed, log.end(), log.tree_range()?), (true, end, Some((at, first))));
    let joined = process(&folder);
    assert_eq!(read(&joined), Ok(b"new".to_vec()));
    assert!(value(&joined, r"\Vendor", "later").unwrap() == vec![8; LONG as usize]);
    assert_eq!(log.tree_range()?, Some((end, log.end())));
    Ok(())
}

// 压短失败仍能按原账接入。原来的写者也能接着记，下一份从新位置重新压短。
#[test]
fn short_draft_during_open() -> io::Result<()> {
    let folder = Folder::new("shared-short");
    let owner = seed(&folder, (STEP * 2 + 3) as usize);
    set(&owner, r"\Vendor", "v", b"old");
    let log = book(&folder);
    let end = log.end();
    EDIT.set(Some((true, Edit::Cut)));
    let joined = process(&folder);
    assert!(EDIT.take().is_none());
    assert_eq!((log.end(), log.tree_range()?, read(&joined)), (end, None, Ok(b"old".to_vec())));
    set(&owner, r"\Vendor", "v", b"new");
    assert_eq!(read(&joined), Ok(b"new".to_vec()));
    let retry = log.end();
    assert_eq!(read(&process(&folder)), Ok(b"new".to_vec()));
    assert_eq!(log.tree_range()?, Some((retry, log.end())));
    Ok(())
}

#[test]
fn edited_draft_is_not_published() -> io::Result<()> {
    let folder = Folder::new("shared-edit");
    let owner = seed(&folder, (STEP * 3 + 5) as usize);
    set(&owner, r"\Vendor", "v", b"one");
    let log = book(&folder);
    let end = log.end();
    EDIT.set(Some((true, Edit::Last)));
    let failed = log.shorten(&plain).is_err();
    assert_eq!((failed, log.end(), log.tree_range()?), (true, end, None));
    set(&owner, r"\Vendor", "v", b"two");
    log.shorten(&plain)?;
    assert_eq!(log.tree()?.map(|tree| tree.end), Some(log.end()));
    assert_eq!(read(&process(&folder)), Ok(b"two".to_vec()));
    Ok(())
}

#[test]
fn alias_before_publication() -> io::Result<()> {
    let folder = Folder::new("shared-alias");
    let owner = seed(&folder, LONG as usize);
    let log = book(&folder);
    let end = log.end();
    EDIT.set(Some((true, Edit::Alias)));
    let failed = log.shorten(&plain).is_err();
    assert_eq!((failed, log.end()), (true, end));
    std::fs::remove_file(folder.ledger().with_extension("alias"))?;
    log.shorten(&plain)?;
    set(&owner, r"\Vendor", "v", b"ok");
    assert_eq!(read(&process(&folder)), Ok(b"ok".to_vec()));
    Ok(())
}

#[test]
fn marker_changes_before_second_tree() -> io::Result<()> {
    let folder = Folder::new("shared-marker");
    let owner = seed(&folder, LONG as usize);
    let log = book(&folder);
    log.shorten(&plain)?;
    let old = log.head.word(TREE).load(Ordering::Acquire);
    set(&owner, r"\Vendor", "large", &vec![9; LONG as usize]);
    let end = log.end();
    EDIT.set(Some((true, Edit::Marker)));
    let failed = log.shorten(&plain).is_err();
    assert_eq!((failed, log.end(), log.tree_range()?), (true, end, None));
    log.head.word(TREE).store(old, Ordering::Release);
    log.shorten(&plain)?;
    assert_eq!(log.tree_range()?, Some((end, log.end())));
    Ok(())
}

#[test]
fn new_listener_can_join() -> io::Result<()> {
    let folder = Folder::new("shared-listener");
    let owner = seed(&folder, LONG as usize);
    let log = book(&folder);
    for late in [false, true] {
        set(&owner, r"\Vendor", "large", &vec![u8::from(late); LONG as usize]);
        let end = log.end();
        EDIT.set(Some((late, Edit::Listener)));
        log.shorten(&plain)?;
        assert_eq!(log.tree_range()?, Some((end, log.end())));
    }
    assert_eq!(log.head.word(LISTENERS).load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
#[ignore = "手动量共享压短的代价"]
fn cost() -> io::Result<()> {
    for size in [LONG, 1 << 20] {
        let folder = Folder::new("shared-cost");
        let owner = seed(&folder, size as usize);
        let log = book(&folder);
        log.shorten(&plain)?;
        let mut times = Vec::new();
        for i in 0..15 {
            set(&owner, r"\Vendor", "next", &vec![i; (size / 2 + LONG) as usize]);
            let end = log.end();
            let start = Instant::now();
            log.shorten(&plain)?;
            times.push(start.elapsed().as_micros());
            assert_eq!(log.tree_range()?, Some((end, log.end())));
        }
        times.sort_unstable();
        println!("原值 {size} 字节，共享压短中位 {} 微秒", times[7]);
        assert!(value(&process(&folder), r"\Vendor", "next").unwrap() == vec![14; (size / 2 + LONG) as usize]);
    }
    Ok(())
}
