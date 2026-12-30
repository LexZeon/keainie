// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 Swap/rename_across、rename_case_only、rename_exists、link_then_rename。
//! 对照 Apple renameatx_np(2)。在最后一步调换目录，或在不能独占改名的盘查完空名后换。
//! 只按本线程的预排做两次系统改名，不在锁内回调。
use super::*;
use crate::files::tests::{opened, opened_to_go, rename_to};
use std::{cell::Cell, fs};

thread_local! {
    pub(super) static HOLD: Cell<bool> = const { Cell::new(false) };
    static SHIFT: Cell<Option<(PathBuf, bool)>> = const { Cell::new(None) };
}

pub(super) fn schedule(path: PathBuf, late: bool) {
    SHIFT.set(Some((path, late)));
}

pub(super) fn shift(after_vacant: bool) -> io::Result<()> {
    let Some((dir, late)) = SHIFT.take() else { return Ok(()) };
    if late != after_vacant {
        SHIFT.set(Some((dir, late)));
        return Ok(());
    }
    fs::rename(&dir, dir.with_file_name("moved"))?;
    fs::rename(dir.with_file_name("other"), dir)
}

#[derive(Clone, Copy, Debug)]
enum Side {
    Source,
    Target,
    Both,
}

fn exercise(side: Side, late: bool, folder: bool, case: bool) -> io::Result<()> {
    let root = tests::empty_folder(&format!("new-{side:?}-{late}-{folder}-{case}"));
    let [src, dst, other, moved] = ["src", "dst", "other", "moved"].map(|s| root.join(s));
    let (to, change, actual) = match side {
        Side::Both => (&src, &src, &moved),
        Side::Source => (&dst, &src, &dst),
        Side::Target => (&dst, &dst, &moved),
    };
    for dir in [&src, &dst, &other] {
        fs::create_dir(dir)?;
    }
    let name = if case { "Tmp" } else { "doc" };
    let put = |p: PathBuf, bytes: &[u8]| {
        if !folder {
            return fs::write(p, bytes);
        }
        fs::create_dir(&p)?;
        fs::write(p.join("body"), bytes)
    };
    let from = src.join("tmp");
    put(from.clone(), b"ours")?;
    put(other.join("tmp"), b"other")?;
    if late && !matches!(side, Side::Source) {
        fs::write(other.join(name), b"newest")?;
    }
    let body = |p: PathBuf| if folder { p.join("body") } else { p };
    let read = |p| fs::read_to_string(body(p)).ok();
    let original = Metadata::direct(&from)?.file();
    let file = opened(&from);
    schedule(change.clone(), late);
    unheld_tests::NO_EXCL_OR_LINK.set(late && !HOLD.get());
    let answer = rename_to(&file, &to.join(name), false);
    unheld_tests::NO_EXCL_OR_LINK.set(false);
    let ran = SHIFT.take().is_none();
    let got = (read(actual.join(name)), read(change.join("tmp")), fs::read_to_string(change.join("doc")).ok());
    let right = Metadata::direct(&actual.join(name)).is_ok_and(|m| m.file() == original);
    let exact = actual.read_dir()?.flatten().any(|e| e.file_name() == name);
    drop(file);
    fs::remove_dir_all(root)?;
    assert!(ran);
    assert_eq!(answer, Ok(()));
    let kept = (late && !matches!(side, Side::Source)).then(|| "newest".into());
    assert_eq!(got, (Some("ours".into()), Some("other".into()), kept), "{side:?}");
    assert!(right && exact);
    Ok(())
}

#[test]
fn one_folder() -> io::Result<()> {
    exercise(Side::Both, false, false, false)
}

#[test]
fn different_folders() -> io::Result<()> {
    for side in [Side::Source, Side::Target] {
        exercise(side, false, false, false)?;
    }
    Ok(())
}

#[test]
fn directory() -> io::Result<()> {
    for side in [Side::Both, Side::Source, Side::Target] {
        exercise(side, false, true, false)?;
    }
    Ok(())
}

#[test]
fn case_only() -> io::Result<()> {
    exercise(Side::Both, false, false, true)
}

#[test]
fn after_vacant() -> io::Result<()> {
    for side in [Side::Target, Side::Both, Side::Source] {
        exercise(side, true, false, false)?;
    }
    Ok(())
}

