// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 link_then_rename、Swap/open、create、delete。Apple openat(2)、link(2)、rename(2)。
//! 打开和记名之间调换目录。另一个同名硬链接能对上文件号，不能替代打开时的那个名字。
use super::*;
use base_nt::file::{Open, Want, DELETE};
use std::{cell::Cell, fs, path::PathBuf};

thread_local! {
    static SHIFT: Cell<Option<(PathBuf, bool)>> = const { Cell::new(None) };
}

/// 只做本线程事先排好的文件操作，不回调程序。
pub(in crate::files) fn shift() -> io::Result<()> {
    let Some((root, late)) = SHIFT.take() else { return Ok(()) };
    if late {
        fs::hard_link(root.join("src/doc"), root.join("other/doc"))?;
    }
    fs::rename(root.join("src"), root.join("moved"))?;
    fs::rename(root.join("other"), root.join("src"))
}

fn how() -> Open {
    Open { access: DELETE | FILE_WRITE_DATA, keeps_position: true, want: Want::File, share: 7, mode: 0x20 }
}

#[derive(Clone, Copy, Debug)]
enum Start {
    Existing,
    LateLink,
    Create,
}

fn exercise(start: Start) -> io::Result<()> {
    let mut wrong = Vec::new();
    for direct in [true, false] {
        for remove in [true, false] {
            let root = empty_folder(&format!("parent-{start:?}-{direct}-{remove}"));
            let [src, other, moved, next] = ["src", "other", "moved/doc", "next"].map(|p| root.join(p));
            fs::create_dir(&src)?;
            fs::create_dir(&other)?;
            let doc = src.join("doc");
            if !matches!(start, Start::Create) {
                fs::write(&doc, "draft")?;
            }
            if matches!(start, Start::Existing) {
                fs::hard_link(&doc, other.join("doc"))?;
            }
            SHIFT.set(Some((root.clone(), !matches!(start, Start::Existing))));
            let file = if matches!(start, Start::Create) {
                make((&src, direct), "doc", false, how(), remove, 0).map(Some)
            } else {
                open_existing(&Found::at(doc.clone(), false, direct)?, how(), false, remove)
            };
            assert!(SHIFT.take().is_none());
            let file = file.map_err(|s| io::Error::other(format!("{s:?}")))?.ok_or(io::ErrorKind::NotFound)?;
            let named = file.storage().own_name();
            let correct = named.as_ref() == Some(&moved);
            let result = if remove { Ok(()) } else { rename_to(&file, &next, false) };
            drop(file);
            let left = [doc.try_exists()?, moved.try_exists()?, next.try_exists()?];
            if !correct || result.is_err() || left != [true, false, !remove] {
                wrong.push((direct, remove, correct, result, left));
            } else {
                assert_eq!(identity(&doc)?.1, if remove { 1 } else { 2 });
                assert_eq!(fs::read_to_string(&doc)?, if matches!(start, Start::Create) { "" } else { "draft" });
                if !remove {
                    assert_eq!(identity(&doc)?, identity(&next)?);
                }
            }
            fs::remove_dir_all(root)?;
        }
    }
    eprintln!("{start:?} 4 组，错 {} 组 {wrong:?}", wrong.len());
    assert!(wrong.is_empty());
    Ok(())
}

#[test]
fn existing() -> io::Result<()> {
    exercise(Start::Existing)
}

#[test]
fn late_link() -> io::Result<()> {
    exercise(Start::LateLink)
}

#[test]
fn create() -> io::Result<()> {
    exercise(Start::Create)
}

/// ADR 0254。查名、打开和关掉，另量建临时文件、关掉即删。
#[test]
#[ignore = "手动量打开和新建的时间"]
fn cost() -> io::Result<()> {
    let root = empty_folder("open-parent-cost");
    let doc = root.join("doc");
    fs::write(&doc, "draft")?;
    for create in [false, true] {
        let mut times = Vec::new();
        for _ in 0..9 {
            let start = std::time::Instant::now();
            for _ in 0..300 {
                if create {
                    make((&root, true), "tmp", false, how(), true, 0)
                        .map_err(|s| io::Error::other(format!("{s:?}")))?;
                } else {
                    let found = Found::at(doc.clone(), false, true)?;
                    open_existing(&found, how(), false, false)
                        .map_err(|s| io::Error::other(format!("{s:?}")))?
                        .ok_or(io::ErrorKind::NotFound)?;
                }
            }
            times.push(start.elapsed().as_nanos() / 300);
        }
        times.sort_unstable();
        eprintln!("新建关时删={create} 每次纳秒 {times:?}");
    }
    fs::remove_dir_all(root)
}

