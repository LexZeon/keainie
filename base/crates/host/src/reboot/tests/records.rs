// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 reboot.c「改名，准盖掉」、ADR 0321 第 3、4 条。临时 C 盘里放两稿，
//! 拿 Apple link(2)、rename(2) 在续装的停点给账本添名字或换件。恢复原状后还要能接手。
use super::*;
use std::fs;

const LISTING: &str = r"\??\C:\temp|!\??\C:\doc||";
const BOTH: &[(&str, &str)] = &[("temp", "新版"), ("doc", "原稿")];

#[test]
fn linked_table_does_not_append_local_paths() -> io::Result<()> {
    let folder = Folder::new("linked-table");
    let drives = folder.drives();
    put(&folder.c(), BOTH);
    let table = folder.0.join(DRIVES);
    let copy = folder.0.join("文稿");
    fs::write(&copy, "正文\n")?;
    fs::hard_link(&copy, &table)?;
    folder.reopen(|registry, _| {
        let process = Mutex::default();
        let write = || register(&process, registry, &folder, &drives, LISTING);
        let result = write();
        let text = fs::read_to_string(&copy)?;
        assert_eq!(
            (result, text.lines().count(), text.contains("drive_c")),
            (Err(Status::REGISTRY_IO_FAILED), 1, false)
        );
        assert_eq!(text, "正文\n");
        assert!(listed(registry).is_none());
        fs::remove_file(&table)?;
        assert_eq!(write(), Ok(()));
        assert!(registry.flush());
        Ok(())
    })?;
    assert!(folder.resume(&drives, true)?);
    assert_eq!(tree(&folder.c()), expected(&[("doc", "新版")]));
    assert_eq!(fs::read_to_string(copy)?, "正文\n");
    folder.check_finished()
}

#[test]
fn linked_book_does_not_change_saved_copy() -> io::Result<()> {
    let folder = Folder::new("linked-progress");
    let drives = folder.drives();
    put(&folder.c(), BOTH);
    folder.register(&drives, LISTING)?;
    folder.interrupt(&drives, At::Taken)?;
    let book = folder.0.join(BOOK);
    let copy = folder.0.join("留底");
    fs::hard_link(&book, &copy)?;
    let before = fs::read(&copy)?;
    let result = folder.resume(&drives, false);
    assert_eq!((result.is_err(), fs::read(&copy)?.len(), tree(&folder.c())), (true, before.len(), expected(BOTH)));
    assert_eq!(fs::read(&book)?, before);
    fs::remove_file(copy)?;
    assert!(folder.resume(&drives, false)?);
    assert_eq!(tree(&folder.c()), expected(&[("doc", "新版")]));
    folder.check_finished()
}

fn exchanged(name: &str, cut: At) -> io::Result<()> {
    let folder = Folder::new("exchanged-record");
    let drives = folder.drives();
    put(&folder.c(), BOTH);
    folder.register(&drives, LISTING)?;
    let original = folder.0.join(name);
    let saved = folder.0.join("原本");
    let result = folder.reopen(|registry, _| {
        settle_until(registry, &drives, &folder.0, true, &mut |at| {
            if at == cut {
                fs::rename(&original, &saved)?;
                fs::write(&original, "同名新稿")?;
            }
            Ok(())
        })
    });
    let done = matches!(cut, At::Moved(_) | At::Finished);
    let after = expected(&[("doc", "新版")]);
    let now = if done { after.clone() } else { expected(BOTH) };
    assert_eq!(
        (result.is_err(), fs::read_to_string(&original).ok(), tree(&folder.c())),
        (true, Some("同名新稿".into()), now),
        "{name} {cut:?}"
    );
    assert_eq!(folder.pending()?, (cut == At::Copied).then(|| list_of(LISTING)));
    fs::rename(&original, folder.0.join("新稿"))?;
    fs::rename(saved, original)?;
    assert_eq!(folder.resume(&drives, true)?, !done);
    assert_eq!(tree(&folder.c()), after);
    folder.check_finished()
}

#[test]
fn exchanged_book_stops_before_writing() -> io::Result<()> {
    for at in [At::Taken, At::Copied, At::Noted(0), At::Moved(0), At::Finished] {
        exchanged(BOOK, at)?;
    }
    Ok(())
}

#[test]
fn exchanged_table_stops_before_cleanup() -> io::Result<()> {
    for at in [At::Finished, At::Copied, At::Taken, At::Noted(0), At::Moved(0)] {
        exchanged(DRIVES, at)?;
    }
    Ok(())
}

