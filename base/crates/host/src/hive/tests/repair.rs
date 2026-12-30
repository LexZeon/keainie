// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 6 条、0391、regshare.c 的 child_reads 和 died。独占者刚算出断处，
//! 在它抄副本或改首页前，另一把句柄按 Apple pwrite(2) 把原件补好。

use super::*;
use std::fs;

const KEY: &str = r"\Vendor";

thread_local! {
    static EARLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PATCH: std::cell::Cell<Option<(u64, Vec<u8>)>> = const { std::cell::Cell::new(None) };
}

pub(in crate::hive) fn before_snapshot(path: &Path) -> io::Result<()> {
    if EARLY.take() {
        change(path)?;
    }
    Ok(())
}

pub(in crate::hive) fn change(path: &Path) -> io::Result<()> {
    if let Some((at, bytes)) = PATCH.take() {
        File::options().write(true).open(path)?.write_all_at(&bytes, at)?;
    }
    Ok(())
}

fn seed(folder: &Folder, size: usize) -> io::Result<Vec<u8>> {
    let r = process(folder);
    make(&r, KEY, 0);
    set(&r, KEY, "v", b"old");
    if size != 0 {
        set(&r, KEY, "data", &vec![7; size]);
    }
    set(&r, KEY, "v", b"new");
    drop(r);
    let end = book(folder).end();
    let mut bytes = fs::read(folder.ledger())?;
    bytes.truncate((HEAD + end) as usize);
    Ok(bytes)
}

// 停在接账以前，不能用旧判断去做续装。再开、续写、重开都应读到补好的值。
fn race(folder: &Folder, before: &[u8], at: usize, patch: &[u8]) -> io::Result<()> {
    let file = folder.ledger();
    fs::write(&file, before)?;
    let id = file.metadata()?.ino();
    let mut expected = before.to_vec();
    expected.resize(expected.len().max(at + patch.len()), 0);
    expected[at..at + patch.len()].copy_from_slice(patch);
    PATCH.set(Some((at as u64, patch.to_vec())));
    let r = plain();
    let mut began = false;
    let result = attach(&r, &folder.0, plain, || false, false, |_, _| began = true);
    assert!(PATCH.take().is_none());
    let unchanged = file.metadata()?.ino() == id && fs::read(&file)? == expected;
    let seen = value(&r, KEY, "v");
    assert_eq!((result.is_err(), began, r.is_kept(), unchanged), (true, false, false, true), "读到 {seen:?}");
    assert_eq!(left_aside(folder), 0);
    let next = process(folder);
    assert_eq!(value(&next, KEY, "v"), Ok(b"new".to_vec()));
    set(&next, KEY, "after", b"more");
    drop(next);
    let last = process(folder);
    assert_eq!(value(&last, KEY, "v"), Ok(b"new".to_vec()));
    assert_eq!(value(&last, KEY, "after"), Ok(b"more".to_vec()));
    Ok(())
}

#[test]
fn restored_last_byte() -> io::Result<()> {
    let folder = Folder::new("repair-last");
    let mut bytes = seed(&folder, 0)?;
    let last = bytes.len() - 1;
    let good = bytes[last];
    bytes[last] ^= 1;
    race(&folder, &bytes, last, &[good])
}

#[test]
fn missing_fragment_arrives() -> io::Result<()> {
    let folder = Folder::new("repair-grow");
    let bytes = seed(&folder, 0)?;
    let at = bytes.len() - 3;
    race(&folder, &bytes[..at], at, &bytes[at..])
}

#[test]
fn short_page_completed() -> io::Result<()> {
    let folder = Folder::new("repair-page");
    let bytes = seed(&folder, 0)?;
    race(&folder, &bytes[..5], 5, &bytes[5..])
}

#[test]
fn magic_restored() -> io::Result<()> {
    let folder = Folder::new("repair-kind");
    let mut bytes = seed(&folder, 0)?;
    bytes[0] ^= 1;
    race(&folder, &bytes, 0, &MAGIC.to_le_bytes())
}

#[test]
fn reboot_finds_new_tail() -> io::Result<()> {
    let folder = Folder::new("repair-boot");
    let mut bytes = seed(&folder, 0)?;
    set_word(&mut bytes, BOOT, 0);
    set_word(&mut bytes, END, 0);
    let at = bytes.len() - 3;
    race(&folder, &bytes[..at], at, &bytes[at..])
}

