// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 SV/own_open_deleted_other_moved_in、own_on_close_link_over 和 dispose2_link_a。
//! 只删打开时那一项。在认完名字后换件，Mac 上的程序不经过底座的名字锁。
use crate::files::{moves::Untold, open_existing, tests::empty_folder, Found, MacFile};
use base_nt::file::{Dispose, Open, Storage, Want, DELETE, SYNCHRONIZE};
use std::cell::Cell;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
enum Change {
    Replace,
    Move,
    Alias,
    SameFile,
    Symlink,
    Unchanged,
}

thread_local! {
    static NEXT: Cell<Option<(PathBuf, Change, bool)>> = const { Cell::new(None) };
    static MOVED: Cell<Option<io::Result<u64>>> = const { Cell::new(None) };
}

// 只执行预排的文件操作，不在名字锁里回调。文件号留给关完后的检查。
pub(super) fn change(late: bool) {
    let Some((root, what, after_check)) = NEXT.take() else { return };
    if late != after_check {
        NEXT.set(Some((root, what, after_check)));
        return;
    }
    MOVED.set(Some(replace(&root, what)));
}

fn replace(root: &Path, what: Change) -> io::Result<u64> {
    let [doc, next, moved] = ["doc", "next", "moved"].map(|name| root.join(name));
    match what {
        Change::Move => fs::rename(&doc, moved)?,
        Change::SameFile => fs::remove_file(&doc)?,
        Change::Unchanged => return Ok(0),
        _ => {}
    }
    fs::rename(next, &doc)?;
    Ok(doc.symlink_metadata()?.ino())
}

#[derive(Clone, Copy, Debug)]
enum When {
    OnClose,
    Mark,
    Posix,
}

fn opened(doc: &Path, when: When, direct: bool) -> io::Result<MacFile> {
    let how = Open { access: DELETE | SYNCHRONIZE, keeps_position: true, want: Want::File, share: 7, mode: 0x20 };
    let found = Found::at(doc.to_path_buf(), false, direct)?;
    let mac = open_existing(&found, how, false, matches!(when, When::OnClose))
        .map_err(|s| io::Error::other(format!("{s:?}")))?
        .ok_or(io::ErrorKind::NotFound)?
        .into_storage();
    if !matches!(when, When::OnClose) {
        mac.dispose(Dispose { delete: true, posix: matches!(when, When::Posix), ignore_read_only: false })
            .map_err(|s| io::Error::other(format!("{s:?}")))?;
    }
    Ok(mac)
}

fn exercise(when: When, late: bool) -> io::Result<()> {
    let mut wrong = Vec::new();
    for direct in [true, false] {
        for what in [Change::Replace, Change::Move, Change::Alias, Change::SameFile, Change::Symlink, Change::Unchanged]
        {
            let root = empty_folder(&format!("close-{when:?}-{direct}-{what:?}"));
            let [doc, next, other] = ["doc", "next", "other"].map(|name| root.join(name));
            fs::write(&doc, "old")?;
            fs::write(&other, "new")?;
            if matches!(what, Change::SameFile) {
                fs::hard_link(&doc, &next)?;
            } else if matches!(what, Change::Alias) {
                fs::hard_link(&other, &next)?;
            } else if matches!(what, Change::Symlink) {
                std::os::unix::fs::symlink("other", &next)?;
            } else if !matches!(what, Change::Unchanged) {
                fs::write(&next, "new")?;
            }
            let mut mac = opened(&doc, when, direct)?;
            // 和 open_parent 一样只在测试里延长快速查名的期限。
            let saved = std::mem::replace(&mut mac.untold, Untold::new(None));
            mac.untold = saved.given(Duration::from_secs(10));
            assert!(mac.untold.still());
            NEXT.set(Some((root.clone(), what, late)));
            drop(mac);
            let ino = MOVED.take().ok_or_else(|| io::Error::other("没执行换稿"))??;
            let expected = match what {
                Change::SameFile => Some("old"),
                Change::Unchanged => None,
                _ => Some("new"),
            };
            let actual = fs::read_to_string(&doc).ok();
            let count = root.read_dir()?.count();
            let same = match expected {
                Some(_) => doc.symlink_metadata().is_ok_and(|m| m.ino() == ino),
                None => !doc.try_exists()?,
            };
            if !same || actual.as_deref() != expected || count != 1 + usize::from(expected.is_some()) {
                wrong.push((direct, what, actual, count));
            }
            assert_eq!(fs::read(&other)?, b"new");
            fs::remove_dir_all(root)?;
        }
    }
    eprintln!("{when:?} 复核后={late} 12 组，错 {} 组 {wrong:?}", wrong.len());
    assert!(wrong.is_empty());
    Ok(())
}

#[test]
fn on_close() -> io::Result<()> {
    exercise(When::OnClose, false)?;
    exercise(When::OnClose, true)
}

#[test]
fn marked() -> io::Result<()> {
    exercise(When::Mark, false)?;
    exercise(When::Mark, true)
}

#[test]
fn posix() -> io::Result<()> {
    exercise(When::Posix, false)?;
    exercise(When::Posix, true)
}

/// SV/own_open_deleted_other_moved_in。另一线程直接按 Mac 路径替换，
/// 不延长快速查名的期限，不要求哪边先到。每次等双方都结束，再查名字、内容和文件号。
#[test]
fn concurrent() -> io::Result<()> {
    let root = empty_folder("close-name-concurrent");
    let [doc, next] = ["doc", "next"].map(|name| root.join(name));
    std::thread::scope(|scope| -> io::Result<()> {
        let (start, jobs) = std::sync::mpsc::channel();
        let (finish, results) = std::sync::mpsc::channel();
        let (from, to) = (&next, &doc);
        scope.spawn(move || {
            for () in jobs {
                if finish.send(fs::rename(from, to)).is_err() {
                    break;
                }
            }
        });
        for when in [When::OnClose, When::Mark, When::Posix] {
            for i in 0..100 {
                fs::write(&doc, "old")?;
                fs::write(&next, "new")?;
                let expected = next.metadata()?.ino();
                let mac = opened(&doc, when, true)?;
                start.send(()).map_err(io::Error::other)?;
                if i % 2 == 0 {
                    std::thread::yield_now();
                }
                drop(mac);
                results.recv().map_err(io::Error::other)??;
                assert_eq!(doc.metadata()?.ino(), expected);
                assert_eq!(fs::read(&doc)?, b"new");
                fs::remove_file(&doc)?;
            }
        }
        Ok(())
    })?;
    fs::remove_dir(root)
}

#[test]
#[ignore = "手动量立即删除"]
fn cost() -> io::Result<()> {
    let root = empty_folder("close-name-cost");
    let paths: Vec<_> = (0..200).map(|i| root.join(format!("doc{i}"))).collect();
    for when in [When::OnClose, When::Posix] {
        let mut times = Vec::new();
        for _ in 0..7 {
            for doc in &paths {
                fs::write(doc, "draft")?;
            }
            let start = Instant::now();
            for doc in &paths {
                drop(opened(doc, when, true)?);
            }
            times.push(start.elapsed().as_nanos() / paths.len() as u128);
            assert_eq!(root.read_dir()?.count(), 0);
        }
        times.sort_unstable();
        eprintln!("{when:?} 每次纳秒 {times:?}");
    }
    fs::remove_dir(root)
}
