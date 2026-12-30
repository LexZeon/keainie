// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 reboot.c 的删除、覆盖和连续登记，firefox/devpath 的同一文件，
//! ADR 0321 第 3、4 条、0370、0376。只在临时盘里换根，再从磁盘接手。
use super::*;
use std::fs;

const OLD: &[(&str, &str)] = &[("doc", "旧稿"), ("temp", "新版"), ("other", "待删")];
const USER: &[(&str, &str)] = &[("doc", "用户"), ("temp", "邻件"), ("other", "旁件")];

fn remapped(first: &str, extra: &str, current_first: bool) -> io::Result<()> {
    let folder = Folder::new("alias-moved");
    let drives = folder.drives();
    let (a, b) = (folder.0.join("甲"), folder.0.join("乙"));
    put(&folder.c(), &[("last", "本盘")]);
    put(&a, OLD);
    put(&b, USER);
    let list = format!(r"{first}{extra}\??\C:\last|||");
    drives.set(b'Y', a.clone());
    folder.register(&drives, &format!("{first}|"))?;
    drives.set(b'Y', b.clone());
    folder.register(&drives, &list)?;
    if current_first {
        drives.set(b'Y', a.clone());
    }
    assert_eq!(folder.pending()?, Some(list_of(&list)));
    folder.interrupt(&drives, At::Taken)?;
    folder.interrupt(&drives, At::Noted(0))?;
    assert!(folder.resume(&drives, false)?);
    eprintln!("{first}{extra} 甲={:?} 乙={:?}", tree(&a), tree(&b));
    assert_eq!(tree(&b), expected(USER));
    assert_eq!(tree(&a), expected(OLD));
    assert!(tree(&folder.c()).is_empty());
    folder.check_finished()
}

#[test]
fn delete_by_alias_before_plain_name() -> io::Result<()> {
    remapped(r"*1\DosDevices\y:\doc||", r"\??\Y:\other||", false)
}

#[test]
fn cover_by_volume_before_plain_name() -> io::Result<()> {
    remapped(r"\Device\HarddiskVolume25\temp|*2!\GLOBAL??\Y:\doc|", r"\??\Y:\other||", false)
}

#[test]
fn delete_by_alias_after_plain_name() -> io::Result<()> {
    remapped(r"\??\Y:\other||", r"\??\GLOBALROOT\??\Y:\doc||", true)
}

#[test]
fn cover_by_alias_after_plain_name() -> io::Result<()> {
    remapped(r"\??\Y:\other||", r"\global??\Y:\temp|!\??\GLOBALROOT\Device\HarddiskVolume25\doc|", true)
}

#[test]
fn alias_only_then_append_elsewhere() -> io::Result<()> {
    let folder = Folder::new("alias-only");
    let drives = folder.drives();
    let y = folder.0.join("共享");
    put(&y, OLD);
    put(&folder.c(), &[("last", "本盘")]);
    drives.set(b'Y', y.clone());
    let first = r"*2\dosdevices\Y:\temp|*1!\Device\HarddiskVolume25\doc|";
    folder.register(&drives, &format!("{first}|"))?;
    folder.register(&folder.drives(), &format!(r"{first}\??\C:\last|||"))?;
    folder.interrupt(&drives, At::Copied)?;
    folder.interrupt(&drives, At::Noted(0))?;
    assert!(folder.resume(&drives, false)?);
    assert_eq!(tree(&y), expected(&[("doc", "新版"), ("other", "待删")]));
    assert!(tree(&folder.c()).is_empty());
    folder.check_finished()
}

// ADR 0376。旧版只给 other 记过盘根。同一个 Y 行不足以认领前一笔的别名。
fn legacy(cut: Option<At>, append: bool) -> io::Result<()> {
    let folder = Folder::new("alias-legacy");
    let drives = folder.drives();
    let y = folder.0.join("乙");
    put(&y, USER);
    drives.set(b'Y', y.clone());
    let first = r"\DosDevices\Y:\doc||\??\Y:\other|||";
    folder.register(&drives, first)?;
    if let Some(at) = cut {
        folder.interrupt(&drives, at)?;
    }
    let original = fs::read(folder.0.join(DRIVES))?;
    let row = Root::find(&drives, b'Y').ok_or(io::ErrorKind::NotFound)?.line(b'Y');
    assert!(has_line(&original, &row));
    fs::write(folder.0.join(DRIVES), [MARK, &row].concat())?;
    let book = cut.map(|_| fs::read(folder.0.join(BOOK))).transpose()?;
    if append {
        let old = if cut.is_some() { "" } else { first.trim_end_matches('|') };
        let sep = if old.is_empty() { "" } else { "||" };
        folder.register(&drives, &format!(r"{old}{sep}\GLOBAL??\Y:\temp|||"))?;
    }
    let moved = folder.resume(&drives, true)?;
    eprintln!("旧单 {cut:?} 追加={append} 动了文件={moved} 乙={:?}", tree(&y));
    assert_eq!(tree(&y), expected(USER));
    assert!(!moved);
    assert_eq!(fs::read(folder.0.join("reboot.old.todo")).ok(), book);
    assert_eq!(folder.0.join(ASIDE).try_exists()?, cut.is_none() || append || cut == Some(At::Copied));
    folder.check_finished()
}

