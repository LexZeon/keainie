// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 Swap/rename_across、Rename/folder_over_open_folder_3 和 Apple renameatx_np(2)。
//! 最后一次核对通过后，原目录改名，旧路径换入另一目录。只做本线程预排的两次改名，不在文件锁内回调。
use super::{tests::empty_folder, *};
use base_nt::file::DELETE;
use std::fs;

thread_local! {
    pub(super) static MOVE: std::cell::Cell<Option<PathBuf>> = const { std::cell::Cell::new(None) };
}

pub(super) fn move_after_check() -> io::Result<()> {
    let Some(path) = MOVE.take() else { return Ok(()) };
    fs::rename(&path, path.with_file_name("moved"))?;
    fs::rename(path.with_file_name("other"), path)
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Fresh,
    Ordinary,
    Folder,
    Unsteady,
}

#[derive(Clone, Copy, Debug)]
enum Side {
    Source,
    Target,
    Both,
}

fn replace(kind: Kind, side: Side) -> io::Result<()> {
    let root = empty_folder(&format!("last-{kind:?}-{side:?}"));
    let [src, dst, moved, other] = ["src", "dst", "moved", "other"].map(|s| root.join(s));
    let (a, b, shift) = match side {
        Side::Source => (&moved, &dst, &src),
        Side::Target => (&src, &moved, &dst),
        Side::Both => (&moved, &moved, &src),
    };
    for dir in [&src, &dst, &other] {
        fs::create_dir(dir)?;
    }
    let from = src.join("tmp");
    let to = if matches!(side, Side::Both) { &src } else { &dst }.join("doc");
    let folder = matches!(kind, Kind::Folder);
    let write = |path: &Path, bytes: &[u8]| {
        if folder {
            fs::create_dir(path)?;
            if bytes.is_empty() {
                return Ok(());
            }
            return fs::write(path.join("text"), bytes);
        }
        fs::write(path, bytes)
    };
    write(&from, b"ours")?;
    write(&to, b"")?;
    write(&other.join("tmp"), b"unrelated")?;
    write(&other.join("doc"), if folder { b"" } else { b"newest" })?;
    let entry = |path: &Path| Metadata::direct(path).map(|m| m.file());
    let ids = |dir: &Path| [entry(&dir.join("tmp")).ok(), entry(&dir.join("doc")).ok()];
    let before = ids(&other);
    let file = fs::File::open(&from)?;
    let live = Live::of(file.as_raw_fd(), !matches!(kind, Kind::Unsteady)).ok_or(io::ErrorKind::NotFound)?;
    let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
    let fresh = matches!(kind, Kind::Fresh);
    let untold = Untold::new(fresh.then_some(DELETE)).given(Duration::from_secs(60));
    let old = Target::of(Metadata::direct(&to)?);
    let onto = if folder { Onto::Folder(old) } else { Onto::File(old) };
    let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || Some(true) };
    MOVE.set(Some(shift.clone()));
    let result = rename(who, &from, &to, onto);
    assert!(MOVE.take().is_none());
    let read = |path: PathBuf| fs::read_to_string(if folder { path.join("text") } else { path }).ok();
    let got = (read(a.join("tmp")), read(b.join("doc")), read(shift.join("tmp")), read(shift.join("doc")));
    let same = ids(shift) == before;
    let right = live.holds(b.join("doc").as_path());
    fs::remove_dir_all(root)?;
    assert_eq!(result?, Some(()));
    assert_eq!(
        got,
        (None, Some("ours".into()), Some("unrelated".into()), (!folder).then(|| "newest".into())),
        "{kind:?} {side:?}"
    );
    assert!(same && right, "{kind:?} {side:?}");
    Ok(())
}

#[test]
fn fresh_source() -> io::Result<()> {
    replace(Kind::Fresh, Side::Source)
}

#[test]
fn fresh_target() -> io::Result<()> {
    replace(Kind::Fresh, Side::Target)
}

#[test]
fn fresh_together() -> io::Result<()> {
    replace(Kind::Fresh, Side::Both)
}

