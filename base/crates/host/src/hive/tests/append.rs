// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 1、6 条、0369 和 regshare.c 的 child_writes、died、hears_same_value。
//! 用另一个打开的文件在追加后、改本地前动手。只在本线程试一次，写锁里不回调。

use super::*;
use std::fs;

enum Edit {
    Replace,
    Stop,
    Last,
    Cut,
    Alias,
    Listener,
    Marker,
    LostEnd,
}

thread_local! {
    static EDIT: std::cell::Cell<Option<Edit>> = const { std::cell::Cell::new(None) };
}

pub(in crate::hive) fn change(book: &Book, end: u64, length: usize) -> io::Result<()> {
    let Some(edit) = EDIT.take() else { return Ok(()) };
    let file = File::options().read(true).write(true).open(&book.path)?;
    let last = HEAD + end + length as u64 - 1;
    match edit {
        Edit::Stop => file.write_all_at(&[1], last + 1),
        Edit::Replace => {
            // 两笔长度相同，换入从校验起的所有字节，保留开头写入的长度。
            let entry = book.bytes(end - 2 * length as u64, end - length as u64)?;
            assert_eq!(ledger::length(&entry), Some(length));
            file.write_all_at(&entry[4..], HEAD + end + 4)
        }
        Edit::Last => {
            let mut byte = [0];
            file.read_exact_at(&mut byte, last)?;
            file.write_all_at(&[byte[0] ^ 1], last)
        }
        Edit::Cut => file.set_len(last),
        Edit::Alias => fs::hard_link(&book.path, book.path.with_extension("alias")),
        Edit::Listener => {
            book.head.word(LISTENERS).fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        Edit::Marker => file.write_all_at(&1u64.to_le_bytes(), (TREE * 8) as u64),
        Edit::LostEnd => file.write_all_at(&0u64.to_le_bytes(), (END * 8) as u64),
    }
}

fn read(r: &Registry) -> Result<Vec<u8>, Status> {
    value(r, r"\Vendor", "v")
}

fn conflict(name: &str, edit: Edit, size: usize) -> io::Result<()> {
    let folder = Folder::new(name);
    let (a, b) = (process(&folder), process(&folder));
    let key = make(&a, r"\Vendor", 0).0;
    let log = book(&folder);
    // Replace 从末尾往前两笔取等长的 alt。
    set(&a, r"\Vendor", "v", b"alt");
    set(&a, r"\Vendor", "v", b"old");
    let end = log.end();
    let watch = OpenKey::new(key.clone(), 0);
    let event = Arc::new(base_nt::Event::new(true, false));
    watch.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone()).unwrap();
    assert_eq!(read(&b), Ok(b"old".to_vec()));
    let data = vec![7; size];
    let write = || a.set_value(&key, &wide("v"), 3, &data);
    EDIT.set(Some(edit));
    let answer = write();
    assert!(EDIT.take().is_none());
    let observed = (answer, event.is_set(), log.end() > end);
    // 恢复测试动过的首页和名字，留一份给模拟换次开机。
    log.head.word(END).store(end, Ordering::Release);
    log.head.word(TREE).store(0, Ordering::Release);
    let alias = folder.ledger().with_extension("alias");
    if alias.exists() {
        fs::remove_file(alias)?;
    }
    let saved = fs::read(folder.ledger())?;
    assert_eq!(observed, (Err(Status::REGISTRY_IO_FAILED), false, false));
    assert_eq!(read(&a), Ok(b"old".to_vec()));
    assert_eq!(read(&b), Ok(b"old".to_vec()));
    write().unwrap();
    assert!(event.is_set());
    assert!(read(&b).unwrap() == data);
    drop((a, b, log, watch, key));
    assert!(read(&process(&folder)).unwrap() == data);
    assert_eq!(read(&after_power_loss(&folder, &saved, |_| {})), Ok(b"old".to_vec()));
    Ok(())
}

#[test]
fn another_valid_value() -> io::Result<()> {
    conflict("append-other", Edit::Replace, 3)
}

#[test]
fn damaged_stop() -> io::Result<()> {
    conflict("append-stop", Edit::Stop, 3)
}

#[test]
fn last_piece() -> io::Result<()> {
    conflict("append-last", Edit::Last, 2 * STEP as usize + 1)
}

#[test]
fn truncated_value() -> io::Result<()> {
    conflict("append-cut", Edit::Cut, 3)
}

#[test]
fn added_alias() -> io::Result<()> {
    conflict("append-alias", Edit::Alias, 3)
}

#[test]
fn different_tree() -> io::Result<()> {
    conflict("append-tree", Edit::Marker, 3)
}

#[test]
fn end_moved_back() -> io::Result<()> {
    conflict("append-end", Edit::LostEnd, 3)
}

