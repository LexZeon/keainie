// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真 Windows Server 2025 的 NtSetInformationFile/link_open_target_replace、link2_ex_*、Swap/a_thread/hard_link。
//! 在 Mac 这边固定插入另一次存盘的时机，比较一开始就换好和建完临时链接后才换的结果。
use super::{tests::empty_folder, Spot};
use crate::files::{link, open_existing, tests::opened, Found, Place, Status};
use base_nt::file::{LinkHow, Open, Want, FILE_READ_DATA, SYNCHRONIZE};
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

enum Change {
    Replace(PathBuf),
    Readonly,
    MoveFolder,
    ReuseBefore,
    ReuseAfter,
    ReuseLinkedAfter,
}

thread_local! {
    static CHANGE: std::cell::Cell<Option<Change>> = const { std::cell::Cell::new(None) };
}

pub(super) fn before(made: Spot, to: Spot) -> io::Result<()> {
    match CHANGE.take() {
        Some(Change::Replace(new)) => fs::rename(new, to.path),
        Some(Change::Readonly) => {
            let mut perms = to.path.metadata()?.permissions();
            perms.set_readonly(true);
            fs::set_permissions(to.path, perms)
        }
        Some(Change::MoveFolder) => {
            let folder = to.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            fs::rename(folder, folder.with_file_name("aside"))?;
            fs::create_dir(folder)?;
            fs::write(to.path, "other")?;
            fs::write(made.path, "mine")
        }
        Some(Change::ReuseBefore) => {
            fs::remove_file(made.path)?;
            fs::write(made.path, "mine")
        }
        change => {
            CHANGE.set(change);
            Ok(())
        }
    }
}

pub(super) fn after(made: Spot) -> io::Result<()> {
    // rename(2) 后空出的临时名可能已经属于另一份有多个硬链接的文件。
    match CHANGE.take() {
        Some(Change::ReuseAfter) => fs::write(made.path, "mine")?,
        Some(Change::ReuseLinkedAfter) => fs::hard_link(made.path.with_file_name("backup"), made.path)?,
        _ => {}
    }
    Ok(())
}

enum Target {
    Open,
    NoDelete,
    Readonly,
    SameFile,
}

fn replace(label: &str, target: Target) -> io::Result<()> {
    for during in [false, true] {
        for allow in [true, false] {
            let root = empty_folder(label);
            let [from, to, new] = ["from", "to", "new"].map(|name| root.join(name));
            fs::write(&from, "X")?;
            fs::write(&to, "old")?;
            let source = opened(&from);
            let same = matches!(target, Target::SameFile);
            let y = if same { &to } else { &new };
            fs::write(y, "Y")?;
            let readonly = matches!(target, Target::Readonly | Target::SameFile);
            let denied = matches!(target, Target::NoDelete);
            let held = if readonly {
                if !same || !during {
                    let mut perms = y.metadata()?.permissions();
                    perms.set_readonly(true);
                    fs::set_permissions(y, perms)?;
                }
                None
            } else {
                let open = Open {
                    access: FILE_READ_DATA | SYNCHRONIZE,
                    keeps_position: true,
                    want: Want::File,
                    share: if denied { 3 } else { 7 },
                    mode: 0x20,
                };
                let file = open_existing(&Found::at(y.clone(), true, false)?, open, false, false)
                    .map_err(|e| io::Error::other(format!("{e:?}")))?;
                Some(file.ok_or(io::ErrorKind::NotFound)?)
            };
            let id = y.metadata()?.ino();
            if during {
                CHANGE.set(Some(if same { Change::Readonly } else { Change::Replace(new) }));
            } else if !same {
                fs::rename(new, &to)?;
            }
            let place = Place::Found(Found::at(to.clone(), true, false)?);
            let how = LinkHow {
                replace: true,
                posix: !readonly && allow,
                ignore_read_only: readonly && allow,
                ..LinkHow::default()
            };
            let result = link(&source, place, how);
            drop((source, held));
            let left = (
                result,
                fs::read_to_string(&to)?,
                to.metadata()?.ino() == id,
                from.metadata()?.nlink(),
                root.read_dir()?.count(),
            );
            fs::remove_dir_all(root)?;
            assert!(CHANGE.take().is_none());
            if allow && !denied {
                assert_eq!(left, (Ok(()), "X".into(), false, 2, 2));
            } else {
                let error = if allow { Status::SHARING_VIOLATION } else { Status::ACCESS_DENIED };
                assert_eq!(left, (Err(error), "Y".into(), true, 1, 2));
            }
        }
    }
    Ok(())
}

#[test]
fn open_target() -> io::Result<()> {
    replace("link-open", Target::Open)
}

// 微软 CreateFileW 的 FILE_SHARE_DELETE，和 link_flags_replace_open_and_read_only_targets 对照。
#[test]
fn no_delete_sharing() -> io::Result<()> {
    replace("link-share", Target::NoDelete)
}

#[test]
fn readonly_target() -> io::Result<()> {
    replace("link-readonly", Target::Readonly)
}

#[test]
fn same_file_now_readonly() -> io::Result<()> {
    replace("link-mode", Target::SameFile)
}

// Apple linkat(2)、renameatx_np(2)、unlinkat(2)。覆盖和收尾都要留在建链接的目录里。
fn move_or_reuse(label: &str, change: Change) -> io::Result<()> {
    let root = empty_folder(label);
    let from = root.join("from");
    let folder = root.join("in");
    let to = folder.join("to");
    fs::create_dir(&folder)?;
    fs::write(&from, "X")?;
    fs::write(&to, "old")?;
    let source = opened(&from);
    let target = Place::Found(Found::at(to, true, false)?);
    let moved = matches!(change, Change::MoveFolder);
    let linked = matches!(change, Change::ReuseLinkedAfter);
    if linked {
        fs::write(folder.join("backup"), "mine")?;
    }
    CHANGE.set(Some(change));
    let result = link(&source, target, LinkHow { replace: true, ..LinkHow::default() });
    drop(source);
    let mut contents = Vec::new();
    for entry in folder.read_dir()? {
        contents.push(fs::read_to_string(entry?.path())?);
    }
    contents.sort();
    let other = if moved { Some(fs::read_to_string(root.join("aside/to"))?) } else { None };
    if linked {
        assert_eq!(folder.join("backup").metadata()?.nlink(), 2);
    }
    let links = from.metadata()?.nlink();
    fs::remove_dir_all(root)?;
    assert!(CHANGE.take().is_none());
    assert_eq!(result, Ok(()));
    if moved {
        assert_eq!(contents, ["mine", "other"]);
        assert_eq!(other.as_deref(), Some("X"));
    } else if linked {
        assert_eq!(contents, ["X", "mine", "mine"]);
    } else {
        assert_eq!(contents, ["X", "mine"]);
    }
    assert_eq!(links, 2);
    Ok(())
}

#[test]
fn moved_folder() -> io::Result<()> {
    move_or_reuse("link-folder", Change::MoveFolder)
}

#[test]
fn reused_before_publish() -> io::Result<()> {
    move_or_reuse("link-before", Change::ReuseBefore)
}

#[test]
fn reused_after_publish() -> io::Result<()> {
    move_or_reuse("link-after", Change::ReuseAfter)
}

#[test]
fn linked_newcomer_after_publish() -> io::Result<()> {
    move_or_reuse("link-after-linked", Change::ReuseLinkedAfter)
}
