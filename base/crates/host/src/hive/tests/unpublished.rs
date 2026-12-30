// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 1、6 条和 Server 2025 regshare 的 child_reads、gone、rename、died。
//! 第一回独占开账时认定尚未公布的删除，不能在没有任何新写入的下一回开机又生效。

use super::*;
use std::fs;

const KEY: &str = r"\Vendor";

#[derive(Debug, Clone, Copy)]
enum Last {
    Delete,
    Rename,
    RemoveValue,
    Overwrite,
    Create,
}

fn prepare(folder: &Folder, last: Last, tree: bool) -> (Vec<u8>, u64) {
    let mut r = process(folder);
    make(&r, KEY, 0);
    set(&r, KEY, "v", b"keep");
    if tree {
        make(&r, r"\Now", REG_OPTION_VOLATILE);
        drop(r);
        r = process(folder);
    }
    let log = book(folder);
    assert_eq!(log.tree_range().unwrap().is_some(), tree);
    let end = log.end();
    let key = r.open(None, &path(KEY), 0).unwrap();
    match last {
        Last::Delete => r.delete(&key).unwrap(),
        Last::Rename => r.rename(&key, &wide("Renamed")).unwrap(),
        Last::RemoveValue => r.delete_value(&key, &wide("v")).unwrap(),
        Last::Overwrite => set(&r, KEY, "v", b"lost"),
        Last::Create => {
            r.create_secured(Some(&key), &wide("Child"), &vec![97; 32768], 0, 0, Some(Default::default())).unwrap();
        }
    }
    assert!(log.end() > end);
    drop((r, key));
    // 模拟写全整笔却没来得及公布账尾。只回拨本题私有文件中的 END。
    log.head.word(END).store(end, Ordering::Release);
    (fs::read(folder.ledger()).unwrap(), end)
}

fn retained(r: &Registry) {
    assert_eq!(value(r, KEY, "v"), Ok(b"keep".to_vec()));
    assert!(r.open(None, &path(r"\Renamed"), 0).is_err());
    assert!(r.open(None, &path(r"\Vendor\Child"), 0).is_err());
}

fn reopen(last: Last) -> io::Result<()> {
    for tree in [false, true] {
        let folder = Folder::new(&format!("unpublished-{last:?}-{tree}"));
        let (bytes, end) = prepare(&folder, last, tree);
        retained(&process(&folder));
        let fixed = fs::read(folder.ledger())?;
        let r = after_power_loss(&folder, &fixed, |_| {});
        retained(&r);
        assert_eq!(book(&folder).end(), end);
        assert_kept(&folder, &bytes);
        set(&r, KEY, "next", b"ok");
        drop(r);
        let again = after_power_loss(&folder, &fs::read(folder.ledger())?, |_| {});
        retained(&again);
        assert_eq!(value(&again, KEY, "next"), Ok(b"ok".to_vec()));
        assert_kept(&folder, &bytes);
    }
    Ok(())
}

#[test]
fn delete() -> io::Result<()> {
    reopen(Last::Delete)
}

#[test]
fn rename() -> io::Result<()> {
    reopen(Last::Rename)
}

#[test]
fn remove_value() -> io::Result<()> {
    reopen(Last::RemoveValue)
}

#[test]
fn overwrite() -> io::Result<()> {
    reopen(Last::Overwrite)
}

#[test]
fn secured_child() -> io::Result<()> {
    reopen(Last::Create)
}

#[test]
#[ignore = "手动量核对账尾和留底的代价"]
fn cost() -> io::Result<()> {
    let folder = Folder::new("unpublished-cost");
    let (bytes, end) = prepare(&folder, Last::Delete, false);
    for pending in [false, true] {
        let mut original = bytes.clone();
        if !pending {
            original[(HEAD + end) as usize..].fill(0);
        }
        let mut times = Vec::new();
        for _ in 0..15 {
            fs::write(folder.ledger(), &original)?;
            let start = Instant::now();
            let r = process(&folder);
            times.push(start.elapsed().as_nanos());
            retained(&r);
            drop(r);
            for entry in fs::read_dir(&folder.0)? {
                let file = entry?.path();
                if file.extension().is_some_and(|ext| ext == "broken") {
                    fs::remove_file(file)?;
                }
            }
        }
        times.sort_unstable();
        println!("{} 字节，未公布删除 {pending}，独占重开 {} 纳秒", bytes.len(), times[7]);
    }
    Ok(())
}