#[test]
fn published_end_changes() -> io::Result<()> {
    let folder = Folder::new("repair-end");
    let mut bytes = seed(&folder, 0)?;
    let end = bytes.len() as u64 - HEAD;
    set_word(&mut bytes, END, 0);
    // ADR 0393：树位置正常，只因有未公布的整笔才要修。此时补回账尾也不能清零。
    race(&folder, &bytes, END * 8, &end.to_le_bytes())?;
    set_word(&mut bytes, TREE, u64::MAX);
    race(&folder, &bytes, END * 8, &end.to_le_bytes())
}

#[test]
fn large_last_byte() -> io::Result<()> {
    let folder = Folder::new("repair-large");
    let mut bytes = seed(&folder, Contents::LIMIT as usize + 3)?;
    let last = bytes.len() - 1;
    let good = bytes[last];
    bytes[last] ^= 1;
    race(&folder, &bytes, last, &[good])
}

fn compact(folder: &Folder) -> io::Result<Vec<u8>> {
    seed(folder, 0)?;
    make(&process(folder), r"\Now", REG_OPTION_VOLATILE);
    drop(process(folder));
    assert_eq!(book(folder).tree_range()?, Some((0, book(folder).end())));
    fs::read(folder.ledger())
}

#[test]
fn restored_only_tree() -> io::Result<()> {
    let folder = Folder::new("repair-tree");
    let mut bytes = compact(&folder)?;
    let last = bytes.len() - 1;
    let good = bytes[last];
    bytes[last] ^= 1;
    race(&folder, &bytes, last, &[good])
}

/// 首次查到树坏了，但修账取原件时已经补好。应按补好的内容重新认树。
#[test]
fn corrected_before_snapshot() -> io::Result<()> {
    let folder = Folder::new("repair-early");
    let mut bytes = compact(&folder)?;
    let last = bytes.len() - 1;
    let good = bytes[last];
    bytes[last] ^= 1;
    fs::write(folder.ledger(), &bytes)?;
    EARLY.set(true);
    PATCH.set(Some((last as u64, vec![good])));
    let next = process(&folder);
    assert!(!EARLY.take() && PATCH.take().is_none());
    assert_eq!(value(&next, KEY, "v"), Ok(b"new".to_vec()));
    assert_eq!(left_aside(&folder), 0);
    assert_eq!(book(&folder).tree_range()?, Some((0, book(&folder).end())));
    Ok(())
}

/// 首页漏记树位置，重找以后、写回以前，另一把句柄换入同长的完整树。
#[test]
fn recovered_tree_replaced() -> io::Result<()> {
    let folder = Folder::new("repair-replace");
    let mut bytes = compact(&folder)?;
    set_word(&mut bytes, TREE, 0);
    let copy = plain();
    make(&copy, KEY, 0);
    set(&copy, KEY, "v", b"old");
    let older = ledger::tree_entry(&copy.tree(&plain(), true));
    assert_eq!(older.len(), bytes.len() - HEAD as usize);
    let good = bytes.split_off(HEAD as usize);
    bytes.extend_from_slice(&older);
    race(&folder, &bytes, HEAD as usize, &good)
}

#[test]
#[ignore = "手动量换次开机核账的代价"]
fn cost() -> io::Result<()> {
    let folder = Folder::new("repair-cost");
    for size in [0, Contents::LIMIT as usize + 3] {
        let mut bytes = seed(&folder, size)?;
        set_word(&mut bytes, BOOT, 0);
        let file = folder.ledger();
        let mut times = Vec::new();
        for _ in 0..15 {
            fs::write(&file, &bytes)?;
            let out = File::options().read(true).write(true).open(&file)?;
            crate::shared::ofd(out.as_raw_fd(), ALIVE, libc::F_WRLCK, true)?;
            let now = Instant::now();
            let (log, _) = check(out, &file)?;
            times.push(now.elapsed().as_micros());
            assert_eq!(log.end() + HEAD, bytes.len() as u64);
        }
        times.sort_unstable();
        println!("换开机号 {} 字节，中位数 {} 微秒", bytes.len(), times[7]);
    }
    Ok(())
}
