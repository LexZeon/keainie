// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 Rename/open_1、link_open_target_replace、dispose2_target_simple_replace、
//! link_pending_target_replace。按 Apple rename(2) 在查占用期间换走父目录或末段，查完原样放回。
use super::*;
use std::{cell::Cell, fs, path::PathBuf};

thread_local! {
    static NEXT: Cell<Option<PathBuf>> = const { Cell::new(None) };
    static EXCHANGES: Cell<usize> = const { Cell::new(0) };
    static RESTORED: Cell<bool> = const { Cell::new(false) };
}

pub(in crate::files) struct Swap(PathBuf);

pub(in crate::files) fn swap() -> io::Result<Option<Swap>> {
    let Some(path) = NEXT.take() else { return Ok(None) };
    fs::rename(&path, path.with_file_name("moved"))?;
    fs::rename(path.with_file_name("other"), &path)?;
    Ok(Some(Swap(path)))
}

impl Drop for Swap {
    fn drop(&mut self) {
        let path = &self.0;
        RESTORED.set(
            fs::rename(path, path.with_file_name("other"))
                .and_then(|()| fs::rename(path.with_file_name("moved"), path))
                .is_ok(),
        );
    }
}

#[derive(Debug, Clone, Copy)]
enum Held {
    Read,
    Posix,
    Named,
    Pending,
    Shared,
    SharedPending,
}

