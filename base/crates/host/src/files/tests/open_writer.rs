// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 two-files/save：写入者还开着的名字不能盖，另一个硬链接名可以。
//! ADR 0244：再开同一张表，另一槽登记真文件的名字，写入用一直没关的文件描述符。

use super::*;
use crate::shared::{Going, Proof, Shared};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn record(there: &Shared, id: Id, name: Proof) -> io::Result<usize> {
    there.opens_put(id, name).ok_or_else(|| io::Error::other("另一槽没登记上打开的名字"))
}

fn drafts(test: &str) -> io::Result<(PathBuf, PathBuf, PathBuf)> {
    let root = empty_folder(test);
    let (new, doc) = (root.join("new"), root.join("doc"));
    fs::write(&new, "new")?;
    fs::write(&doc, "old")?;
    Ok((root, new, doc))
}

/// save 的 writing_7_MoveFileEx 和 NtSetInformationFile/link2_ex_open_target_replace 都拒绝覆盖。
fn blocked(source: &File<MacFile>, doc: &Path) {
    for link in [false, true] {
        assert_eq!(replace_doc(source, target_at(doc), link, 1), Err(Status::ACCESS_DENIED), "硬链接 {link}");
    }
}

/// 一直用原来的两个句柄。拒绝时核对文件号和内容，写完关掉再试，确认覆盖确实成功。
fn retry(there: &Shared, at: usize, mut writer: fs::File, new: &Path, doc: &Path) -> io::Result<()> {
    let source = opened(new);
    let original = identity(doc)?;
    let incoming = identity(new)?;
    blocked(&source, doc);
    assert_eq!(identity(doc)?, original);
    assert_eq!(fs::read(doc)?, b"old");
    writer.write_all(b"later")?;
    drop(writer);
    there.opens_take(at);
    assert_eq!(fs::read(doc)?, b"later");
    assert_eq!(fs::read(new)?, b"new");
    assert_eq!(rename_to(&source, doc, true), Ok(()));
    assert_eq!(identity(doc)?, incoming);
    assert_eq!(fs::read(doc)?, b"new");
    assert!(!new.try_exists()?);
    Ok(())
}

pub(super) fn late_writer(there: &Shared, full_bin: bool) -> io::Result<()> {
    let (root, new, doc) = drafts(if full_bin { "full-bin-writer" } else { "late-writer" })?;
    let id = name_of(&doc).id;
    let bin = full_bin.then(|| there.fill_extra_bin(id));
    let writer = fs::OpenOptions::new().write(true).open(&doc)?;
    let open = record(there, id, just_opened())?;
    retry(there, open, writer, &new, &doc)?;
    if let Some(bin) = bin {
        bin.for_each(|at| there.opens_take(at));
    }
    fs::remove_dir_all(root)
}