#[test]
fn after_holding() -> io::Result<()> {
    // 强制走先建占位链接再改名的分支。调换目录后，收尾不能在原路径上盖掉别人的 doc。
    HOLD.set(true);
    let result = exercise(Side::Both, true, false, false);
    HOLD.set(false);
    result
}

#[test]
fn handle_after_move() -> io::Result<()> {
    for delete in [false, true] {
        let root = tests::empty_folder(&format!("new-handle-{delete}"));
        let [src, dst, other, moved, alias, next] =
            ["tmp", "dst", "other", "moved", "alias", "next"].map(|s| root.join(s));
        fs::create_dir(&dst)?;
        fs::create_dir(&other)?;
        fs::write(&src, "ours")?;
        fs::hard_link(&src, &alias)?;
        let file = if delete { opened_to_go(fs::File::open(&src)?.into(), &src) } else { opened(&src) };
        schedule(dst.clone(), false);
        assert_eq!(rename_to(&file, &dst.join("doc"), false), Ok(()));
        assert!(SHIFT.take().is_none());
        assert_eq!(file.storage().own_name(), Some(moved.join("doc")));
        if !delete {
            assert_eq!(rename_to(&file, &next, false), Ok(()));
            assert_eq!(fs::read(next)?, b"ours");
        }
        drop(file);
        assert!(!moved.join("doc").try_exists()? && !dst.join("doc").try_exists()?);
        assert_eq!(fs::read(alias)?, b"ours");
        fs::remove_dir_all(root)?;
    }
    Ok(())
}

// Apple openat(2)、fstat(2)。目标已被锁定时记了目录号。换来的目录里即便同样空着也不交稿。
// 目录消失沿用原有的路径错误。恢复原目录后仍可用原句柄。
#[test]
fn changed_before_open() -> io::Result<()> {
    let root = tests::empty_folder("new-early");
    let [from, dst, moved, other] = ["tmp", "dst", "moved", "other"].map(|s| root.join(s));
    let to = dst.join("doc");
    fs::write(&from, b"ours")?;
    fs::create_dir(&dst)?;
    fs::create_dir(&other)?;
    let expected = Metadata::direct(&dst)?.file();
    let file = fs::File::open(&from)?;
    let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
    let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
    let untold = Untold::new(Some(base_nt::file::DELETE)).given(Duration::from_secs(60));
    let attempt = || {
        let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || None };
        rename_and_keep_parent(
            who,
            (&from).into(),
            (&to).into(),
            Onto::New,
            false,
            Some(expected),
            &mut After::default(),
        )
    };
    fs::rename(&dst, &moved)?;
    assert_eq!(attempt().err().and_then(|e| e.raw_os_error()), Some(libc::ENOENT));
    fs::rename(&other, &dst)?;
    assert_eq!(attempt()?, None);
    assert!(!to.try_exists()? && !moved.join("doc").try_exists()?);
    assert_eq!(fs::read(&from)?, b"ours");
    fs::rename(&dst, &other)?;
    fs::rename(&moved, &dst)?;
    assert_eq!(attempt()?, Some(()));
    assert_eq!(fs::read(&to)?, b"ours");
    fs::remove_dir_all(root)
}

// Server 2025 Rename/other_name_3、Swap/rename_across、link_then_rename。
// 合并两个硬链接名时先移开目标，再把源改到空名上。就在改到空名之前换目录。
// 新目录即使也有同一文件的硬链接，原句柄也只应动搬走的那一项。
fn merged(delete: bool, same: bool, via_target: bool) -> io::Result<()> {
    let root = tests::empty_folder(&format!("merged-{delete}-{same}-{via_target}"));
    let [src, dst, other, moved, alias, next] = ["tmp", "dst", "other", "moved", "alias", "next"].map(|s| root.join(s));
    fs::create_dir(&dst)?;
    fs::create_dir(&other)?;
    let to = dst.join("doc");
    fs::write(&src, "ours")?;
    fs::hard_link(&src, &to)?;
    fs::hard_link(&src, &alias)?;
    if same {
        fs::hard_link(&src, other.join("doc"))?;
    } else {
        fs::write(other.join("doc"), "other")?;
    }
    let file = if delete { opened_to_go(fs::File::open(&src)?.into(), &src) } else { opened(&src) };
    let original = via_target.then(|| opened(&to));
    schedule(dst.clone(), false);
    let result = rename_to(&file, &to, true);
    let ran = SHIFT.take().is_none();
    let handle = original.as_ref().unwrap_or(&file);
    let name = handle.storage().own_name();
    let again = if delete { Ok(()) } else { rename_to(handle, &next, false) };
    drop((file, original));
    let read = |p| fs::read_to_string(p).ok();
    let got = (read(&to), read(&moved.join("doc")), read(&alias), read(&next));
    let counts = (dst.read_dir()?.count(), moved.read_dir()?.count(), src.try_exists()?);
    fs::remove_dir_all(root)?;
    assert!(ran);
    assert_eq!(result, Ok(()));
    let new = if same { "ours" } else { "other" };
    assert_eq!(got, (Some(new.into()), None, Some("ours".into()), (!delete).then(|| "ours".into())));
    assert_eq!(counts, (1, 0, false));
    assert_eq!(name, Some(moved.join("doc")));
    assert_eq!(again, Ok(()));
    Ok(())
}