/// ADR 0321 第 4 条：登记第二次时盘符和目录都没变，也要确认第一次用的表还在。
#[test]
fn second_registration_requires_the_original_table() -> io::Result<()> {
    let folder = Folder::new("second-table");
    let (drives, registry, process) = (folder.drives(), registry(), Mutex::default());
    put(&folder.c(), BOTH);
    let table = folder.0.join(DRIVES);
    let saved = folder.0.join("原表");
    let first = r"\??\C:\absent|||";
    let second = r"\??\C:\absent||\??\C:\temp|!\??\C:\doc||";
    let ask = |text| register(&process, &registry, &folder, &drives, text);
    assert_eq!(ask(first), Ok(()));
    fs::rename(&table, &saved)?;
    assert_eq!(ask(second), Err(Status::REGISTRY_IO_FAILED));
    assert!(!table.try_exists()?);
    fs::copy(&saved, &table)?;
    assert_eq!(ask(second), Err(Status::REGISTRY_IO_FAILED));
    assert_eq!(fs::read(&table)?, fs::read(&saved)?);
    assert_eq!(listed(&registry).map(|(_, data)| data), Some(list_of(first)));
    fs::remove_file(&table)?;
    fs::rename(&saved, &table)?;
    // 原表读过以后才多了一个硬链接，不能复用上次认过的 C 盘。
    fs::hard_link(&table, &saved)?;
    assert_eq!(ask(second), Err(Status::REGISTRY_IO_FAILED));
    assert_eq!(listed(&registry).map(|(_, data)| data), Some(list_of(first)));
    fs::remove_file(saved)?;
    assert_eq!(ask(second), Ok(()));
    assert!(settle(&registry, &drives, &folder.0, true));
    assert_eq!(tree(&folder.c()), expected(&[("doc", "新版")]));
    Ok(())
}

/// Apple open(2)、rename(2)：看过表以后才换进来的同名文件，不能写入，重开也不能当作废表删。
#[test]
fn table_exchanged_between_read_and_append() -> io::Result<()> {
    let folder = Folder::new("append-exchange");
    let table = folder.0.join(DRIVES);
    let saved = folder.0.join("原表");
    fs::write(&table, MARK)?;
    let mut record = Record::read(&table)?.ok_or(io::ErrorKind::NotFound)?;
    fs::rename(&table, &saved)?;
    fs::write(&table, "正文\n")?;
    assert!(record.add(b"C\n").is_err());
    assert_eq!(fs::read(&saved)?, MARK);
    assert!(!folder.resume(&folder.drives(), true)?);
    let registry = registry();
    assert_eq!(
        register(&Mutex::default(), &registry, &folder, &folder.drives(), LISTING),
        Err(Status::REGISTRY_IO_FAILED)
    );
    assert!(listed(&registry).is_none());
    assert_eq!(fs::read_to_string(table)?, "正文\n");
    Ok(())
}

/// Apple renameatx_np(2)：抄单前一刻来了另一份同名文件，保留原件，收回自己写的草稿。
#[test]
fn publishing_never_overwrites_another_book() -> io::Result<()> {
    let folder = Folder::new("occupied-book");
    let path = folder.0.join(BOOK);
    fs::write(&path, "原件")?;
    assert!(begin(&path, reboot::begin(&list_of(LISTING))).is_err_and(|e| e.kind() == io::ErrorKind::AlreadyExists));
    assert_eq!(fs::read_to_string(&path)?, "原件");
    assert!(!path.with_extension("new").try_exists()?);
    Ok(())
}

// ADR 0321 第 3 条、Apple open(2)。草稿名也可能已被占用，不知道归属时不能清掉重建。
#[test]
fn review_occupied_draft() -> io::Result<()> {
    let folder = Folder::new("occupied-draft");
    let path = folder.0.join(BOOK);
    let draft = path.with_extension("new");
    fs::write(&draft, "用户原件")?;
    fs::write(folder.0.join("reboot.new.2"), "另一份")?;
    let bytes = reboot::begin(&list_of(LISTING));
    let book = begin(&path, bytes.clone())?;
    assert_eq!(fs::read(&path)?, bytes);
    assert_eq!(fs::read_to_string(&draft).ok().as_deref(), Some("用户原件"));
    assert_eq!(fs::read_to_string(folder.0.join("reboot.new.2"))?, "另一份");
    assert!(!folder.0.join("reboot.new.3").try_exists()?);
    book.remove()
}

// ADR 0370、0376。只有首行像版本号，后面却不是盘根。不能往里追加本机路径，也不能当旧表删。
#[test]
fn review_drive_table_body() -> io::Result<()> {
    for tag in [PREVIOUS, MIXED, MARK] {
        let folder = Folder::new("foreign-body");
        let path = folder.0.join(DRIVES);
        let text = [tag, "正文\n".as_bytes()].concat();
        fs::write(&path, &text)?;
        let accepted = Record::table(path.clone(), None).is_ok();
        let _ = folder.resume(&folder.drives(), true)?;
        let kept = fs::read(&path).is_ok_and(|data| data == text);
        assert_eq!([accepted, kept], [false, true]);
    }
    Ok(())
}

// ADR 0370、0376。第二盘的身份行只写到一半，第一盘仍有完整记录。
// 重开时按盘核对，不能因为加了正文检查而让第一盘也失效。
#[test]
fn review_drive_table_cut() -> io::Result<()> {
    use std::io::Write;
    let folder = Folder::new("torn-body");
    let drives = folder.drives();
    put(&folder.c(), BOTH);
    folder.register(&drives, LISTING)?;
    let path = folder.0.join(DRIVES);
    File::options().append(true).open(&path)?.write_all(b"Y 123:4")?;
    assert!(folder.resume(&drives, true)?);
    assert_eq!(tree(&folder.c()), expected(&[("doc", "新版")]));
    folder.check_finished()
}
