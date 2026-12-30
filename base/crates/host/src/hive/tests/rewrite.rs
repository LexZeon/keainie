// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 4～6 条。用另一次打开按 Apple pwrite(2) 原地改写，另测追加和截短。

use super::*;
use std::fs;

pub(super) fn edit_last(path: &Path) -> io::Result<()> {
    let file = File::options().read(true).write(true).open(path)?;
    let last = file.metadata()?.len() - 1;
    let mut byte = [0];
    file.read_exact_at(&mut byte, last)?;
    file.write_all_at(&[byte[0] ^ 1], last)
}

fn seed(folder: &Folder, data: &[u8]) {
    let r = process(folder);
    make(&r, r"\Vendor", 0);
    set(&r, r"\Vendor", "v", data);
    make(&r, r"\Vendor\Now", REG_OPTION_VOLATILE);
}

/// regshare.c 的 child_writes：写好的值要能重开读到。换入的是同样长的另一份有效账。
#[test]
fn new_value_before_rename() -> io::Result<()> {
    let folder = Folder::new("edit-original");
    let other = Folder::new("edit-other");
    seed(&folder, b"old");
    seed(&other, b"new");
    let file = folder.ledger();
    let incoming = file.with_extension("incoming");
    fs::rename(other.ledger(), &incoming)?;
    let before = file.metadata()?;
    assert_eq!(before.len(), incoming.metadata()?.len());
    let mut bytes = fs::read(&incoming)?;
    set_word(&mut bytes, BUSY, 1);
    set_word(&mut bytes, ROOM, 0);
    fs::write(&incoming, &bytes)?;
    CHANGE.set(Some(Change::Rewrite));
    let stopped = open(&file, &plain, false).is_err();
    assert!(CHANGE.get().is_none());
    let observed = fs::read(&file)?;
    let same = before.ino() == file.metadata()?.ino() && observed == bytes;
    assert_eq!((stopped, value(&process(&folder), r"\Vendor", "v")), (true, Ok(b"new".to_vec())));
    assert!(same);
    Ok(())
}

#[test]
fn growth_before_rename() -> io::Result<()> {
    let folder = Folder::new("edit-grow");
    seed(&folder, b"old");
    let file = folder.ledger();
    let mut bytes = fs::read(&file)?;
    CHANGE.set(Some(Change::Append));
    assert!(open(&file, &plain, false).is_err());
    // 开账成功核对后已独占，begin 先亮 BUSY 并撤掉预留记号。
    set_word(&mut bytes, BUSY, 1);
    set_word(&mut bytes, ROOM, 0);
    bytes.extend_from_slice(b"more");
    assert!(bytes == fs::read(file)?);
    Ok(())
}

/// 压不成保留原账，继续改值。重开重试时绕开已被改过的草稿。
#[test]
fn draft_changed_after_sync() -> io::Result<()> {
    for (change, size) in
        [(Change::EditDraft, LONG + 1), (Change::CutDraft, LONG + 1), (Change::EditDraft, Contents::LIMIT + STEP)]
    {
        let folder = Folder::new("edit-draft");
        seed(&folder, &vec![7; size as usize]);
        let file = folder.ledger();
        let old = file.metadata()?.ino();
        let draft = file.with_extension(format!("{}.new", std::process::id()));
        CHANGE.set(Some(change));
        let opened = open(&file, &plain, false);
        assert_eq!(file.metadata()?.ino(), old);
        drop(opened?);
        let changed = fs::read(&draft)?;
        if change == Change::CutDraft {
            assert_eq!(changed.len(), 5);
        } else {
            assert!(changed.len() > LONG as usize);
        }
        let next = process(&folder);
        assert_eq!(value(&next, r"\Vendor", "v").unwrap().len(), size as usize);
        assert_ne!(file.metadata()?.ino(), old);
        set(&next, r"\Vendor", "v", b"kept");
        drop(next);
        let r = process(&folder);
        assert_eq!(value(&r, r"\Vendor", "v"), Ok(b"kept".to_vec()));
        assert!(r.open(None, &path(r"\Vendor\Now"), 0).is_err());
        assert!(fs::read(draft)? == changed);
    }
    Ok(())
}

