// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0321、0376：登记、抄单、留底和断后追加。只动各题自己的临时目录。
use super::*;

thread_local! {
    pub(in crate::reboot) static FAIL_FOLDER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// ADR 0321 第 3、8 条，Apple fsync(2)。第一次写出、第二次重用已有记录时
/// 各让目录落盘失败一次。两次都必须保留登记项，下一次才能撤单。
fn pending_until_synced(legacy: bool) -> io::Result<()> {
    let folder = Folder::new(if legacy { "sync-old" } else { "sync-book" });
    let (drives, registry) = (folder.drives(), registry());
    let list = r"\??\C:\doc|||";
    put(&folder.c(), &[("doc", "原稿")]);
    if legacy {
        ask_as_before(&registry, list);
    } else {
        ask(&registry, &folder, &drives, list);
    }
    let resume = || settle_until(&registry, &drives, &folder.0, true, &mut |_| Ok(()));
    for _ in 0..2 {
        FAIL_FOLDER.set(true);
        let result = resume();
        assert!(!FAIL_FOLDER.take());
        assert_eq!(listed(&registry).map(|(_, data)| data), Some(list_of(list)));
        assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(libc::EIO));
        assert_eq!(tree(&folder.c()), expected(&[("doc", "原稿")]));
    }
    assert_eq!(resume()?, !legacy);
    assert!(listed(&registry).is_none());
    assert_eq!(folder.c().join("doc").try_exists()?, legacy);
    assert_eq!(folder.0.join(ASIDE).try_exists()?, legacy);
    assert!(!folder.0.join("reboot.old.2").try_exists()?);
    Ok(())
}

#[test]
fn pending_until_synced_book() -> io::Result<()> {
    pending_until_synced(false)
}

#[test]
fn pending_until_synced_aside() -> io::Result<()> {
    pending_until_synced(true)
}

/// ADR 0321、0376：盘符表丢了整行，后来登记的同盘另一件不能替旧单补认盘根。
fn missing_rows(cut: Option<At>, lost_table: bool) -> io::Result<()> {
    let folder = Folder::new(&format!("missing-rows-{cut:?}-{lost_table}"));
    let drives = folder.drives();
    let (one, two) = (folder.0.join("甲"), folder.0.join("乙"));
    put(&one, &[("doc", "旧稿")]);
    let keep = [("doc", "新稿"), ("other", "邻件")];
    put(&two, &keep);
    drives.set(b'Y', one.clone());
    folder.register(&drives, r"\??\Y:\doc|||")?;
    if let Some(at) = cut {
        folder.interrupt(&drives, at)?;
    }
    let table = folder.0.join(DRIVES);
    if lost_table {
        std::fs::remove_file(table)?;
    } else {
        std::fs::write(table, MARK)?;
    }
    drives.set(b'Y', two.clone());
    let next = if cut.is_some() { r"\??\Y:\other|||" } else { r"\??\Y:\doc||\??\Y:\other|||" };
    folder.register(&drives, next)?;
    folder.resume(&drives, true)?;
    assert_eq!(tree(&two), expected(&keep));
    assert_eq!(tree(&one), expected(&[("doc", "旧稿")]));
    assert!(folder.0.join(ASIDE).try_exists()?);
    assert_eq!(folder.0.join("reboot.old.todo").try_exists()?, cut.is_some());
    folder.check_finished()
}

#[test]
fn missing_rows_in_pending_list() -> io::Result<()> {
    missing_rows(None, false)
}

#[test]
fn missing_rows_after_taken() -> io::Result<()> {
    missing_rows(Some(At::Taken), false)
}

#[test]
fn missing_rows_after_table_loss() -> io::Result<()> {
    missing_rows(Some(At::Taken), true)
}

/// ADR 0370、0376：同一个进程再登记时，原表即使还是同一份、同样长也不能丢了旧盘根。
#[test]
fn missing_rows_in_same_process() -> io::Result<()> {
    let folder = Folder::new("missing-in-place");
    let (drives, registry, process) = (folder.drives(), registry(), Mutex::default());
    let first = r"\??\Y:\doc|||";
    let next = r"\??\Y:\doc||\??\Y:\other|||";
    let write = |list| register(&process, &registry, &folder, &drives, list);
    assert_eq!(write(first), Ok(()));
    let path = folder.0.join(DRIVES);
    let before = std::fs::read(&path)?;
    std::fs::write(&path, b"+2\nX\n")?;
    drives.set(b'Y', folder.c());
    assert_eq!(write(next), Err(Status::REGISTRY_IO_FAILED));
    assert_eq!(listed(&registry).map(|(_, data)| data), Some(list_of(first)));
    std::fs::write(path, before)?;
    assert_eq!(write(next), Ok(()));
    Ok(())
}

/// Apple open(2)、ADR 0321：草稿没有归属凭据，不能凭名字认领或删除。
#[test]
fn occupied_draft_keeps_other_files() -> io::Result<()> {
    let folder = Folder::new("occupied-draft");
    let draft = folder.0.join("reboot.new");
    let second = folder.0.join("reboot.new.2");
    std::fs::write(&draft, "原稿")?;
    std::os::unix::fs::symlink(&draft, &second)?;
    let path = folder.0.join(BOOK);
    let bytes = reboot::begin(b"");
    begin(&path, bytes.clone())?;
    assert_eq!(std::fs::read_to_string(&draft).ok().as_deref(), Some("原稿"));
    assert_eq!(std::fs::read_link(second)?, draft);
    assert_eq!(std::fs::read(path)?, bytes);
    Ok(())
}