fn reader(path: &std::path::Path, share: u32) -> io::Result<File<MacFile>> {
    let how = base_nt::file::Open {
        access: FILE_READ_DATA | 0x10_0000,
        keeps_position: true,
        want: base_nt::file::Want::File,
        share,
        mode: 0x20,
    };
    open_found(&Found::at(path.to_path_buf(), true, false)?, how).map_err(|e| io::Error::other(format!("{e:?}")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChangeAt {
    Parent,
    Leaf,
    Late,
}

// SV/other_open_name_covered、that_open_name_covered：同一文件的两个名字，
// 在查完占用到最后一次核对之间把开着的那一个移到目标名。三次改名都改到空名。
pub(in crate::files) fn exchange(to: &std::path::Path) -> io::Result<()> {
    if let Some(left) = EXCHANGES.get().checked_sub(1) {
        EXCHANGES.set(left);
        let other = to.with_file_name("other");
        let moved = to.with_file_name("moved");
        fs::rename(to, &moved)?;
        fs::rename(&other, to)?;
        fs::rename(&moved, other)?;
    }
    Ok(())
}

fn check(held: Held, link: bool, alias: bool, neighbor: bool, step: ChangeAt) -> io::Result<bool> {
    let case = format!("cover-check-{step:?}-{held:?}-{link}-{alias}-{neighbor}");
    let root = empty_folder(&case);
    let [tmp, dst, other, retry] = ["tmp", "dst", "other", "retry"].map(|name| root.join(name));
    fs::create_dir(&dst)?;
    fs::create_dir(&other)?;
    let doc = dst.join("doc");
    let second = if step == ChangeAt::Parent { other.join("doc") } else { dst.join("other") };
    fs::write(&tmp, "ours")?;
    fs::write(&doc, "old")?;
    if alias {
        fs::hard_link(&doc, &second)?;
    } else {
        fs::write(&second, "other")?;
    }
    let (original, old, adjacent) = (Some(identity(&tmp)?.0), Some(identity(&doc)?.0), Some(identity(&second)?.0));
    let source = opened(&tmp);
    let target = target_at(&doc);
    let path = if neighbor { &second } else { &doc };
    let pending = matches!(held, Held::Pending | Held::SharedPending);
    let mut remote = None;
    let opened_here = match held {
        Held::Read | Held::Posix => Some(reader(path, 7)?),
        Held::Named | Held::Pending => {
            let file = opened(path);
            if pending {
                assert_eq!(file.storage().dispose(DELETE), Ok(()));
            }
            Some(file)
        }
        Held::Shared | Held::SharedPending => {
            let far = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
            let note = name_of(path);
            let slot = far.opens_put(note.id, note.name).ok_or_else(|| io::Error::other("没有空位"))?;
            if pending {
                assert!(far.going_put(&note));
            }
            remote = Some((far, note, slot));
            None
        }
    };
    match step {
        ChangeAt::Parent => NEXT.set(Some(dst.clone())),
        ChangeAt::Leaf => NEXT.set(Some(doc.clone())),
        ChangeAt::Late => EXCHANGES.set(1),
    }
    RESTORED.set(false);
    // Rename/open_3 和 link2_ex_open_target_posix：允许共享删除时可以覆盖，旧句柄照常读。
    let posix = matches!(held, Held::Posix);
    let allowed = neighbor && step != ChangeAt::Late || posix;
    let result = replace_doc(&source, target, link, if posix { 3 } else { 1 });
    assert_eq!(RESTORED.get(), step != ChangeAt::Late);
    assert!(NEXT.take().is_none() && EXCHANGES.take() == 0, "{case} 未换名");
    let expected = if allowed {
        Ok(())
    } else if pending {
        Err(Status::DELETE_PENDING)
    } else {
        Err(Status::ACCESS_DENIED)
    };
    let read = |p: &std::path::Path| fs::read_to_string(p).ok();
    let id = |p: &std::path::Path| identity(p).ok().map(|pair| pair.0);
    let mut ok = result == expected
        && id(&second) == adjacent
        && read(&second).as_deref() == Some(if alias { "old" } else { "other" })
        && id(&doc) == if allowed { original } else { old }
        && read(&doc).as_deref() == Some(if allowed { "ours" } else { "old" })
        && id(&tmp) == if link || !allowed { original } else { None }
        && dst.read_dir()?.count() == 1 + usize::from(step != ChangeAt::Parent)
        && other.read_dir()?.count() == usize::from(step == ChangeAt::Parent);
    if let Some((far, note, slot)) = remote {
        if pending {
            far.going_drop(&note);
        }
        far.opens_take(slot);
    }
    if let Some(file) = opened_here {
        if matches!(held, Held::Read | Held::Posix) {
            use std::os::unix::fs::FileExt;
            let mut bytes = [0; 3];
            fs::File::from(file.storage().fd.try_clone()?).read_exact_at(&mut bytes, 0)?;
            ok &= &bytes == if neighbor && !alias { b"oth" } else { b"old" };
        }
        if pending {
            ok &= file.storage().dispose(Dispose { delete: false, ..DELETE }) == Ok(());
        }
        drop(file);
    }
    let before = (read(&tmp), read(&doc), read(&second));
    let again = rename_to(&source, &retry, false);
    drop(source);
    ok &= again.is_ok()
        && id(&retry) == original
        && read(&retry).as_deref() == Some("ours")
        && id(&second) == adjacent
        && id(&doc)
            == if !allowed {
                old
            } else if link {
                original
            } else {
                None
            };
    if !ok {
        eprintln!("{case} 答={result:?} 应答={expected:?} 源、目标、邻居={before:?} 再改={again:?}");
    }
    fs::remove_dir_all(root)?;
    Ok(ok)
}

fn cases(step: ChangeAt, holds: &[Held]) -> io::Result<()> {
    let mut wrong = 0;
    for &held in holds {
        let (mut count, mut failed) = (0, 0);
        for link in [false, true] {
            for alias in [false, true] {
                for neighbor in [false, true] {
                    if step == ChangeAt::Late && !(alias && neighbor) {
                        continue;
                    }
                    count += 1;
                    failed += usize::from(!check(held, link, alias, neighbor, step)?);
                }
            }
        }
        eprintln!("{step:?} {held:?} 共 {count} 组，错 {failed} 组");
        wrong += failed;
    }
    assert_eq!(wrong, 0);
    Ok(())
}

const HOLDS: &[Held] = &[Held::Read, Held::Named, Held::Pending, Held::Shared, Held::SharedPending, Held::Posix];

#[test]
fn leaf() -> io::Result<()> {
    cases(ChangeAt::Leaf, HOLDS)
}

#[test]
fn late() -> io::Result<()> {
    cases(ChangeAt::Late, HOLDS)
}

// 同 a_folder_takes_the_name_of_a_file。目录替文件会先把旧件移走，
// 拒绝时目录里的东西和旧件的两个名字都得在，解除占用后要能从原句柄再改。
#[test]
fn folder() -> io::Result<()> {
    let root = empty_folder("cover-check-folder");
    let [src, doc, other] = ["src", "doc", "other"].map(|p| root.join(p));
    fs::create_dir(&src)?;
    fs::write(src.join("note"), "ours")?;
    fs::write(&doc, "old")?;
    fs::hard_link(&doc, &other)?;
    let old = identity(&doc)?;
    let source = opened(&src);
    let held = reader(&other, 7)?;
    EXCHANGES.set(1);
    assert_eq!(rename_to(&source, &doc, true), Err(Status::ACCESS_DENIED));
    assert_eq!(EXCHANGES.take(), 0);
    assert_eq!(identity(&doc)?, old);
    assert_eq!(identity(&other)?, old);
    assert_eq!(fs::read(src.join("note"))?, b"ours");
    assert_eq!(root.read_dir()?.count(), 3);
    drop(held);
    assert_eq!(rename_to(&source, &doc, true), Ok(()));
    drop(source);
    assert_eq!(fs::read(doc.join("note"))?, b"ours");
    assert_eq!(fs::read(&other)?, b"old");
    assert_eq!(root.read_dir()?.count(), 2);
    fs::remove_dir_all(root)
}

// ADR 0375、replace_retry：每次换名都要重认，不能拿着锁等下去。
// 没有任何占用，试出最后一次能改成、用完次数不能动，以及 POSIX 共享是否放掉。
#[test]
fn limit() -> io::Result<()> {
    for link in [false, true] {
        for flags in [1, 3] {
            for turns in [NAME_ATTEMPTS - 1, NAME_ATTEMPTS] {
                let root = empty_folder("cover-check-limit");
                let [tmp, doc, other] = ["tmp", "doc", "other"].map(|p| root.join(p));
                fs::write(&tmp, "ours")?;
                fs::write(&doc, "old")?;
                fs::hard_link(&doc, &other)?;
                let old = identity(&doc)?;
                let source = opened(&tmp);
                let save = || replace_doc(&source, target_at(&doc), link, flags);
                EXCHANGES.set(turns);
                let first = save();
                assert_eq!(EXCHANGES.take(), 0);
                assert!(!shares().contains_key(&old.0));
                if turns == NAME_ATTEMPTS {
                    assert_eq!(first, Err(Status::ACCESS_DENIED));
                    assert_eq!(identity(&doc)?, old);
                    assert_eq!(identity(&other)?, old);
                    assert_eq!(fs::read(&tmp)?, b"ours");
                    assert_eq!(root.read_dir()?.count(), 3);
                    assert_eq!(save(), Ok(()));
                } else {
                    assert_eq!(first, Ok(()));
                }
                drop(source);
                assert_eq!(fs::read(&doc)?, b"ours");
                assert_eq!(fs::read(&other)?, b"old");
                assert_eq!(identity(&other)?, (old.0, 1));
                assert_eq!(tmp.try_exists()?, link);
                assert_eq!(root.read_dir()?.count(), 2 + usize::from(link));
                fs::remove_dir_all(root)?;
            }
        }
    }
    Ok(())
}

#[test]
fn read() -> io::Result<()> {
    cases(ChangeAt::Parent, &[Held::Read])
}

#[test]
fn posix() -> io::Result<()> {
    cases(ChangeAt::Parent, &[Held::Posix])
}

#[test]
fn named() -> io::Result<()> {
    cases(ChangeAt::Parent, &[Held::Named])
}

#[test]
fn pending() -> io::Result<()> {
    cases(ChangeAt::Parent, &[Held::Pending])
}

#[test]
fn shared() -> io::Result<()> {
    cases(ChangeAt::Parent, &[Held::Shared])
}

#[test]
fn shared_pending() -> io::Result<()> {
    cases(ChangeAt::Parent, &[Held::SharedPending])
}

/// CreateFileW 的 FILE_SHARE_DELETE。只用输出文件，不发打印任务。选好位置后，
/// 邻居不共享删除不应拦住保存，原件不共享时要保住原稿，撤掉占用后还能再存。
#[test]
fn output() -> io::Result<()> {
    use std::io::Write;
    let mut wrong = 0;
    for pending in [false, true] {
        for neighbor in [false, true] {
            let root = empty_folder("cover-check-output");
            let [dst, other] = ["dst", "other"].map(|name| root.join(name));
            fs::create_dir(&dst)?;
            fs::create_dir(&other)?;
            let doc = dst.join("doc");
            let second = other.join("doc");
            fs::write(&doc, "old")?;
            fs::write(&second, "other")?;
            let file = output::Output::new(doc.clone())?;
            let path = if neighbor { &second } else { &doc };
            let held = if pending {
                let f = opened(path);
                assert_eq!(f.storage().dispose(DELETE), Ok(()));
                f
            } else {
                reader(path, 3)?
            };
            NEXT.set(Some(dst.clone()));
            RESTORED.set(false);
            let saved = file.save(|f| f.write_all(b"ours")).map_err(|e| e.kind());
            assert!(RESTORED.get() && NEXT.take().is_none());
            let cancelled = !pending || held.storage().dispose(Dispose { delete: false, ..DELETE }) == Ok(());
            drop(held);
            let text = fs::read_to_string(&doc)?;
            if !cancelled
                || saved != if neighbor { Ok(()) } else { Err(io::ErrorKind::PermissionDenied) }
                || text != if neighbor { "ours" } else { "old" }
            {
                wrong += 1;
                eprintln!("输出 待删={pending} 邻居={neighbor} 答={saved:?} 正文={text}");
            }
            assert_eq!(dst.read_dir()?.count(), 1);
            assert_eq!(other.read_dir()?.count(), 1);
            output::Output::new(doc.clone())?.save(|f| f.write_all(b"retry"))?;
            assert_eq!(fs::read_to_string(&doc)?, "retry");
            assert_eq!(fs::read_to_string(&second)?, "other");
            fs::remove_dir_all(root)?;
        }
    }
    eprintln!("输出共 4 组，错 {wrong} 组");
    assert_eq!(wrong, 0);
    Ok(())
}
