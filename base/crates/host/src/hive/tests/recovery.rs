// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 1、6 条，regshare.c 的 child_reads、died。按 Apple ftruncate(2)
//! 在写完的账后留一段零，改开机号，再核对收下的账、接入时还占着的空间和续写。

use super::*;

const KEY: &str = r"\Vendor";

fn prepared(folder: &Folder, extra: u64) -> io::Result<u64> {
    let r = process(folder);
    make(&r, KEY, 0);
    set(&r, KEY, "v", b"one");
    let log = book(folder);
    let end = log.end();
    log.file.set_len(HEAD + end + extra)?;
    Ok(end)
}

#[test]
fn zeros_after_last_entry() -> io::Result<()> {
    let folder = Folder::new("recovery-zeros");
    let end = prepared(&folder, 128 * STEP)?;
    book(&folder).head.word(BOOT).store(0, Ordering::Release);
    let (log, alone) = open(&folder.ledger(), &plain, false)?;
    assert_eq!(alone, Some(end));
    let room = log.checked_tail.capacity();
    let r = plain();
    connect(&r, log, alone, || false, |_, _| ())?;
    assert_eq!(value(&r, KEY, "v").unwrap(), b"one");
    set(&r, KEY, "v", b"two");
    drop(r);
    assert_eq!(value(&process(&folder), KEY, "v").unwrap(), b"two");
    assert_eq!(left_aside(&folder), 0);
    assert!(room <= STEP as usize, "尾账 {end} 字节，保留 {room} 字节");
    Ok(())
}

#[test]
#[ignore = "手动量开账和接入前保留的尾账容量"]
fn cost() -> io::Result<()> {
    for (boot, extra) in [(false, STEP), (true, STEP), (true, 512 * STEP)] {
        let folder = Folder::new("recovery-cost");
        let end = prepared(&folder, extra)?;
        let mut times = Vec::new();
        let mut room = 0;
        for _ in 0..11 {
            if boot {
                book(&folder).head.word(BOOT).store(0, Ordering::Release);
            }
            let start = Instant::now();
            let (log, alone) = open(&folder.ledger(), &plain, false)?;
            times.push(start.elapsed().as_nanos());
            assert_eq!(alone, Some(end));
            room = log.checked_tail.capacity();
            let r = plain();
            connect(&r, log, alone, || false, |_, _| ())?;
            assert_eq!(value(&r, KEY, "v").unwrap(), b"one");
        }
        times.sort_unstable();
        println!("换开机 {boot}，预留 {extra} 字节，开账 {} 纳秒，尾账容量 {room} 字节", times[5]);
    }
    Ok(())
}

// ADR 0369、0394：用整段拆账的结果作对照。让长度、校验、第一条末尾和第二条
// 分别落在下一块。描述符坏了或少一字节，整笔建键都不能留下。
#[test]
fn split_creation() -> io::Result<()> {
    let folder = Folder::new("recovery-pair");
    let owner = process(&folder);
    let parent = make(&owner, KEY, 0).0;
    let log = book(&folder);
    let start = log.end();
    owner
        .create_secured(
            Some(&parent),
            &wide("Child"),
            &vec![97; 32768],
            0,
            REG_OPTION_VOLATILE,
            Some(Default::default()),
        )
        .unwrap();
    let pair = log.bytes(start, log.end())?;
    let first = ledger::length(&pair).unwrap();
    assert!(first > STEP as usize && first < pair.len());
    drop(owner);
    let mut prefix = Vec::new();
    let padding = |len, out: &mut Vec<u8>| {
        ledger::Entry {
            path: wide(r"Machine\Software\Vendor"),
            time: 1,
            what: ledger::What::Set { name: wide("pad"), kind: 3, data: vec![7; len] },
        }
        .write(out)
    };
    padding(0, &mut prefix);
    let overhead = prefix.len();
    for crossing in [0, 1, 2, 3, 4, 7, 8, first - 1, first, first + 1, first + 7, pair.len() - 1] {
        let before = (2 * STEP as usize) - crossing;
        let mut all = Vec::new();
        padding(before - overhead, &mut all);
        assert_eq!(all.len(), before);
        all.extend_from_slice(&pair);
        for damage in 0..3 {
            match damage {
                1 => *all.last_mut().unwrap() ^= 1,
                2 => {
                    all.pop();
                }
                _ => {}
            }
            log.file.write_all_at(&all, HEAD)?;
            let end = all.len() as u64;
            let used = ledger::split(&all, |_| {});
            assert_eq!(used, if damage == 0 { all.len() } else { before });
            let mut tail = Tail::default();
            assert_eq!(tail.read(&log, 0, end, Scan::Recover)?, used as u64);
            assert!(tail.bytes == all[..used]);
            assert_eq!(tail.volatile, damage == 0);
            assert_eq!(log.valid_tail(0, end, Scan::Shared)?.is_some(), damage == 0);
        }
    }
    Ok(())
}