/// save 的 that_open_name_covered、other_open_name_covered。原件搬到另一个目录后，
/// 早开的、从两个名字里选了原名开的都得跟过去。另一名占回原桶也不能跟错。
pub(super) fn moved_writer(there: &Shared, spill: bool, early_last: bool) -> io::Result<()> {
    let (root, new, doc) = drafts(if spill { "spill-along" } else { "along" })?;
    let (other, dir) = (root.join("other"), root.join("dir"));
    fs::create_dir(&dir)?;
    let to = dir.join("doc");
    let write = || fs::OpenOptions::new().write(true).open(&doc);
    let first = write()?;
    let id = name_of(&doc).id;
    let bin = spill.then(|| there.fill_extra_bin(id));
    let early = record(there, id, just_opened())?;
    fs::hard_link(&doc, &other)?;
    let old = name_of(&doc);
    let second = write()?;
    let named = record(there, id, old.name)?;
    if let Some(range) = &bin {
        assert!(!range.contains(&early) && !range.contains(&named));
        range.clone().for_each(|at| there.opens_take(at));
    }
    let mut alias_file = fs::File::open(&other)?;
    let alias = name_of(&other).name;
    let held = record(there, id, alias)?;
    if let Some(range) = bin {
        assert!(range.contains(&held));
    }
    let loan = lent::fresh();
    assert!(there.going_put(&Going { loan: Some(loan), ..old.clone() }));
    assert_eq!(rename_to(&opened(&doc), &to, false), Ok(()));
    let now = name_of(&to);
    assert_eq!(now.id, id);
    assert_ne!(now.name, old.name);
    for at in [early, named] {
        assert!(there.opens_at(at).is_some_and(|name| name.same(&now.name)));
    }
    assert_eq!(there.opens_at(held), Some(alias));
    there.going_loan_over(loan);

    // 原路径放回新稿。两份打开轮流留到最后，分别核对改名后还能不能挡住覆盖。
    let early = (first, early);
    let named = (second, named);
    let ((closed, release), (writer, at)) = if early_last { (named, early) } else { (early, named) };
    drop(closed);
    there.opens_take(release);
    fs::write(&doc, "next")?;
    // 另一名还开着。真机允许盖掉刚刚关完的名字，写进去的内容仍能从另一名读到。
    assert_eq!(identity(&to)?, (id, 2));
    retry(there, at, writer, &new, &to)?;
    assert_eq!(identity(&other)?, (id, 1));
    assert_eq!(fs::read(&other)?, b"later");
    assert_eq!(fs::read(&doc)?, b"next");
    let mut kept = Vec::new();
    io::Read::read_to_end(&mut alias_file, &mut kept)?;
    assert_eq!(kept, b"later");
    drop(alias_file);
    there.opens_take(held);
    fs::remove_dir_all(root)
}

/// save 的两个名字。开了才添的名字盖得掉。说不出开的是哪个名字时沿用原有测试的底座退路。
pub(super) fn other_names() -> io::Result<()> {
    let there = another_process().ok_or(io::ErrorKind::NotFound)?;
    let (root, new, doc) = drafts("open-there")?;
    let other = root.join("other");
    let file = opened(&new);
    let id = name_of(&doc).id;
    let open = record(&there, id, just_opened())?;
    blocked(&file, &doc);
    fs::hard_link(&doc, &other)?;
    assert_eq!(rename_to(&file, &doc, true), Err(Status::ACCESS_DENIED));
    assert_eq!(rename_to(&file, &other, true), Ok(()));
    there.opens_take(open);
    drop(file);
    assert_eq!(fs::read(&other)?, b"new");
    for unknown in [false, true] {
        fs::remove_file(&other)?;
        fs::write(&new, "new")?;
        fs::write(&doc, "old")?;
        fs::hard_link(&doc, &other)?;
        let name = if unknown { Proof::default() } else { name_of(&other).name };
        let open = record(&there, name_of(&doc).id, name)?;
        assert_eq!(rename_to(&opened(&new), &doc, true), Ok(()));
        there.opens_take(open);
        assert_eq!(fs::read(&doc)?, b"new");
        assert_eq!(fs::read(&other)?, b"old");
    }
    fs::remove_dir_all(root)
}

/// ADR 0244：在独占的新家跑，进程槽里的普通项和续表都用真登记填满，另一个槽观察。
/// 不占满待删预留格，也不用同时开六万多个文件描述符。
fn packed() -> io::Result<(&'static Shared, Shared, Vec<usize>)> {
    let home = crate::base_folder_from(|key| std::env::var_os(key)).ok_or_else(|| io::Error::other("没有测试家"))?;
    assert!(home.starts_with(std::env::temp_dir()) && !home.exists(), "只在新的临时家跑");
    let here = crate::shared::shared().ok_or_else(|| io::Error::other("没有共享表"))?;
    let there = here.another();
    let mut all = here.fill_regular_opens();
    for n in 0..65536 {
        all.push(record(here, (u64::MAX, n), just_opened())?);
    }
    Ok((here, there, all))
}

fn write_access() -> base_nt::file::Open {
    use base_nt::file::{Open, Want};
    Open { access: FILE_WRITE_DATA, keeps_position: true, want: Want::Either, share: 7, mode: 0x20 }
}

