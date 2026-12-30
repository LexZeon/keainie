// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 Swap/a_thread/delete、SV/own_open_deleted_other_moved_in、dispose2_link_a。
//! Apple renameatx_np(2)、unlinkat(2)。不填满盘，只让移开那一步报错。下一次动手时
//! 从 Mac 一侧换稿或换父目录。只做预排的文件操作，不在名字锁里回调。
use super::*;
use crate::files::{open_existing, Found};
use base_nt::file::{Dispose, Open, Storage, Want, DELETE, SYNCHRONIZE};
use std::cell::Cell;
use std::fs;
use std::os::unix::fs::MetadataExt;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    None,
    File,
    Parent,
    During(usize),
    Occupy(usize),
}

struct Plan {
    root: PathBuf,
    errors: Vec<i32>,
    change: Change,
    actions: Vec<&'static str>,
}
thread_local! {
    static PLAN: Cell<Option<Plan>> = const { Cell::new(None) };
}

pub(super) fn attempt(name: Option<&Path>) -> io::Result<()> {
    let Some(mut plan) = PLAN.take() else { return Ok(()) };
    plan.actions.push(match name {
        None => "原地",
        Some(path) if own_name_of(path.as_os_str()).is_some() => "长",
        Some(_) => "短",
    });
    let dir = plan.root.join("dir");
    if plan.change == Change::During(plan.actions.len()) {
        fs::rename(plan.root.join("next"), dir.join("doc"))?;
        plan.change = Change::None;
    }
    let result = if name.is_some() && !plan.errors.is_empty() {
        Err(io::Error::from_raw_os_error(plan.errors.remove(0)))
    } else {
        match std::mem::replace(&mut plan.change, Change::None) {
            Change::File => fs::rename(plan.root.join("next"), dir.join("doc")),
            Change::Parent => {
                fs::rename(&dir, plan.root.join("away")).and_then(|()| fs::rename(plan.root.join("neighbor"), dir))
            }
            Change::Occupy(n) if n > 0 => {
                plan.change = Change::Occupy(n - 1);
                fs::write(dir.join(name.ok_or(io::ErrorKind::InvalidData)?), "busy")
            }
            _ => Ok(()),
        }
    };
    PLAN.set(Some(plan));
    result
}

fn finish() -> io::Result<Plan> {
    PLAN.take().ok_or_else(|| io::Error::other("没排移开动作"))
}

const SHORTEN: [i32; 3] = [libc::ENOSPC, libc::EDQUOT, libc::ENAMETOOLONG];
const STOP: [i32; 6] = [libc::EMFILE, libc::ENFILE, libc::EIO, libc::EACCES, libc::EPERM, libc::EROFS];

#[derive(Clone, Copy, Debug)]
enum When {
    OnClose,
    Mark,
    Posix,
}