// ADR 0318 第 6 条、0391：树位置丢了就沿整笔找到最后一棵。断处之后即使有校验
// 完整的删值也不接。复核接入时还得认出这棵树里的改动。
#[test]
fn last_tree_and_gap() -> io::Result<()> {
    let folder = Folder::new("recovery-gap");
    two_trees(&folder);
    let log = book(&folder);
    let (start, end) = log.tree_range()?.unwrap();
    let mut writer = ledger::Entry {
        path: wide(r"Machine\Software\Vendor"),
        time: 2,
        what: ledger::What::Set { name: wide("old"), kind: 3, data: b"two".to_vec() },
    };
    let mut bytes = Vec::new();
    writer.write(&mut bytes);
    let after = end + bytes.len() as u64;
    bytes.extend_from_slice(&[0; 4]);
    writer.what = ledger::What::Unset(wide("old"));
    writer.write(&mut bytes);
    log.file.write_all_at(&bytes, HEAD + end)?;
    log.file.set_len(HEAD + after + 8 * STEP)?;
    log.head.word(TREE).store(0, Ordering::Release);
    log.head.word(END).store(after, Ordering::Release);
    log.head.word(BOOT).store(0, Ordering::Release);
    let (opened, alone) = open(&folder.ledger(), &plain, false)?;
    assert_eq!((alone, opened.tree_range()?), (Some(after), Some((start, end))));
    assert_eq!(opened.checked_tail.len(), (after - end) as usize);
    assert!(opened.checked_tail.capacity() <= 2 * STEP as usize);
    let saved = log.bytes(start, end)?;
    log.file.write_all_at(&[saved[33] ^ 1], HEAD + start + 33)?;
    assert!(connect(&plain(), opened, alone, || false, |_, _| ()).is_err());
    log.file.write_all_at(&saved, HEAD + start)?;
    let r = process(&folder);
    assert_eq!(value(&r, KEY, "old").unwrap(), b"two");
    assert!(value(&r, KEY, "next").unwrap() == vec![7; LONG as usize]);
    Ok(())
}

// Apple pread(2)、ADR 0391：读取出错和校验不合分开。前一块的记录完整也不能
// 把短读当成断账，压掉读不到的部分。
#[test]
fn short_read_after_full_block() -> io::Result<()> {
    let folder = Folder::new("recovery-short");
    let r = process(&folder);
    make(&r, KEY, 0);
    set(&r, KEY, "v", &vec![3; STEP as usize + 5]);
    let log = book(&folder);
    let end = log.end();
    let original = log.bytes(0, end)?;
    log.file.set_len(HEAD + STEP)?;
    let error = Tail::default().read(&log, 0, end, Scan::Recover).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    assert_eq!(log.end(), end);
    log.file.write_all_at(&original, HEAD)?;
    assert!(log.valid_tail(0, end, Scan::Shared)?.is_some());
    Ok(())
}

// ADR 0318 第 6 条和 Apple pread(2)：让第一块后面无可读字节。读过第一块还
// 继续往后要就会报短读。零长度、校验错、长度越界分别试，接入只认完整的已公布段。
#[test]
fn stop_before_unreadable_block() -> io::Result<()> {
    let folder = Folder::new("recovery-stop");
    let end = prepared(&folder, STEP)?;
    let log = book(&folder);
    log.file.set_len(HEAD + STEP)?;
    for length in [0u32, 32, u32::MAX] {
        log.file.write_all_at(&length.to_le_bytes(), HEAD + end)?;
        let mut tail = Tail::default();
        let limit = STEP * 2;
        assert_eq!(tail.read(&log, 0, limit, Scan::Recover)?, end);
        assert!(tail.bytes == log.bytes(0, end)?);
        assert!(log.valid_tail(0, limit, Scan::Shared)?.is_none());
        assert_eq!(log.replay_tail(0, limit).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
    Ok(())
}
