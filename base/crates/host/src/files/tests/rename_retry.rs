// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 Swap/rename_across、Rename/there_1、readonly_1、open_1、open_no_delete_3。
//! 用 Apple rename(2) 在重查目标前、查到后或最后核对前调换目录。只按预排做，不在锁内回调。
use super::*;
use std::{cell::Cell, fs, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::files) enum At {
    BeforeHold,
    BeforeSharing,
    AfterLookup,
    Replace,
}

thread_local! {
    static SHIFT: Cell<Option<(PathBuf, At)>> = const { Cell::new(None) };
}

pub(in crate::files) fn shift(step: At) -> io::Result<()> {
    let Some((dir, at)) = SHIFT.take() else { return Ok(()) };
    if at != step {
        SHIFT.set(Some((dir, at)));
        return Ok(());
    }
    if step == At::Replace {
        fs::rename(dir.join("next"), dir.join("doc"))?;
    }
    fs::rename(&dir, dir.with_file_name("moved"))?;
    fs::rename(dir.with_file_name("other"), dir)
}

#[derive(Clone, Copy, Debug)]
enum Draft {
    Plain,
    Protected,
    Open(u32),
    LinkOpen,
}

fn exercise(step: At, same: bool, alias: bool, flags: u32, draft: Draft) -> io::Result<bool> {
    use base_nt::file::{Open, Want};
    use std::os::unix::fs::FileExt;
    let case = format!("rename-parent-{step:?}-{same}-{alias}-{flags}-{draft:?}");
    let root = empty_folder(&case);
    let [dst, other, moved, backup, last] = ["dst", "other", "moved", "bak", "last"].map(|p| root.join(p));
    fs::create_dir(&dst)?;
    fs::create_dir(&other)?;
    let tmp = if same { &dst } else { &root }.join("tmp");
    let doc = dst.join("doc");
    let next = dst.join("next");
    fs::write(&tmp, "ours")?;
    fs::write(&doc, "old")?;
    fs::hard_link(&doc, &backup)?;
    if alias {
        fs::hard_link(&doc, other.join("doc"))?;
    } else {
        fs::write(other.join("doc"), "unrelated")?;
    }
    fs::write(other.join("tmp"), "other")?;
    let neighbor = identity(&other.join("doc"))?.0;
    let original = identity(&tmp)?.0;
    let old = identity(&backup)?.0;
    let source = opened(&tmp);
    if step == At::Replace {
        fs::write(&next, "next")?;
    }
    let held = match draft {
        Draft::Plain => None,
        Draft::Protected => {
            let mut mode = next.metadata()?.permissions();
            mode.set_readonly(true);
            fs::set_permissions(&next, mode)?;
            None
        }
        Draft::Open(_) | Draft::LinkOpen => {
            let share = if let Draft::Open(share) = draft { share } else { 7 };
            let open =
                Open { access: FILE_READ_DATA | 0x10_0000, keeps_position: true, want: Want::File, share, mode: 0x20 };
            let path = if step == At::BeforeSharing { doc.clone() } else { next };
            Some(open_found(&Found::at(path, true, false)?, open).map_err(|e| io::Error::other(format!("{e:?}")))?)
        }
    };
    let expected = match draft {
        Draft::Open(3) if flags == 3 => Err(Status::SHARING_VIOLATION),
        Draft::Open(_) | Draft::LinkOpen | Draft::Protected if flags == 1 => Err(Status::ACCESS_DENIED),
        _ if step == At::BeforeHold => Err(Status::ACCESS_DENIED),
        _ => Ok(()),
    };
    SHIFT.set(Some((dst.clone(), step)));
    let result = replace_doc(&source, target_at(&doc), matches!(draft, Draft::LinkOpen), flags);
    let ran = SHIFT.take().is_none();
    let src = if same { moved.join("tmp") } else { tmp };
    let actual = moved.join("doc");
    let own = source.storage().own_name();
    let read = |path: &std::path::Path| fs::read_to_string(path).ok();
    let id = |path: &std::path::Path| identity(path).ok().map(|p| p.0);
    let before = (read(&src), read(&actual), read(&doc));
    let wanted = if expected.is_ok() {
        "ours"
    } else if step == At::BeforeHold || step == At::BeforeSharing {
        "old"
    } else {
        "next"
    };
    let mut ok = ran
        && result == expected
        && own.as_ref() == Some(if expected.is_ok() { &actual } else { &src })
        && id(&doc) == Some(neighbor)
        && read(&dst.join("tmp")).as_deref() == Some("other")
        && before.1.as_deref() == Some(wanted)
        && id(&src) == expected.is_err().then_some(original)
        && (step == At::BeforeSharing || !shares().contains_key(&old))
        && read(&backup).as_deref() == Some("old");
    if let Some(file) = &held {
        let mut bytes = [0; 4];
        let expected = if step == At::BeforeSharing { b"old".as_slice() } else { b"next".as_slice() };
        fs::File::from(file.storage().fd.try_clone()?).read_exact_at(&mut bytes[..expected.len()], 0)?;
        ok &= &bytes[..expected.len()] == expected;
    }
    drop(held);
    let again = rename_to(&source, &last, false);
    drop(source);
    ok &= !shares().contains_key(&old)
        && again.is_ok()
        && id(&last) == Some(original)
        && read(&last).as_deref() == Some("ours")
        && id(&doc) == Some(neighbor)
        && dst.read_dir()?.count() == 2
        && moved.read_dir()?.count() == usize::from(expected.is_err());
    if !ok {
        eprintln!("{case} 答={result:?} 应答={expected:?} 源、原目录、邻居={before:?} 再改={again:?}");
    }
    fs::remove_dir_all(root)?;
    Ok(ok)
}