fn run(root: &Path, when: When, errors: &[i32], change: Change, want: &[&str]) -> io::Result<bool> {
    let [dir, neighbor, next, away, alias] = ["dir", "neighbor", "next", "away", "alias"].map(|s| root.join(s));
    fs::create_dir(&dir)?;
    fs::create_dir(&neighbor)?;
    let doc = dir.join("doc");
    fs::write(&doc, "old")?;
    fs::hard_link(&doc, &alias)?;
    fs::write(&next, "new")?;
    fs::write(neighbor.join("doc"), "neighbor")?;
    let fresh = next.metadata()?.ino();
    let other = neighbor.join("doc").metadata()?.ino();
    let old = doc.metadata()?.ino();
    let how = Open { access: DELETE | SYNCHRONIZE, keeps_position: true, want: Want::File, share: 7, mode: 0x20 };
    let found = Found::at(doc.clone(), false, true)?;
    let mut mac = open_existing(&found, how, false, matches!(when, When::OnClose))
        .map_err(|s| io::Error::other(format!("{s:?}")))?
        .ok_or(io::ErrorKind::NotFound)?
        .into_storage();
    if !matches!(when, When::OnClose) {
        mac.dispose(Dispose { delete: true, posix: matches!(when, When::Posix), ignore_read_only: false })
            .map_err(|s| io::Error::other(format!("{s:?}")))?;
    }
    // 走整路径。即使开的时候没留目录，移开已经开过一次。
    mac.untold = Untold::new(None);
    PLAN.set(Some(Plan { root: root.into(), errors: errors.to_vec(), change, actions: vec![] }));
    drop(mac);
    let plan = finish()?;
    let stopped = errors.last().is_some_and(|e| STOP.contains(e)) || errors.get(1) == Some(&libc::ENAMETOOLONG);
    let same = |path: &Path, id, data: &[u8]| {
        path.metadata().is_ok_and(|m| m.ino() == id) && fs::read(path).is_ok_and(|b| b == data)
    };
    let moved = change == Change::Parent && !stopped;
    let replaced = matches!(change, Change::File | Change::During(_)) && !stopped;
    let original = if moved { &away } else { &dir };
    let untouched = if moved { &dir } else { &neighbor };
    let ok = plan.actions == want
        && plan.errors.is_empty()
        && same(&alias, old, b"old")
        && same(&untouched.join("doc"), other, b"neighbor")
        && same(if replaced { &doc } else { &next }, fresh, b"new")
        && (!stopped || same(&doc, old, b"old"))
        && original.read_dir()?.count() == usize::from(stopped || replaced)
        && untouched.read_dir()?.count() == 1;
    if !ok {
        eprintln!("{when:?} {errors:?} {change:?} 动作={:?} 正名={:?}", plan.actions, fs::read_to_string(doc).ok());
    }
    Ok(ok)
}

fn cases(tag: &str, errors: &[Vec<i32>], change: Change, want: &[&str]) -> io::Result<()> {
    let mut wrong = 0;
    for when in [When::OnClose, When::Mark, When::Posix] {
        for row in errors {
            let root = tests::empty_folder(tag);
            let result = run(&root, when, row, change, want);
            fs::remove_dir_all(root)?;
            wrong += usize::from(!result?);
        }
    }
    eprintln!("{tag} 共 {} 组，错 {wrong} 组", errors.len() * 3);
    assert_eq!(wrong, 0);
    Ok(())
}

#[test]
fn stop_on_other_errors() -> io::Result<()> {
    cases("移开报错", &STOP.map(|e| vec![e]), Change::File, &["长"])
}

#[test]
fn retry_short() -> io::Result<()> {
    cases("短名换稿", &SHORTEN.map(|e| vec![e]), Change::File, &["长", "短"])?;
    cases("短名换目录", &SHORTEN.map(|e| vec![e]), Change::Parent, &["长", "短"])?;
    cases("短名正常", &SHORTEN.map(|e| vec![e]), Change::None, &["长", "短"])
}

#[test]
fn pinned_even_if_full() -> io::Result<()> {
    let errors: Vec<_> = SHORTEN.into_iter().flat_map(|a| [libc::ENOSPC, libc::EDQUOT].map(|b| vec![a, b])).collect();
    cases("盘满换目录", &errors, Change::Parent, &["长", "短", "原地"])
}

#[test]
fn stop_on_second_error() -> io::Result<()> {
    let errors: Vec<_> = SHORTEN.into_iter().flat_map(|a| STOP.map(|b| vec![a, b])).collect();
    cases("短名仍长", &SHORTEN.map(|e| vec![e, libc::ENAMETOOLONG]), Change::File, &["长", "短"])?;
    cases("短名报错", &errors, Change::File, &["长", "短"])
}

// 移开没成，报错回来时原名已经换稿。短名再试和就地删之前都得重认。
#[test]
fn changed_during_failure() -> io::Result<()> {
    cases("长名已换", &SHORTEN.map(|e| vec![e]), Change::During(1), &["长"])?;
    cases("短名已换", &SHORTEN.map(|e| vec![e, libc::ENOSPC]), Change::During(2), &["长", "短"])
}