/// Linkroot/whole_delete_read_only_link，微软 Symbolic Link Effects on File System Functions。
/// 经链接开那头与打开链接自己，换入目录的同名项都应保留。用普通盘符和环境盘符走完整查找。
#[test]
fn through_link_or_itself() -> io::Result<()> {
    use std::os::unix::fs::symlink;
    for fenced in [true, false] {
        for itself in [true, false] {
            let root = empty_folder(&format!("parent-sym-{fenced}-{itself}"));
            let drives = Drives::default();
            if fenced {
                drives.give(root.clone(), root.join("none"));
            } else {
                drives.set(b'C', root.clone());
            }
            fs::create_dir(root.join("src"))?;
            fs::create_dir(root.join("other"))?;
            fs::write(root.join("target"), "ours")?;
            symlink("src", root.join("via"))?;
            let doc = root.join("src/doc");
            if itself {
                symlink("../target", &doc)?;
                symlink("../target", root.join("other/doc"))?;
            } else {
                fs::hard_link(root.join("target"), &doc)?;
                fs::hard_link(&doc, root.join("other/doc"))?;
                symlink("via/doc", root.join("link"))?;
            }
            let path = dos(if itself { r"C:\via\doc" } else { r"C:\link" });
            SHIFT.set(Some((root.clone(), false)));
            let file = open_once(&drives, (&path).into(), how(), itself, true)
                .map_err(|s| io::Error::other(format!("{s:?}")))?
                .ok_or(io::ErrorKind::NotFound)?;
            assert!(SHIFT.take().is_none());
            assert_eq!(file.storage().own_name(), Some(root.join("moved/doc")));
            drop(file);
            assert_eq!(fs::read(&doc)?, b"ours");
            assert_eq!(doc.is_symlink(), itself);
            assert_eq!(fs::read(root.join("target"))?, b"ours");
            assert_eq!(root.join("moved").read_dir()?.count(), 0);
            fs::remove_dir_all(root)?;
        }
    }
    Ok(())
}

/// link_then_rename：换来的名字已经开着。两把句柄分别改名，不能合并成一笔。
#[test]
fn two_handles() -> io::Result<()> {
    let root = empty_folder("parent-both");
    fs::create_dir(root.join("src"))?;
    fs::create_dir(root.join("other"))?;
    let [a, b, x, y] = ["src/doc", "other/doc", "a", "b"].map(|s| root.join(s));
    fs::write(&a, "ours")?;
    fs::hard_link(&a, &b)?;
    let open = |path| -> io::Result<_> {
        open_existing(&Found::at(path, false, true)?, how(), false, false)
            .map_err(|s| io::Error::other(format!("{s:?}")))?
            .ok_or(io::ErrorKind::NotFound.into())
    };
    let other = open(b)?;
    SHIFT.set(Some((root.clone(), false)));
    let first = open(a.clone())?;
    assert!(SHIFT.take().is_none());
    assert_eq!(rename_to(&first, &x, false), Ok(()));
    assert!(a.try_exists()? && !root.join("moved/doc").try_exists()?);
    assert_eq!(rename_to(&other, &y, false), Ok(()));
    drop((other, first));
    assert!(!a.try_exists()?);
    assert_eq!(identity(&x)?, identity(&y)?);
    assert_eq!(identity(&x)?.1, 2);
    fs::remove_dir_all(root)
}

/// moves 规矩 5 的快速删除。用和 an_untold_open_still_hears_of_renames 一样的办法
/// 放宽计时，让目录在登记完、关句柄前换掉。普通新稿与另一个硬链接都要保留。
#[test]
fn just_opened() -> io::Result<()> {
    quick_close(true, true)
}

/// 模拟复制目录描述符失败。不能再按原路径直接删。
#[test]
fn directory_unavailable() -> io::Result<()> {
    quick_close(false, true)
}

/// Server 2025 的 deleting.c。拿到句柄后才要求删除。
#[test]
fn disposition() -> io::Result<()> {
    quick_close(true, false)
}

fn quick_close(keep: bool, on_close: bool) -> io::Result<()> {
    let mut wrong = Vec::new();
    for create in [false, true] {
        for alias in [false, true] {
            let root = empty_folder(&format!("parent-quick-{keep}-{on_close}-{create}-{alias}"));
            let [src, other, moved] = ["src", "other", "moved/doc"].map(|s| root.join(s));
            fs::create_dir(&src)?;
            fs::create_dir(&other)?;
            let doc = src.join("doc");
            let quick = Open { access: DELETE | base_nt::file::SYNCHRONIZE, ..how() };
            let file = if create {
                make((&src, true), "doc", false, quick, on_close, 0).map(Some)
            } else {
                fs::write(&doc, "ours")?;
                open_existing(&Found::at(doc.clone(), false, true)?, quick, false, on_close)
            };
            let mut mac =
                file.map_err(|s| io::Error::other(format!("{s:?}")))?.ok_or(io::ErrorKind::NotFound)?.into_storage();
            if alias {
                fs::hard_link(&doc, other.join("doc"))?;
            } else {
                fs::write(other.join("doc"), "new")?;
            }
            let expected = fs::read(other.join("doc"))?;
            SHIFT.set(Some((root.clone(), false)));
            shift()?;
            let saved = std::mem::replace(&mut mac.untold, moves::Untold::new(None));
            let saved = if keep { saved } else { saved.within(None) };
            mac.untold = saved.given(std::time::Duration::from_secs(10));
            assert!(mac.untold.still());
            if !on_close {
                assert_eq!(mac.dispose(super::DELETE), Ok(()));
            }
            drop(mac);
            let result = (fs::read(&doc).ok(), moved.try_exists()?);
            if result != (Some(expected), false) {
                wrong.push((create, alias, result));
            }
            fs::remove_dir_all(root)?;
        }
    }
    eprintln!("留目录={keep} 关时删={on_close} 4 组，错 {} 组 {wrong:?}", wrong.len());
    assert!(wrong.is_empty());
    Ok(())
}
