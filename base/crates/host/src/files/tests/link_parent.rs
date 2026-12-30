// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 Swap/hard_link、link_then_rename 和 Apple linkat(2)。
//! 在建链接前后按本线程预排换目录，不在文件锁内回调。
use super::*;
use std::{cell::Cell, fs, path::PathBuf};

thread_local! {
    static NEW_DRAFT: Cell<bool> = const { Cell::new(false) };
    static SHIFT: Cell<Option<(PathBuf, bool)>> = const { Cell::new(None) };
}

pub(in crate::files) fn shift(after: bool) -> io::Result<()> {
    let Some((dir, late)) = SHIFT.take() else { return Ok(()) };
    if after != late {
        SHIFT.set(Some((dir, late)));
        return Ok(());
    }
    fs::rename(&dir, dir.with_file_name("moved"))?;
    if NEW_DRAFT.replace(false) {
        let moved = dir.with_file_name("moved");
        fs::rename(moved.join("new"), moved.join("doc"))?;
    }
    fs::rename(dir.with_file_name("other"), dir)
}

#[derive(Clone, Copy, Debug)]
enum Side {
    Source,
    Target,
    Both,
}

fn exercise(side: Side, late: bool, replace: bool, alias: bool, delete: bool) -> io::Result<bool> {
    let root = empty_folder(&format!("link-parent-{side:?}-{late}-{replace}-{alias}-{delete}"));
    let [src, dst, other, moved, next] = ["src", "dst", "other", "moved", "next"].map(|s| root.join(s));
    for dir in [&src, &dst, &other] {
        fs::create_dir(dir)?;
    }
    let (to, change, actual, original) = match side {
        Side::Both => (&src, &src, &moved, &moved),
        Side::Source => (&dst, &src, &dst, &moved),
        Side::Target => (&dst, &dst, &moved, &src),
    };
    let from = src.join("tmp");
    fs::write(&from, "ours")?;
    if replace {
        fs::write(to.join("doc"), "old")?;
    }
    if alias {
        fs::hard_link(&from, other.join("tmp"))?;
    } else {
        fs::write(other.join("tmp"), "other")?;
    }
    // 换进来的目录自己就有两个名字。不能把其中之一当作刚才建错的链接撤掉。
    fs::hard_link(other.join("tmp"), other.join("doc"))?;
    let ours = identity(&from)?.0;
    let theirs = identity(&other.join("tmp"))?.0;
    let file = if delete { opened_to_go(fs::File::open(&from)?.into(), &from) } else { opened(&from) };
    SHIFT.set(Some((change.clone(), late)));
    let result = link(&file, target_at(&to.join("doc")), LinkHow { replace, ..LinkHow::default() });
    let ran = SHIFT.take().is_none();
    let own = file.storage().own_name();
    let again = if delete { Ok(()) } else { rename_to(&file, &next, false) };
    drop(file);
    let id = |path: &std::path::Path| identity(path).ok().map(|pair| pair.0);
    let kept = [id(&change.join("tmp")), id(&change.join("doc"))];
    let ok = ran
        && result.is_ok()
        && own == Some(original.join("tmp"))
        && again.is_ok()
        && kept == [Some(theirs); 2]
        && id(&actual.join("doc")) == Some(ours)
        && id(&next) == (!delete).then_some(ours)
        && !original.join("tmp").try_exists()?
        && change.read_dir()?.count() == 2
        && actual.read_dir()?.count() == 1;
    if !ok {
        eprintln!("{side:?} 后换={late} 覆盖={replace} 同号={alias} 关删={delete} 建={result:?} 原名={own:?} 再改={again:?} 邻居={kept:?} 应留={theirs:?}");
    }
    fs::remove_dir_all(root)?;
    Ok(ok)
}

fn run(side: Side, late: bool) -> io::Result<()> {
    let mut wrong = 0;
    for replace in [false, true] {
        for alias in [false, true] {
            for delete in [false, true] {
                wrong += usize::from(!exercise(side, late, replace, alias, delete)?);
            }
        }
    }
    eprintln!("{side:?} 后换={late} 8 组，错 {wrong} 组");
    assert_eq!(wrong, 0);
    Ok(())
}

#[test]
fn both_after() -> io::Result<()> {
    run(Side::Both, true)
}
#[test]
fn both_before() -> io::Result<()> {
    run(Side::Both, false)
}
#[test]
fn source_after() -> io::Result<()> {
    run(Side::Source, true)
}
#[test]
fn source_before() -> io::Result<()> {
    run(Side::Source, false)
}
#[test]
fn target_after() -> io::Result<()> {
    run(Side::Target, true)
}
#[test]
fn target_before() -> io::Result<()> {
    run(Side::Target, false)
}