// ADR 0318 第 6 条：若中途没有同次开机的独占者，完整记录可能比首页先落盘。
#[test]
fn first_open_after_power_loss() -> io::Result<()> {
    for tree in [false, true] {
        let folder = Folder::new("unpublished-power");
        let (bytes, end) = prepare(&folder, Last::Delete, tree);
        let r = after_power_loss(&folder, &bytes, |_| {});
        assert_eq!(value(&r, KEY, "v"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert!(book(&folder).end() > end);
        drop(r);
        assert_eq!(value(&process(&folder), KEY, "v"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(left_aside(&folder), 0);
    }
    Ok(())
}

// ADR 0318 第 1、4 条：共享打开时写方可能还在改本地树。不能把它准备公布的记录抹掉。
#[test]
fn shared_reader_does_not_interrupt_writer() -> io::Result<()> {
    let folder = Folder::new("unpublished-sharing");
    let (bytes, end) = prepare(&folder, Last::Overwrite, true);
    let writer = book(&folder);
    crate::shared::ofd(writer.file.as_raw_fd(), ALIVE, libc::F_RDLCK, true)?;
    let reader = process(&folder);
    retained(&reader);
    assert!(fs::read(folder.ledger())? == bytes);
    let size = ledger::length(&bytes[(HEAD + end) as usize..]).unwrap();
    writer.wrote(end + size as u64);
    reader.fresh();
    assert_eq!(value(&reader, KEY, "v"), Ok(b"lost".to_vec()));
    assert_eq!(left_aside(&folder), 0);
    Ok(())
}

// ADR 0318 第 6 条：账尾只公布到一笔的中间。原件只留一份，修好后在断处停住。
#[test]
fn published_part_of_deletion() -> io::Result<()> {
    let folder = Folder::new("unpublished-part");
    let (mut bytes, end) = prepare(&folder, Last::Delete, false);
    set_word(&mut bytes, END, end + 1);
    fs::write(folder.ledger(), &bytes)?;
    retained(&process(&folder));
    assert_kept(&folder, &bytes);
    let fixed = fs::read(folder.ledger())?;
    let offset = (HEAD + end) as usize;
    assert_eq!(&fixed[offset..offset + 4], &[0; 4]);
    assert!(fixed[offset + 4..] == bytes[offset + 4..]);
    retained(&after_power_loss(&folder, &fixed, |_| {}));
    assert_eq!(book(&folder).end(), end);
    assert_kept(&folder, &bytes);
    Ok(())
}

// ADR 0318 第 6 条、0393：末尾不足四字节、长度放不下、长度还是零，都接不上下一笔。
#[test]
fn unused_room_is_untouched() -> io::Result<()> {
    let folder = Folder::new("unpublished-short");
    let (mut bytes, end) = prepare(&folder, Last::Delete, false);
    bytes.truncate((HEAD + end) as usize);
    for extra in [&[][..], &[1], &[1, 2], &[1, 2, 3], &[0; 4], &[0xff; 4], &[80, 0, 0, 0, 1]] {
        let file = [bytes.as_slice(), extra].concat();
        fs::write(folder.ledger(), &file)?;
        retained(&process(&folder));
        let after = fs::read(folder.ledger())?;
        assert!(file[HEAD as usize..] == after[HEAD as usize..]);
        assert_eq!(left_aside(&folder), 0);
    }
    Ok(())
}

// ADR 0318 第 6 条：不能留底时停在改原件以前。用自己的只读测试目录，恢复后能重试。
#[test]
fn backup_required() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("unpublished-readonly");
    let (bytes, _) = prepare(&folder, Last::Delete, false);
    let mode = fs::metadata(&folder.0)?.permissions();
    fs::set_permissions(&folder.0, fs::Permissions::from_mode(0o500))?;
    let result = open(&folder.ledger(), &plain, false);
    fs::set_permissions(&folder.0, mode)?;
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert!(fs::read(folder.ledger())? == bytes);
    assert_eq!(left_aside(&folder), 0);
    retained(&process(&folder));
    assert_kept(&folder, &bytes);
    Ok(())
}

// ADR 0318 第 6 条、Apple pread(2)：抄完后等长改写原件或副本、换掉副本，都不能继续。
#[test]
fn backup_changed() -> io::Result<()> {
    for change in [Change::EditSource, Change::EditCopy, Change::Copy] {
        let folder = Folder::new("unpublished-swap");
        let (mut original, _) = prepare(&folder, Last::Delete, true);
        CHANGE.set(Some(change));
        assert!(open(&folder.ledger(), &plain, false).is_err());
        assert!(CHANGE.take().is_none());
        if change == Change::EditSource {
            *original.last_mut().unwrap() ^= 1;
        }
        assert!(fs::read(folder.ledger())? == original);
        retained(&process(&folder));
        let copy = folder.ledger().with_extension(format!("{}.1.broken", std::process::id()));
        assert!(fs::read(copy)? == original);
    }
    Ok(())
}
