// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 Symbolic Link Effects on File System Functions 和真机 Server 2025 的 Swap。
//! 清空链接本身只换掉它。按 Mac openat、renameatx_np 的先后，在本线程插入另一次存盘。
use super::*;
use base_nt::file::{Open, Want};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Move,
    Write,
    AnotherName,
    Cancel,
    NewFile,
    Later,
    Protect(u32),
}

thread_local! {
    static CHANGE: std::cell::Cell<Option<Change>> = const { std::cell::Cell::new(None) };
}

pub(in crate::files) fn prepared(temp: &Path, link: &Path) -> io::Result<()> {
    match CHANGE.get() {
        Some(Change::Cancel) => {
            fs::write(temp, "recover")?;
            fs::rename(link, link.with_file_name("original"))?;
            fs::write(link, "new")?;
        }
        Some(Change::Protect(bits)) => {
            let file = nolinks::open_itself(link)?;
            crate::winmeta::set_new(file.as_raw_fd(), bits).map_err(|s| io::Error::other(format!("{s:?}")))?;
        }
        Some(Change::Write) => fs::write(temp, "recover")?,
        Some(Change::AnotherName) => fs::hard_link(temp, link.with_file_name("alias"))?,
        Some(Change::NewFile) => {
            fs::remove_file(temp)?;
            fs::write(temp, "recover")?;
        }
        _ => return Ok(()),
    }
    CHANGE.set(None);
    Ok(())
}

// 两头都核过了，改名前整个目录搬走。原来的路径里放同名的两份用户文件。
pub(in crate::files) fn checked(temp: &Path, link: &Path) -> io::Result<()> {
    if CHANGE.get() == Some(Change::Move) {
        let dir = link.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::rename(dir, dir.with_file_name("aside"))?;
        fs::create_dir(dir)?;
        fs::write(link, "mine")?;
        fs::write(temp, "other")?;
        CHANGE.set(None);
    }
    Ok(())
}

pub(in crate::files) fn published(link: &Path) -> io::Result<()> {
    if CHANGE.get() == Some(Change::Later) {
        fs::write(link, "later")?;
        CHANGE.set(None);
    }
    Ok(())
}

fn exercise(label: &str, change: Change, relative: bool) -> io::Result<()> {
    let root = empty_folder(label);
    let dir = root.join("folder");
    let link = dir.join("link");
    fs::create_dir(&dir)?;
    fs::write(root.join("doc"), "target")?;
    symlink("../doc", &link)?;
    let mut found = Found::at(link.clone(), true, true)?;
    if relative {
        found.within = Some(Within::Own(std::sync::Arc::new(fs::File::open(&dir)?.into())));
    }
    let how = Open {
        access: FILE_WRITE_DATA | base_nt::file::DELETE,
        keeps_position: true,
        want: Want::File,
        share: 0,
        mode: 0x20,
    };
    CHANGE.set(Some(change));
    let open = || open_existing(&found, how, true, false).map_err(|e| io::Error::other(format!("{e:?}")));
    let answer = open()?;
    assert!(CHANGE.take().is_none());
    assert_eq!(fs::read(root.join("doc"))?, b"target");
    match change {
        Change::Move => {
            let moved = root.join("aside/link");
            assert_eq!(fs::read(&link)?, b"mine");
            let others = dir.read_dir()?.map(|e| fs::read(e?.path())).collect::<io::Result<Vec<_>>>()?;
            assert!(others.len() == 2 && others.iter().any(|v| v == b"other"));
            assert_eq!(fs::read(&moved)?, b"");
            assert!(!moved.is_symlink());
            let file = answer.ok_or(io::ErrorKind::NotFound)?;
            assert_eq!(file.storage().own_name().as_deref(), Some(moved.as_path()));
            assert_eq!(rename_to(&file, &root.join("out"), false), Ok(()));
            assert_eq!(fs::read(root.join("out"))?, b"");
            assert_eq!(fs::read(&link)?, b"mine");
        }
        Change::Later => {
            assert!(answer.is_some());
            assert_eq!(fs::read(&link)?, b"later");
        }
        _ => {
            let mut left = Vec::new();
            for item in dir.read_dir()? {
                let path = item?.path();
                if path != link && !path.is_symlink() {
                    left.push(fs::read_to_string(path)?);
                }
            }
            if change == Change::AnotherName {
                assert!(answer.is_none() && link.is_symlink());
                assert_eq!(fs::read(dir.join("alias"))?, b"");
            } else {
                assert_eq!((answer.is_none(), left), (true, vec!["recover".to_string()]));
            }
            if change == Change::Cancel {
                assert_eq!(fs::read(&link)?, b"new");
                assert_eq!(fs::read_link(dir.join("original"))?, Path::new("../doc"));
            } else {
                assert_eq!(fs::read_link(&link)?, Path::new("../doc"));
                // 从原来的查找结果重试。上次的共享和占名都要撤掉。
                let retry = open()?.ok_or(io::ErrorKind::NotFound)?;
                assert!(!link.is_symlink());
                assert_eq!(fs::read(&link)?, b"");
                assert_eq!(fs::read(root.join("doc"))?, b"target");
                assert_eq!(retry.storage().own_name().as_deref(), Some(link.as_path()));
            }
        }
    }
    fs::remove_dir_all(root)
}