#[test]
fn folder_target() -> io::Result<()> {
    replace(Kind::Folder, Side::Target)
}

#[test]
fn unsteady_source() -> io::Result<()> {
    replace(Kind::Unsteady, Side::Source)
}

#[test]
fn unsteady_target() -> io::Result<()> {
    replace(Kind::Unsteady, Side::Target)
}

#[test]
fn regular_cover() -> io::Result<()> {
    for side in [Side::Source, Side::Target, Side::Both] {
        replace(Kind::Ordinary, side)?;
    }
    Ok(())
}

// Server 2025 的 link_then_rename、Swap/rename_across 和 ADR 0254。改名前开的句柄
// 再改一次或关时删除，不能碰到另一项。换来的目录里还可以有同一文件的另一个名字。
fn follow_handle(linked: bool, same: bool, delete: bool) -> io::Result<()> {
    use crate::files::tests::{opened, opened_to_go, rename_to};

    let root = empty_folder(&format!("last-reuse-{linked}-{same}-{delete}"));
    let [tmp, dst, moved, other, alias, next] = ["tmp", "dst", "moved", "other", "alias", "next"].map(|s| root.join(s));
    fs::create_dir(&dst)?;
    fs::create_dir(&other)?;
    fs::write(&tmp, "ours")?;
    if linked {
        fs::hard_link(&tmp, &alias)?;
    }
    fs::write(dst.join("doc"), "old")?;
    if same {
        fs::hard_link(&tmp, other.join("doc"))?;
    } else {
        fs::write(other.join("doc"), "newest")?;
    }
    let file = if delete { opened_to_go(fs::File::open(&tmp)?.into(), &tmp) } else { opened(&tmp) };
    MOVE.set(Some(dst.clone()));
    let result = rename_to(&file, &dst.join("doc"), true);
    assert!(MOVE.take().is_none());
    assert_eq!(result, Ok(()));
    assert_eq!(fs::read(moved.join("doc"))?, b"ours");
    assert_eq!(file.storage().own_name(), Some(moved.join("doc")));
    if !delete {
        fs::write(&next, "old")?;
        assert_eq!(rename_to(&file, &next, true), Ok(()));
        assert_eq!(fs::read(next)?, b"ours");
    }
    drop(file);
    assert!(!moved.join("doc").try_exists()?);
    assert_eq!(fs::read_to_string(dst.join("doc"))?, if same { "ours" } else { "newest" });
    if linked {
        assert_eq!(fs::read(alias)?, b"ours");
    }
    fs::remove_dir_all(root)
}

#[test]
fn reuse_handle() -> io::Result<()> {
    for (linked, same) in [(false, false), (true, false), (true, true)] {
        follow_handle(linked, same, false)?;
    }
    Ok(())
}

#[test]
fn close_handle() -> io::Result<()> {
    for (linked, same) in [(false, false), (true, false), (true, true)] {
        follow_handle(linked, same, true)?;
    }
    Ok(())
}

// Swap/rename_across。父目录在打开前就换了，同名文件不能冒充源，交回上层重认。
#[test]
fn stale_source() -> io::Result<()> {
    let root = empty_folder("last-stale");
    let [src, to, kept] = ["src", "doc", "kept"].map(|name| root.join(name));
    fs::create_dir(&src)?;
    let from = src.join("tmp");
    fs::write(&from, "ours")?;
    fs::write(&to, "old")?;
    let file = fs::File::open(&from)?;
    let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
    let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
    let onto = Onto::File(Target::of(Metadata::direct(&to)?));
    fs::rename(&src, &kept)?;
    fs::create_dir(&src)?;
    fs::write(&from, "other")?;
    let untold = Untold::new(Some(DELETE)).given(Duration::from_secs(60));
    let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || None };
    assert_eq!(rename(who, &from, &to, onto)?, None);
    assert_eq!(fs::read(&from)?, b"other");
    assert_eq!(fs::read(&to)?, b"old");
    assert_eq!(fs::read(kept.join("tmp"))?, b"ours");
    fs::remove_dir_all(root)
}