/// writing_7_MoveFileEx、share_read_then_overwrite：不能交出另一边看不见的写句柄，失败不能先清空。
/// 腾一格后重复打开同名，另一硬链接名还得单独占格。两个句柄都关完才归还这一格。
#[test]
#[ignore = "占满打开名续表，在新临时家单跑，见 docs/research/open-room.md"]
fn full_names_writer() -> io::Result<()> {
    let (here, there, mut all) = packed()?;
    let (root, new, doc) = drafts("full-names")?;
    let id = name_of(&doc).id;
    let open = |path: &Path, empty| {
        let found = Found::at(path.to_path_buf(), true, false).map_err(mac_error)?;
        open_existing(&found, write_access(), empty, false)
    };
    let result = open(&doc, true);
    let visible = there.opened_elsewhere(id, None);
    assert_eq!(
        (result.err(), visible, fs::read(&doc)?),
        (Some(Status::INSUFFICIENT_RESOURCES), false, b"old".to_vec())
    );
    assert!(!shares().contains_key(&id) && open_files().take(id).is_none());
    here.opens_take(all.pop().unwrap());
    let first = open(&doc, false).unwrap().unwrap();
    let other = root.join("other");
    fs::hard_link(&doc, &other)?;
    let same = open(&doc, false).unwrap().unwrap();
    assert!(there.opened_elsewhere(id, Some(&name_of(&doc).name)));
    assert!(!there.opened_elsewhere(id, Some(&name_of(&other).name)));
    assert_eq!(open(&other, true).err(), Some(Status::INSUFFICIENT_RESOURCES));
    drop(first);
    assert!(there.opened_elsewhere(id, Some(&name_of(&doc).name)));
    assert_eq!(open(&new, true).err(), Some(Status::INSUFFICIENT_RESOURCES));
    assert_eq!(fs::read(&new)?, b"new");
    assert_eq!(fs::read(&doc)?, b"old");
    drop(same);
    assert!(!there.opened_elsewhere(id, None));
    let retry = open(&other, true).unwrap().unwrap();
    assert!(there.opened_elsewhere(id, Some(&name_of(&other).name)));
    assert_eq!(fs::read(&doc)?, b"");
    drop(retry);
    all.into_iter().for_each(|at| here.opens_take(at));
    fs::remove_dir_all(root)
}

/// FILE_OPEN_REPARSE_POINT：原链接占最后一格时不能先盖成普通文件。再腾一格后可替换，目标不变。
#[test]
#[ignore = "占满打开名续表，在新临时家单跑，见 docs/research/open-room.md"]
fn full_names_link() -> io::Result<()> {
    let (here, there, mut all) = packed()?;
    let root = empty_folder("full-names-link");
    let doc = root.join("doc");
    let path = root.join("link");
    fs::write(&doc, "old")?;
    std::os::unix::fs::symlink("doc", &path)?;
    let original = identity(&path)?.0;
    let drives = Drives::default();
    drives.set(b'D', root.clone());
    let open = || {
        let found = find_itself(&drives, &dos(r"D:\link"))?;
        open_existing(&found, write_access(), true, false)
    };
    here.opens_take(all.pop().unwrap());
    assert_eq!((open().err(), path.is_symlink()), (Some(Status::INSUFFICIENT_RESOURCES), true));
    assert_eq!(identity(&path)?.0, original);
    assert!(!there.opened_elsewhere(original, None));
    assert_eq!(root.read_dir()?.count(), 2);
    here.opens_take(all.pop().unwrap());
    let writer = open().unwrap().unwrap();
    let now = name_of(&path);
    assert!(there.opened_elsewhere(now.id, Some(&now.name)));
    assert!(!path.is_symlink());
    assert_eq!(fs::read(&doc)?, b"old");
    drop(writer);
    assert!(!there.opened_elsewhere(now.id, None));
    all.into_iter().for_each(|at| here.opens_take(at));
    fs::remove_dir_all(root)
}