#[test]
fn move_folder() -> io::Result<()> {
    exercise("link-absolute", Change::Move, false)
}

#[test]
fn move_with_handle() -> io::Result<()> {
    exercise("link-handle", Change::Move, true)
}

#[test]
fn written_before_rename() -> io::Result<()> {
    exercise("link-written", Change::Write, false)
}

#[test]
fn written_after_rename() -> io::Result<()> {
    exercise("link-later", Change::Later, false)
}

#[test]
fn written_then_cancelled() -> io::Result<()> {
    exercise("link-cancel", Change::Cancel, false)
}

#[test]
fn alias_before_rename() -> io::Result<()> {
    exercise("link-alias", Change::AnotherName, false)
}

#[test]
fn reused_before_rename() -> io::Result<()> {
    exercise("link-reuse", Change::NewFile, false)
}

/// CreateFileW（CREATE_ALWAYS、FILE_ATTRIBUTE_NORMAL）和 FILE_OPEN_REPARSE_POINT。
/// 临时文件已经建好，原链接这时才被设成只读、隐藏或系统。拒绝后不能留下临时名或共享记录。
#[test]
fn protected_before_rename() -> io::Result<()> {
    let mut wrong = Vec::new();
    for relative in [false, true] {
        for bits in [1, 2, 4] {
            let root = empty_folder("link-protect");
            let link = root.join("link");
            fs::write(root.join("doc"), "target")?;
            symlink("doc", &link)?;
            let mut found = Found::at(link.clone(), true, true)?;
            if relative {
                found.within = Some(Within::Own(Arc::new(fs::File::open(&root)?.into())));
            }
            let how = Open { access: FILE_WRITE_DATA, keeps_position: true, want: Want::File, share: 0, mode: 0x20 };
            CHANGE.set(Some(Change::Protect(bits)));
            let result = open_existing_with(&found, how, true, false, Some(PLAIN), None).map(|file| file.is_some());
            assert!(CHANGE.take().is_none());
            if result != Err(Status::ACCESS_DENIED) || !link.is_symlink() {
                wrong.push((relative, bits, result, link.is_symlink()));
            } else {
                assert_eq!(fs::read_link(&link)?, Path::new("doc"));
                assert_eq!(identity(&link)?.0, found.metadata.file());
            }
            assert_eq!(fs::read(root.join("doc"))?, b"target");
            assert_eq!(root.read_dir()?.count(), 2);
            assert!(!shares().contains_key(&found.metadata.file()));
            fs::remove_dir_all(root)?;
        }
    }
    eprintln!("临时稿建好后保护链接 6 组，错 {} 组 {wrong:?}", wrong.len());
    assert!(wrong.is_empty());
    Ok(())
}