// 真实占住候选名。八次都撞名时即使起因是盘满也不能就地删。
#[test]
fn busy_short_names() -> io::Result<()> {
    for count in [1, 7, 8] {
        let root = tests::empty_folder("busy-short");
        let dir = root.join("dir");
        fs::create_dir(&dir)?;
        let doc = dir.join("doc");
        fs::write(&doc, "old")?;
        let id = Metadata::direct(&doc)?.file();
        PLAN.set(Some(Plan {
            root: root.clone(),
            errors: vec![libc::ENOSPC],
            change: Change::Occupy(count),
            actions: vec![],
        }));
        let result = remove_file(&doc, &|at| Metadata::direct(at).is_ok_and(|m| m.file() == id));
        let plan = finish()?;
        if count == 8 {
            assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(libc::EEXIST));
            assert_eq!(fs::read(&doc)?, b"old");
        } else {
            assert_eq!(result?, Some(()));
            assert!(!doc.try_exists()?);
        }
        assert_eq!(plan.actions.first(), Some(&"长"));
        assert_eq!(plan.actions[1..], vec!["短"; (count + 1).min(8)]);
        assert_eq!(dir.read_dir()?.count(), count + usize::from(count == 8));
        for entry in dir.read_dir()? {
            let path = entry?.path();
            if path != doc {
                assert_eq!(fs::read(path)?, b"busy");
            }
        }
        fs::remove_dir_all(root)?;
    }
    Ok(())
}

// 只清多建的链接。取不走时哪怕盘满也保留，再来清理仍能认出来。
#[test]
fn cleanup_can_wait() -> io::Result<()> {
    let root = tests::empty_folder("cleanup-room");
    let [doc, extra, held] = ["doc", "extra", "held"].map(|s| root.join(s));
    fs::write(&doc, "old")?;
    let id = Metadata::direct(&doc)?.file();
    let text = PathBuf::from(held_link("doc"));
    for code in SHORTEN.into_iter().chain(STOP) {
        let plan = || Plan { root: root.clone(), errors: vec![code], change: Change::None, actions: vec![] };
        fs::hard_link(&doc, &extra)?;
        PLAN.set(Some(plan()));
        remove_extra(&extra, id);
        assert_eq!(finish()?.actions, ["长"]);
        assert_eq!(Metadata::direct(&extra)?.file(), id);
        remove_extra(&extra, id);
        assert!(!extra.try_exists()?);
        std::os::unix::fs::symlink(&text, &held)?;
        PLAN.set(Some(plan()));
        assert!(!remove_holding((&held).into(), &text));
        assert_eq!(finish()?.actions, ["长"]);
        assert_eq!(fs::read_link(&held)?.as_os_str(), text.as_os_str());
        assert!(remove_holding((&held).into(), &text));
        assert_eq!(root.read_dir()?.count(), 1);
        assert_eq!(fs::read(&doc)?, b"old");
    }
    fs::remove_dir_all(root)
}

// Apple renameatx_np(2)。原名太长，第一次就没带上它。若短名仍嫌长，
// 没有腾空间的理由，绝不能把名字错误降成就地删除。
#[test]
fn already_short() -> io::Result<()> {
    let root = tests::empty_folder("already-short");
    let doc = root.join("稿".repeat(80));
    fs::write(&doc, "old")?;
    let id = Metadata::direct(&doc)?.file();
    for code in [libc::ENAMETOOLONG, libc::ENOSPC] {
        PLAN.set(Some(Plan { root: root.clone(), errors: vec![code], change: Change::None, actions: vec![] }));
        let result = remove_file(&doc, &|at| Metadata::direct(at).is_ok_and(|m| m.file() == id));
        let plan = finish()?;
        if code == libc::ENAMETOOLONG {
            assert_eq!(plan.actions, ["短"]);
            assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(code));
            assert_eq!(fs::read(&doc)?, b"old");
        } else {
            assert_eq!(plan.actions, ["短", "原地"]);
            assert_eq!(result?, Some(()));
            assert_eq!(root.read_dir()?.count(), 0);
        }
    }
    fs::remove_dir_all(root)
}
