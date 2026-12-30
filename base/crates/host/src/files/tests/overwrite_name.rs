// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 NtCreateFile/overwrite_empties、share_read_then_overwrite 和 Swap/open。
//! Apple rename(2)、ftruncate(2)。查完共享才改名，模拟没有经过底座的存盘程序。
use super::*;
use base_nt::file::{Open, Want, DELETE};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy)]
enum Change {
    Missing,
    New,
    ReadOnly,
    Link,
    Folder,
    Same,
    Parent,
}

thread_local! {
    static MOVE: std::cell::Cell<Option<(PathBuf, Change)>> = const { std::cell::Cell::new(None) };
}

/// 本线程在查完共享、准备截短时做一次。原件先移成备份，全部操作只用本题的目录。
pub(in crate::files) fn exchange() -> io::Result<()> {
    let Some((root, change)) = MOVE.take() else { return Ok(()) };
    let (doc, old) = (root.join("doc"), root.join("old"));
    if matches!(change, Change::Parent) {
        let moved = root.with_file_name("moved");
        fs::rename(&root, moved)?;
        fs::create_dir(&root)?;
        return fs::write(doc, "neighbor");
    }
    fs::rename(&doc, &old)?;
    match change {
        Change::Missing => Ok(()),
        Change::New => fs::write(doc, "new"),
        Change::ReadOnly => {
            fs::write(&doc, "protected")?;
            fs::set_permissions(doc, fs::Permissions::from_mode(0o444))
        }
        Change::Link => symlink("other", doc),
        Change::Folder => fs::create_dir(doc),
        Change::Same => fs::hard_link(old, doc),
        Change::Parent => Ok(()),
    }
}

fn how(delete: bool) -> Open {
    let access = FILE_WRITE_DATA | if delete { DELETE } else { 0 };
    Open { access, keeps_position: true, want: Want::File, share: 0, mode: 0x20 }
}

fn exercise(change: Change, relative: bool, fenced: bool, via: bool, delete: bool, remove: bool) -> io::Result<bool> {
    let root = empty_folder("overwrite-backup");
    let [doc, old, other] = ["doc", "old", "other"].map(|n| root.join(n));
    fs::write(&doc, "original")?;
    fs::write(&other, "other")?;
    symlink("doc", root.join("via"))?;
    let id = identity(&doc)?.0;
    let drives = Drives::default();
    if fenced {
        drives.give(root.clone(), root.join("none"));
    } else {
        drives.set(b'C', root.clone());
    }
    let path = base_nt::dos::FilePath {
        drive: b'C',
        parts: vec![matching(if via { "via" } else { "doc" })],
        must_be_folder: false,
    };
    let below = Below {
        root: Arc::new(wrap(fs::File::open(&root)?.into(), true)?),
        parts: path.parts.clone(),
        must_be_folder: false,
    };
    let asked = if relative { Asked::from(&below) } else { Asked::from(&path) };
    let attempt = || {
        let found = find_to_open(&drives, asked, how(delete), false)?;
        let name = OpenName { drives: &drives, asked, itself: false };
        open_existing_with(&found, how(delete), true, remove, Some(PLAIN), Some(name)).map(|f| f.is_some())
    };
    MOVE.set(Some((root.clone(), change)));
    let result = attempt();
    assert!(MOVE.take().is_none());

    let backup = fs::read_to_string(&old).ok();
    let kept = result == Ok(false) && backup.as_deref() == Some("original");
    if !kept {
        eprintln!("换稿 {change:?} 相对={relative} 环境盘={fenced} 经链接={via} 删除权={delete} 关时删={remove} 答={result:?} 备份={backup:?}");
    } else {
        assert_eq!(identity(&old)?, (id, 1));
        assert!(!shares().contains_key(&id));
        match change {
            Change::New => {
                assert_eq!(fs::read(&doc)?, b"new");
                assert_eq!(attempt(), Ok(true));
                assert_eq!(doc.try_exists()?, !remove);
                if !remove {
                    assert!(fs::read(&doc)?.is_empty());
                }
            }
            Change::ReadOnly => {
                assert_eq!(attempt(), Err(if remove { Status::CANNOT_DELETE } else { Status::ACCESS_DENIED }));
                assert_eq!(fs::read(&doc)?, b"protected");
            }
            Change::Link => assert_eq!(fs::read_link(&doc)?, PathBuf::from("other")),
            Change::Folder => assert!(doc.is_dir()),
            Change::Missing => assert!(!doc.try_exists()?),
            _ => {}
        }
        assert_eq!(fs::read(&old)?, b"original");
    }
    assert_eq!(fs::read(&other)?, b"other");
    drop(below);
    fs::remove_dir_all(root)?;
    Ok(kept)
}

#[test]
fn moved_to_backup() -> io::Result<()> {
    let mut wrong = 0;
    let mut count = 0;
    for change in [Change::Missing, Change::New, Change::ReadOnly, Change::Link, Change::Folder] {
        for relative in [false, true] {
            for fenced in [false, true] {
                for via in [false, true] {
                    for (delete, remove) in [(false, false), (true, false), (true, true)] {
                        count += 1;
                        if !exercise(change, relative, fenced, via, delete, remove)? {
                            wrong += 1;
                        }
                    }
                }
            }
        }
    }
    eprintln!("移成备份 {count} 组，错 {wrong} 组");
    assert_eq!(wrong, 0);
    Ok(())
}