#[test]
fn restart_only_with_intact_copy() -> io::Result<()> {
    for change in [Change::EditCopy, Change::LateEditCopy, Change::EditSource] {
        let folder = Folder::new("edit-short");
        let file = folder.ledger();
        fs::write(&file, b"short")?;
        CHANGE.set(Some(change));
        let failed = open(&file, &plain, false).is_err();
        assert_eq!((failed, file.metadata()?.len()), (true, 5));
        let (source, saved) = if change == Change::EditSource { (b"shoru", b"short") } else { (b"short", b"shoru") };
        assert_eq!(fs::read(&file)?, source);
        make(&process(&folder), r"\Vendor", 0);
        let pid = std::process::id();
        assert_eq!(fs::read(file.with_extension(format!("{pid}.broken")))?, saved);
        assert_eq!(fs::read(file.with_extension(format!("{pid}.1.broken")))?, source);
    }
    Ok(())
}

/// 大于整份比较的上限，改的是末尾不足一块的那一段。重试后核对整份。
#[test]
fn large_copy_preserves_final_fragment() -> io::Result<()> {
    let folder = Folder::new("edit-large");
    let file = folder.ledger();
    let original = vec![7; (Contents::LIMIT + HEAD + 3) as usize];
    fs::write(&file, &original)?;
    CHANGE.set(Some(Change::LateEditCopy));
    assert!(open(&file, &plain, false).is_err());
    assert!(fs::read(&file)? == original);
    make(&process(&folder), r"\Vendor", 0);
    let pid = std::process::id();
    let copy = fs::read(file.with_extension(format!("{pid}.broken")))?;
    assert_eq!(copy.last(), Some(&6));
    assert!(fs::read(file.with_extension(format!("{pid}.1.broken")))? == original);
    Ok(())
}

/// 副本的末字节有变，原地收短账尾也要停下。
#[test]
fn torn_tail_needs_all_bytes() -> io::Result<()> {
    for change in [Change::EditCopy, Change::EditSource] {
        let folder = Folder::new("edit-tail");
        let file = folder.ledger();
        let r = process(&folder);
        make(&r, r"\Vendor", 0);
        set(&r, r"\Vendor", "v", b"good");
        set(&r, r"\Vendor", "v", b"torn");
        drop(r);
        let mut bytes = fs::read(&file)?;
        bytes[(HEAD + book(&folder).end() - 1) as usize] ^= 1;
        fs::write(&file, &bytes)?;
        CHANGE.set(Some(change));
        assert!(open(&file, &plain, false).is_err());
        if change == Change::EditSource {
            *bytes.last_mut().unwrap() ^= 1;
        }
        assert!(fs::read(&file)? == bytes);
        assert_eq!(value(&process(&folder), r"\Vendor", "v"), Ok(b"good".to_vec()));
    }
    Ok(())
}

#[test]
#[ignore = "手动量独占开账压短的代价"]
fn cost_of_compaction() -> io::Result<()> {
    let folder = Folder::new("rewrite-cost");
    for size in [3, 256 * 1024] {
        seed(&folder, &vec![1; size]);
        let file = folder.ledger();
        let original = fs::read(&file)?;
        let mut times = Vec::new();
        for _ in 0..21 {
            fs::write(&file, &original)?;
            let start = Instant::now();
            let (book, _) = open(&file, &plain, false)?;
            times.push(start.elapsed().as_micros());
            assert!(book.tree()?.is_some());
        }
        times.sort_unstable();
        println!("{size} 字节，独占开账压短中位数 {} 微秒", times[10]);
    }
    Ok(())
}