#[test]
fn merged_rename() -> io::Result<()> {
    merged(false, true, false)
}

#[test]
fn merged_close() -> io::Result<()> {
    for same in [true, false] {
        for via_target in [true, false] {
            merged(true, same, via_target)?;
        }
    }
    Ok(())
}

#[test]
fn merged_unrelated() -> io::Result<()> {
    merged(false, false, false)
}

#[test]
fn merged_other_handle() -> io::Result<()> {
    merged(false, true, true)?;
    merged(false, false, true)
}

// 与 a_folder_takes_the_name_of_a_file 一样走普通改名。另查收尾把哪个父目录交给登记步骤。
// 仅查 own_name 不够，目录只有一个名字，查不到时还能从已打开的目录找回。
#[test]
fn folder_over_file_keeps_parent() -> io::Result<()> {
    let root = tests::empty_folder("folder-keep-parent");
    let [from, dst, moved, other] = ["tmp", "dst", "moved", "other"].map(|name| root.join(name));
    for dir in [&from, &dst, &other] {
        fs::create_dir(dir)?;
    }
    let to = dst.join("doc");
    fs::write(from.join("note"), "ours")?;
    fs::write(&to, "old")?;
    fs::write(other.join("doc"), "other")?;
    let file = fs::File::open(&from)?;
    let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
    let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
    let old = Target::of(Metadata::direct(&to)?);
    let who = Mover { live: &live, seen: &seen, untold: &Untold::new(None), moved: &mut || None };
    let mut after = After::default();
    schedule(dst.clone(), false);
    let done = rename_and_keep_parent(who, (&from).into(), (&to).into(), Onto::File(old), false, None, &mut after)?;
    assert_eq!(done, Some(()));
    assert!(SHIFT.take().is_none());
    let folder = after.parent.ok_or(io::ErrorKind::NotFound)?;
    assert!(live.holds(Spot { folder: folder.as_raw_fd(), path: &to }));
    assert_eq!(fs::read(moved.join("doc/note"))?, b"ours");
    assert_eq!(fs::read(&to)?, b"other");
    assert_eq!(moved.read_dir()?.count(), 1);
    fs::remove_dir_all(root)
}

#[test]
#[ignore = "单独量合并硬链接名和目录盖文件"]
fn aside_registration_cost() -> io::Result<()> {
    let root = tests::empty_folder("merge-time");
    let src = root.join("tmp");
    let dst = root.join("out");
    fs::create_dir(&dst)?;
    let to = dst.join("doc");
    for folder in [false, true] {
        let mut times = [0; 9];
        for t in &mut times {
            let mut took = Duration::ZERO;
            for _ in 0..64 {
                fs::write(&to, "doc")?;
                if folder {
                    fs::create_dir(&src)?;
                } else {
                    fs::hard_link(&to, &src)?;
                }
                let file = opened(&src);
                let start = Instant::now();
                let answer = rename_to(&file, &to, true);
                took += start.elapsed();
                assert_eq!(answer, Ok(()));
                assert_eq!(file.storage().own_name().as_ref(), Some(&to));
                drop(file);
                if folder {
                    fs::remove_dir(&to)?;
                } else {
                    fs::remove_file(&to)?;
                }
            }
            *t = took.as_nanos() / 64;
        }
        times.sort_unstable();
        println!("目录={folder} 每次纳秒 {} {times:?}", times[4]);
    }
    fs::remove_dir_all(root)
}