#[test]
fn legacy_list_and_book() -> io::Result<()> {
    for cut in [None, Some(At::Copied), Some(At::Taken), Some(At::Noted(0))] {
        legacy(cut, false)?;
    }
    Ok(())
}

#[test]
fn later_alias_cannot_vouch_for_an_old_list_or_book() -> io::Result<()> {
    for cut in [None, Some(At::Taken), Some(At::Noted(0))] {
        legacy(cut, true)?;
    }
    Ok(())
}

// ADR 0370：当时没有 Y 盘，写短行。后来认出来的目录仍不能给这张单用。
#[test]
fn absent_alias_leaves_a_short_row() -> io::Result<()> {
    let folder = Folder::new("alias-absent");
    let drives = folder.drives();
    let y = folder.0.join("后来");
    put(&y, USER);
    put(&folder.c(), &[("last", "本盘")]);
    folder.register(&drives, r"\GLOBAL??\Y:\doc|||")?;
    let path = folder.0.join(DRIVES);
    let before = fs::read(&path)?;
    assert!(has_line(&before, ALIASES) && has_line(&before, b"Y\n"));
    drives.set(b'Y', y.clone());
    folder.register(&drives, r"\GLOBAL??\Y:\doc||\DosDevices\Y:\temp||\??\C:\last|||")?;
    assert!(fs::read(&path)?.starts_with(&before));
    assert!(folder.resume(&drives, true)?);
    assert_eq!(tree(&y), expected(USER));
    assert!(tree(&folder.c()).is_empty());
    folder.check_finished()
}

// ADR 0376：目标用了另一种根，只有同盘的一条普通行时也要补别名记号。
// 末行断了就不登记。放回原表后同一登记者重试，进度中断再接手。
#[test]
fn target_needs_its_own_proof_even_on_the_same_drive() -> io::Result<()> {
    let folder = Folder::new("alias-target");
    let drives = folder.drives();
    put(&folder.c(), OLD);
    let path = folder.0.join(DRIVES);
    let first = r"\??\C:\other|||";
    let next = r"\??\C:\other||\??\C:\temp|*1!\gLoBaL??\c:\doc||";
    folder.reopen(|registry, _| {
        let process = Mutex::default();
        let ask = |text| register(&process, registry, &folder, &drives, text);
        assert_eq!(ask(first), Ok(()));
        let before = fs::read(&path)?;
        assert!(!has_line(&before, ALIASES));
        fs::write(&path, [before.as_slice(), b"Z"].concat())?;
        assert_eq!(ask(next), Err(Status::REGISTRY_IO_FAILED));
        assert_eq!(listed(registry).map(|(_, list)| list), Some(list_of(first)));
        fs::write(&path, &before)?;
        assert_eq!(ask(next), Ok(()));
        assert_eq!(fs::read(&path)?, [before.as_slice(), ALIASES].concat());
        assert!(registry.flush());
        Ok(())
    })?;
    folder.interrupt(&drives, At::Moved(0))?;
    folder.interrupt(&drives, At::Noted(1))?;
    assert!(folder.resume(&drives, false)?);
    assert_eq!(tree(&folder.c()), expected(&[("doc", "新版")]));
    folder.check_finished()
}

// ADR 0376：旧版登记夹在同一进程两次登记之间，不能拿新记号补认旧别名。
#[test]
fn same_writer_rechecks_intervening_legacy_list() -> io::Result<()> {
    let folder = Folder::new("alias-intervening");
    let drives = folder.drives();
    put(&folder.c(), USER);
    folder.reopen(|registry, _| {
        let process = Mutex::default();
        let ask = |text| register(&process, registry, &folder, &drives, text);
        assert_eq!(ask(r"\??\C:\other|||"), Ok(()));
        ask_as_before(registry, r"\??\C:\other||\DosDevices\C:\doc|||");
        assert_eq!(ask(r"\??\C:\other||\DosDevices\C:\doc||\GLOBAL??\C:\temp|||"), Ok(()));
        assert!(registry.flush());
        Ok(())
    })?;
    let data = fs::read(folder.0.join(DRIVES))?;
    assert!(has_line(&data, MIXED) && !has_line(&data, ALIASES));
    assert!(!folder.resume(&drives, true)?);
    assert_eq!(tree(&folder.c()), expected(USER));
    assert!(folder.0.join(ASIDE).try_exists()?);
    folder.check_finished()
}

#[test]
fn alias_mark_is_not_a_version() -> io::Result<()> {
    let folder = Folder::new("alias-mark");
    let table = folder.0.join(DRIVES);
    for data in [ALIASES.to_vec(), [ALIASES, MARK].concat(), [MARK, b"+A"].concat()] {
        fs::write(&table, &data)?;
        assert!(Record::table(table.clone(), None).is_err());
        assert!(!folder.resume(&folder.drives(), true)?);
        assert_eq!(fs::read(&table)?, data);
    }
    Ok(())
}