/// ADR 0318、0321，Apple open(2)。存着 Mac 路径或登记原文的副本和账本一样只给本人读写。
#[test]
fn private_reboot_records() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("private-records");
    let drives = folder.drives();
    folder.register(&drives, r"\??\C:\doc|||")?;
    folder.interrupt(&drives, At::Copied)?;
    let reg = registry();
    ask_as_before(&reg, r"\??\C:\doc|||");
    let (key, list) = listed(&reg).ok_or(io::ErrorKind::NotFound)?;
    put_aside(&reg, &key, &list, &folder.0)?;
    for name in [BOOK, DRIVES, ASIDE] {
        assert_eq!(folder.0.join(name).metadata()?.permissions().mode() & 0o077, 0, "{name}");
    }
    Ok(())
}

/// Server 2025 reboot.c 的连续登记、ADR 0321 第 3 条。刚抄完还没撤登记就中断，
/// 第二个安装器在登记项后面添了一件。旧单里的删除不能做两遍，否则会删掉新版。
#[test]
fn append_after_copy_runs_prefix_once() -> io::Result<()> {
    for child in [false, true] {
        let folder = Folder::new("append-after-copy");
        let drives = folder.drives();
        put(&folder.c(), &[("app", "旧版"), ("temp", "新版"), ("last", "后续")]);
        folder.register(&drives, r"\??\C:\app||\??\C:\temp|\??\C:\app||")?;
        folder.interrupt(&drives, At::Copied)?;
        let combined = r"\??\C:\app||\??\C:\temp|\??\C:\app|\??\C:\last|||";
        folder.register(&drives, combined)?;
        if child {
            assert!(!folder.resume(&drives, false)?);
            assert_eq!(folder.pending()?, Some(list_of(combined)));
        }
        assert!(folder.resume(&drives, true)?);
        assert_eq!(tree(&folder.c()), expected(&[("app", "新版")]));
        folder.check_finished()?;
    }
    Ok(())
}

/// ADR 0321 第 3 条：第一件已经改名，目录没落盘不能跳到下一件。接手后重试
/// 目录也失败，仍不能跳过去，更不能把用户刚另存的同名稿再挪一次。
#[test]
fn stop_at_unsynced_move() -> io::Result<()> {
    let folder = Folder::new("unsynced-move");
    let (drives, registry) = (folder.drives(), registry());
    put(&folder.c(), &[("temp", "新版"), ("last", "后续")]);
    ask(&registry, &folder, &drives, r"\??\C:\temp|\??\C:\app|\??\C:\last|||");
    for point in [At::Noted(0), At::Taken] {
        let done = settle_until(&registry, &drives, &folder.0, true, &mut |at| {
            if at == point {
                FAIL_FOLDER.set(true);
            }
            Ok(())
        });
        assert!(!FAIL_FOLDER.take());
        assert_eq!(done.err().and_then(|e| e.raw_os_error()), Some(libc::EIO));
        assert!(folder.0.join(BOOK).try_exists()?);
        assert!(folder.c().join("last").try_exists()?);
        if point == At::Noted(0) {
            std::fs::write(folder.c().join("temp"), "新稿")?;
        }
    }
    assert!(settle_until(&registry, &drives, &folder.0, true, &mut |_| Ok(()))?);
    assert_eq!(tree(&folder.c()), expected(&[("app", "新版"), ("temp", "新稿")]));
    Ok(())
}

/// Apple stat(2)、ADR 0321 第 3、4 条：记下文件身份还不够，原地另存不会换文件号。
fn rewritten_record(name: &str, cut: At) -> io::Result<()> {
    use std::fs;
    let folder = Folder::new("rewrite-record");
    let (drives, registry) = (folder.drives(), registry());
    put(&folder.c(), &[("doc", "原稿")]);
    ask(&registry, &folder, &drives, r"\??\C:\doc|||");
    let path = folder.0.join(name);
    let mut saved = vec![];
    let mut changed = vec![];
    let result = settle_until(&registry, &drives, &folder.0, true, &mut |at| {
        if at == cut {
            saved = fs::read(&path)?;
            changed = vec![b'x'; saved.len()];
            let file = File::options().write(true).open(&path)?;
            let time = file.metadata()?.modified()?;
            file.write_all_at(&changed, 0)?;
            file.set_modified(time)?;
        }
        Ok(())
    });
    let done = matches!(cut, At::Moved(_) | At::Finished);
    assert_eq!(
        (result.is_err(), fs::read(&path).ok(), folder.c().join("doc").try_exists()?),
        (true, Some(changed), !done),
        "{name} {cut:?}"
    );
    fs::write(&path, saved)?;
    assert_eq!(settle_until(&registry, &drives, &folder.0, true, &mut |_| Ok(()))?, !done);
    assert!(!folder.c().join("doc").try_exists()?);
    Ok(())
}

#[test]
fn rewritten_progress_stays() -> io::Result<()> {
    for at in [At::Taken, At::Copied, At::Noted(0), At::Moved(0), At::Finished] {
        rewritten_record(BOOK, at)?;
    }
    Ok(())
}

#[test]
fn rewritten_marks_stay() -> io::Result<()> {
    for at in [At::Noted(0), At::Copied, At::Taken, At::Moved(0), At::Finished] {
        rewritten_record(DRIVES, at)?;
    }
    Ok(())
}