fn cases(step: At, variants: &[(u32, Draft)]) -> io::Result<()> {
    let mut wrong = 0;
    for same in [false, true] {
        for alias in [false, true] {
            for &(flags, draft) in variants {
                wrong += usize::from(!exercise(step, same, alias, flags, draft)?);
            }
        }
    }
    eprintln!("换位 {step:?} 共 {} 组，错 {wrong} 组", variants.len() * 4);
    assert_eq!(wrong, 0);
    Ok(())
}

#[test]
fn before_lock_check() -> io::Result<()> {
    cases(At::BeforeHold, &[(1, Draft::Plain), (3, Draft::Plain)])
}

#[test]
fn after_lookup() -> io::Result<()> {
    cases(At::AfterLookup, &[(1, Draft::Plain), (3, Draft::Plain)])
}

/// Rename/open_1。查到 doc 后、查有没有人打开它以前搬走目录。相同号也可能是不同的名字。
#[test]
fn before_sharing() -> io::Result<()> {
    cases(At::BeforeSharing, &[(1, Draft::Open(7)), (1, Draft::LinkOpen)])
}

#[test]
fn missing_parent() -> io::Result<()> {
    let root = empty_folder("missing-parent");
    let dst = root.join("dst");
    let doc = dst.join("doc");
    let (mut place, id) = target_at(&doc).settled();
    assert!(id.is_none());
    fs::create_dir(&dst)?;
    fs::write(&doc, "other")?;
    let held = place.hold_target_folder(id);
    fs::remove_dir_all(root)?;
    assert_eq!(held, Ok(false));
    Ok(())
}

#[test]
fn retry() -> io::Result<()> {
    cases(
        At::Replace,
        &[
            (1, Draft::Plain),
            (3, Draft::Plain),
            (1, Draft::Protected),
            (0x41, Draft::Protected),
            (1, Draft::Open(7)),
            (3, Draft::Open(3)),
            (3, Draft::Open(7)),
        ],
    )
}

#[test]
#[ignore = "实盘量整路径改名"]
fn elapsed() -> io::Result<()> {
    let root = empty_folder("rename-parent-time");
    let [src, dst] = ["src", "dst"].map(|n| root.join(n));
    fs::create_dir(&src)?;
    fs::create_dir(&dst)?;
    let from = src.join("tmp");
    for same in [true, false] {
        let to = if same { &src } else { &dst }.join("doc");
        for replace in [true, false] {
            let mut samples = [0; 7];
            for t in &mut samples {
                let mut total = std::time::Duration::ZERO;
                for _ in 0..48 {
                    fs::write(&from, "ours")?;
                    if replace {
                        fs::write(&to, "old")?;
                    }
                    let file = opened(&from);
                    let now = std::time::Instant::now();
                    let result = rename_to(&file, &to, replace);
                    total += now.elapsed();
                    assert_eq!(result, Ok(()));
                    drop(file);
                    fs::remove_file(&to)?;
                }
                *t = total.as_nanos() / 48;
            }
            samples.sort_unstable();
            eprintln!("同目录={same} 覆盖={replace} 每次 {} 纳秒 {samples:?}", samples[3]);
        }
    }
    fs::remove_dir_all(root)
}