#[test]
fn secured_creation() -> Result<(), Status> {
    let folder = Folder::new("append-secured");
    let (a, b) = (process(&folder), process(&folder));
    let key = make(&a, r"\Vendor", 0).0;
    let create = || {
        let given = base_nt::security::Given::default();
        a.create_secured(Some(&key), &wide("Child"), &[], 0, 0, Some(given)).map(|(_, how)| how)
    };
    EDIT.set(Some(Edit::Last));
    assert_eq!(create(), Err(Status::REGISTRY_IO_FAILED));
    for r in [&a, &b] {
        assert_eq!(r.open(None, &path(r"\Vendor\Child"), 0).unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
    }
    assert_eq!(create()?, REG_CREATED_NEW_KEY);
    b.open(None, &path(r"\Vendor\Child"), 0)?;
    drop((a, b));
    process(&folder).open(None, &path(r"\Vendor\Child"), 0)?;
    Ok(())
}

#[test]
fn listener_is_not_a_conflict() {
    let folder = Folder::new("append-listener");
    let a = process(&folder);
    make(&a, r"\Vendor", 0);
    EDIT.set(Some(Edit::Listener));
    set(&a, r"\Vendor", "v", b"ok");
    assert!(EDIT.take().is_none());
    assert_eq!(read(&process(&folder)), Ok(b"ok".to_vec()));
}

// ADR 0318 第 6 条：先写长值，半路失败，接着写短值。长值的二进制数据里
// 恰好有一笔完整旧记录，换次开机扫描到盘尾也不能把它接在短值后面。
#[test]
fn shorter_retry_leaves_no_extra_entry() -> io::Result<()> {
    let folder = Folder::new("append-retry");
    let a = process(&folder);
    let key = make(&a, r"\Vendor", 0).0;
    let log = book(&folder);
    let start = log.end();
    set(&a, r"\Vendor", "v", b"old");
    let mut data = b"new".to_vec();
    data.extend(log.bytes(start, log.end())?);
    data.resize(data.len() * 4, 0);
    SHORT_WRITE.set(true);
    assert_eq!(a.set_value(&key, &wide("v"), 3, &data), Err(Status::REGISTRY_IO_FAILED));
    set(&a, r"\Vendor", "v", b"new");
    assert_eq!(read(&a), Ok(b"new".to_vec()));
    drop((a, log, key));
    let bytes = fs::read(folder.ledger())?;
    assert_eq!(read(&after_power_loss(&folder, &bytes, |_| {})), Ok(b"new".to_vec()));
    Ok(())
}

#[test]
#[ignore = "手动量普通追加开销"]
fn cost() {
    for (size, count) in [(4, 2000u32), (131073, 8)] {
        let folder = Folder::new("append-cost");
        let a = process(&folder);
        let key = make(&a, r"\Vendor", 0).0;
        let name = wide("v");
        let mut data = vec![0; size];
        let mut samples = Vec::new();
        for _ in 0..9 {
            let start = Instant::now();
            for i in 0..count {
                data[..4].copy_from_slice(&i.to_le_bytes());
                a.set_value(&key, &name, 3, &data).unwrap();
            }
            samples.push(start.elapsed().as_nanos() / u128::from(count));
        }
        samples.sort_unstable();
        println!("{size} 字节，追加中位 {} 纳秒", samples[4]);
        drop(a);
        assert!(read(&process(&folder)).unwrap() == data);
    }
}

/// ADR 0393。长值写到一半失败，里头恰好有一整笔旧改值，落在随后接上的共享树末尾。换次开机不能把它当成后来写的。
#[test]
fn tree_after_failed_value() -> io::Result<()> {
    let source = Folder::new("append-source");
    let (a, log) = (process(&source), book(&source));
    make(&a, r"\Vendor", 0);
    set(&a, r"\Vendor", "v", b"old");
    let end = log.end();
    set(&a, r"\Vendor", "v", b"stale");
    let stale = log.bytes(end, log.end())?;
    let header = stale.len() - b"stale".len();

    let folder = Folder::new("append-tree-after");
    let a = process(&folder);
    let key = make(&a, r"\Vendor", 0).0;
    set(&a, r"\Vendor", "v", b"old");
    set(&a, r"\Vendor", "large", &vec![7; LONG as usize]);
    let log = book(&folder);
    let next = ledger::tree_entry(&a.tree(&plain(), true)).len();
    let mut data = vec![2; (next + stale.len()) * 3];
    data[next - header..][..stale.len()].copy_from_slice(&stale);
    let end = log.end();
    SHORT_WRITE.set(true);
    assert_eq!(a.set_value(&key, &wide("v"), 3, &data), Err(Status::REGISTRY_IO_FAILED));
    assert!(!SHORT_WRITE.get());
    log.shorten(&plain)?;
    assert_eq!(log.end() - end, next as u64);
    let saved = fs::read(folder.ledger())?;
    drop((a, key, log));
    assert_eq!(read(&after_power_loss(&folder, &saved, |_| {})), Ok(b"old".to_vec()));
    Ok(())
}