/// 同一个文件的硬链接仍能清空。RootDirectory 改了名也跟着原目录。
#[test]
fn same_file_or_directory_handle() -> io::Result<()> {
    for change in [Change::Same, Change::Parent] {
        for delete in [false, true] {
            let root = empty_folder("overwrite-same");
            let dir = root.join("dir");
            fs::create_dir(&dir)?;
            let doc = dir.join("doc");
            fs::write(&doc, "original")?;
            let id = identity(&doc)?.0;
            let mut found = Found::at(doc.clone(), false, true)?;
            found.within = Some(Within::Own(Arc::new(fs::File::open(&dir)?.into())));
            MOVE.set(Some((dir.clone(), change)));
            assert_eq!(open_existing(&found, how(delete), true, false).map(|f| f.is_some()), Ok(true));
            assert!(MOVE.take().is_none());
            let kept = if matches!(change, Change::Parent) {
                assert_eq!(fs::read(&doc)?, b"neighbor");
                root.join("moved/doc")
            } else {
                assert_eq!(identity(&doc)?, (id, 2));
                dir.join("old")
            };
            assert_eq!(identity(&kept)?.0, id);
            assert!(fs::read(kept)?.is_empty());
            fs::remove_dir_all(root)?;
        }
    }
    Ok(())
}

/// 整路径的父目录在共享检查后换掉。底座为 DELETE 自己临时开的目录不能把整路径变成了 RootDirectory。
#[test]
fn whole_path_moved_to_backup() -> io::Result<()> {
    let mut wrong = Vec::new();
    for fenced in [true, false] {
        for (delete, remove) in [(false, false), (true, false), (true, true)] {
            let root = empty_folder("overwrite-whole");
            let dir = root.join("dir");
            fs::create_dir(&dir)?;
            let doc = dir.join("doc");
            fs::write(&doc, "original")?;
            let id = identity(&doc)?;
            let found = Found::at(doc.clone(), false, fenced)?;
            MOVE.set(Some((dir, Change::Parent)));
            let result = open_existing(&found, how(delete), true, remove).map(|f| f.is_some());
            assert!(MOVE.take().is_none());
            let old = root.join("moved/doc");
            let backup = fs::read_to_string(&old).ok();
            if result != Ok(false) || backup.as_deref() != Some("original") || identity(&old).ok() != Some(id) {
                wrong.push((fenced, delete, remove, result, backup));
            }
            assert_eq!(fs::read(&doc)?, b"neighbor");
            fs::remove_dir_all(root)?;
        }
    }
    eprintln!("整路径上层换位 6 组，错 {} 组 {wrong:?}", wrong.len());
    assert!(wrong.is_empty());
    Ok(())
}

/// NtCreateFile/share_read_then_overwrite。重查时刚换入的目标被独占，不能沿用换稿前的共享检查。
#[test]
fn retry_checks_sharing() -> io::Result<()> {
    let root = empty_folder("overwrite-share");
    let [doc, old, other] = ["doc", "old", "other"].map(|n| root.join(n));
    fs::write(&doc, "original")?;
    fs::write(&other, "protected")?;
    let lookup = || Found::at(doc.clone(), false, true).map_err(mac_error);
    let held = open_existing(
        &Found::at(other.clone(), false, true)?,
        Open { access: FILE_READ_DATA, ..how(false) },
        false,
        false,
    )
    .map_err(|s| io::Error::other(format!("{s:?}")))?
    .ok_or(io::ErrorKind::NotFound)?;
    MOVE.set(Some((root.clone(), Change::Link)));
    let mut tries = 0;
    let result = until_settled(|| {
        tries += 1;
        open_existing(&lookup()?, how(false), true, false)
    });
    assert_eq!(result.err(), Some(Status::SHARING_VIOLATION));
    assert_eq!(tries, 2);
    drop(held);
    assert_eq!(fs::read(&old)?, b"original");
    assert_eq!(fs::read(&doc)?, b"protected");
    assert_eq!(
        open_existing(&Found::at(doc.clone(), false, true)?, how(false), true, false).map(|f| f.is_some()),
        Ok(true)
    );
    assert!(fs::read(other)?.is_empty());
    assert_eq!(fs::read(old)?, b"original");
    fs::remove_dir_all(root)
}

/// 盖写要先等长度的锁（同一个文件正有一次大的写）。等的工夫原件给人改名成了备份、换上了新稿：
/// 复核得在等到以后做，不然清空的是备份
#[test]
fn moved_to_backup_while_waiting() -> io::Result<()> {
    let root = empty_folder("overwrite-waiting");
    let (doc, old) = (root.join("doc"), root.join("old"));
    fs::write(&doc, "original")?;
    let id = identity(&doc)?.0;
    let writing = crate::shared::lock_write(id)?;
    let result = std::thread::scope(|scope| {
        let opening = scope.spawn(|| {
            let found = Found::at(doc.clone(), true, true)?;
            Ok::<_, io::Error>(
                open_existing_with(&found, how(false), true, false, Some(PLAIN), None).map(|file| file.is_some()),
            )
        });
        std::thread::sleep(std::time::Duration::from_millis(200));
        fs::rename(&doc, &old)?;
        fs::write(&doc, "new")?;
        drop(writing);
        opening.join().map_err(|_| io::Error::other("打开的那条线程崩了"))?
    })?;
    assert_eq!(fs::read_to_string(&old)?, "original");
    assert_eq!(fs::read_to_string(&doc)?, "new");
    assert_eq!(result, Ok(false), "从头再找");
    fs::remove_dir_all(root)
}