/// dispose2_link_a。另一把句柄开的名字不在源目录。原路径和新路径上同号，关时也只能删原来那一项。
#[test]
fn another_open() -> io::Result<()> {
    let root = empty_folder("link-other-open");
    let [src, dst, other, moved, doc] = ["tmp", "dst", "other", "moved", "doc"].map(|s| root.join(s));
    fs::write(&src, "ours")?;
    for dir in [&dst, &other] {
        fs::create_dir(dir)?;
        fs::hard_link(&src, dir.join("alias"))?;
    }
    let source = opened(&src);
    let alias = dst.join("alias");
    let peer = opened_to_go(fs::File::open(&alias)?.into(), &alias);
    SHIFT.set(Some((dst.clone(), true)));
    assert_eq!(link(&source, target_at(&doc), LinkHow::default()), Ok(()));
    assert!(SHIFT.take().is_none());
    assert_eq!(peer.storage().own_name(), Some(moved.join("alias")));
    drop((peer, source));
    assert!(!moved.join("alias").try_exists()?);
    assert_eq!(identity(&alias)?, (identity(&src)?.0, 3));
    assert_eq!(identity(&doc)?, identity(&src)?);
    fs::remove_dir_all(root)
}

/// link2_ex_readonly_target。建好临时名后换目录，原目录里又换成只读稿。
/// 重试不能改去替换邻居的可写稿。明确要求忽略只读后，再用原句柄能换。
#[test]
fn retry_in_moved_folder() -> io::Result<()> {
    let root = empty_folder("link-retry-parent");
    let [src, dst, other, moved] = ["tmp", "dst", "other", "moved"].map(|s| root.join(s));
    fs::write(&src, "ours")?;
    fs::create_dir(&dst)?;
    fs::create_dir(&other)?;
    fs::write(dst.join("doc"), "old")?;
    fs::write(other.join("doc"), "other")?;
    let draft = dst.join("new");
    fs::write(&draft, "new")?;
    let mut mode = draft.metadata()?.permissions();
    mode.set_readonly(true);
    fs::set_permissions(draft, mode)?;
    let source = opened(&src);
    SHIFT.set(Some((dst.clone(), true)));
    NEW_DRAFT.set(true);
    assert_eq!(replace_doc(&source, target_at(&dst.join("doc")), true, 1), Err(Status::ACCESS_DENIED));
    assert!(SHIFT.take().is_none() && !NEW_DRAFT.get());
    assert_eq!(fs::read(moved.join("doc"))?, b"new");
    assert_eq!(moved.read_dir()?.count(), 1);
    assert_eq!(identity(&src)?.1, 1);
    assert_eq!(replace_doc(&source, target_at(&moved.join("doc")), true, 0x41), Ok(()));
    drop(source);
    assert_eq!(fs::read(dst.join("doc"))?, b"other");
    assert_eq!(identity(&moved.join("doc"))?, identity(&src)?);
    fs::remove_dir_all(root)
}

/// ADR 0251。用打开的目录留记号，列目录仍能读到系统位。先换入同名空目录则不得在里面建名。
#[test]
fn folder_and_attributes() -> io::Result<()> {
    use crate::winmeta::{lookup, Identity, Where};
    use base_nt::file::SetBasic;
    let root = empty_folder("link-record-parent");
    let [src, dst, other, moved] = ["tmp", "dst", "other", "moved"].map(|s| root.join(s));
    fs::write(&src, "ours")?;
    fs::create_dir(&dst)?;
    fs::create_dir(&other)?;
    let source = opened(&src);
    assert_eq!(source.storage().set_basic(SetBasic { attributes: Some(4), ..SetBasic::default() }), Ok(()));
    let (mut place, folder) = target_at(&dst.join("doc")).settled();
    SHIFT.set(Some((dst.clone(), false)));
    shift(false)?;
    assert_eq!(place.hold_target_folder(folder), Ok(false));
    assert_eq!(dst.read_dir()?.count(), 0);
    assert_eq!(link(&source, target_at(&moved.join("doc")), LinkHow::default()), Ok(()));
    drop(source);
    for (dir, expected) in [(&dst, false), (&moved, true)] {
        let id = Identity::of_stat(&Metadata::direct(dir)?.0);
        assert_eq!(lookup(Where::Direct(dir), id).1, expected);
    }
    let doc = Found::at(moved.join("doc"), true, false)?;
    assert_eq!(basic_information(&doc)[32] & 4, 4);
    fs::remove_dir_all(root)
}

#[test]
#[ignore = "实盘量整路径建硬链接"]
fn elapsed() -> io::Result<()> {
    let root = empty_folder("link-parent-time");
    let from = root.join("tmp");
    fs::write(&from, "ours")?;
    let file = opened(&from);
    for replace in [false, true] {
        let paths: Vec<_> = (0..100).map(|n| root.join(format!("doc{n}"))).collect();
        let mut samples = Vec::new();
        for _ in 0..7 {
            if replace {
                for p in &paths {
                    fs::write(p, "old")?;
                }
            }
            let now = std::time::Instant::now();
            for p in &paths {
                assert_eq!(link(&file, target_at(p), LinkHow { replace, ..LinkHow::default() }), Ok(()));
            }
            samples.push(now.elapsed().as_nanos() / paths.len() as u128);
            for p in &paths {
                fs::remove_file(p)?;
            }
        }
        samples.sort_unstable();
        eprintln!("覆盖={replace} 每次 {} 纳秒 {samples:?}", samples[3]);
    }
    drop(file);
    fs::remove_dir_all(root)
}
