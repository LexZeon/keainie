// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 Rename/then_rename_old、then_c、none_3，Swap/rename_across。
//! 用 Apple rename(2) 换掉源末段。只在本线程预排文件操作，不在锁内调用程序。
use super::*;
use crate::files::tests::{opened, opened_to_go, rename_to};
use crate::files::Status;
use std::{cell::Cell, fs};

struct Change {
    source: PathBuf,
    keep: bool,
    after_hold: bool,
    target: Option<PathBuf>,
}

thread_local! {
    static CHANGE: Cell<Option<Change>> = const { Cell::new(None) };
}

pub(super) fn change(after_hold: bool) -> io::Result<()> {
    let Some(plan) = CHANGE.take() else { return Ok(()) };
    if plan.after_hold != after_hold {
        CHANGE.set(Some(plan));
        return Ok(());
    }
    let from = plan.source;
    if plan.keep {
        fs::rename(&from, from.with_file_name("aside"))?;
    }
    fs::rename(from.with_file_name("incoming"), &from)?;
    if let Some(to) = plan.target {
        fs::rename(from.with_file_name("latest"), to)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum Route {
    New,
    Case,
    CaseFallback,
    Held,
    Vacant,
}

#[derive(Debug, Clone, Copy)]
enum Source {
    Gone,
    AnotherName,
    Moved,
    Folder,
}

fn exercise(route: Route, source: Source, across: bool, delete: bool, both: bool) -> io::Result<bool> {
    let case = format!("source-{route:?}-{source:?}-{across}-{delete}-{both}");
    let root = tests::empty_folder(&case);
    let [tmp, incoming, alias, dst, last] = ["tmp", "incoming", "alias", "dst", "last"].map(|s| root.join(s));
    let dir = if across {
        fs::create_dir(&dst)?;
        &dst
    } else {
        &root
    };
    let case_only = matches!(route, Route::Case | Route::CaseFallback);
    let doc = dir.join(if case_only { "Tmp" } else { "doc" });
    let folder = matches!(source, Source::Folder);
    let keep = matches!(source, Source::Moved | Source::Folder);
    let body = |p: &Path| if folder { p.join("body") } else { p.to_path_buf() };
    if folder {
        fs::create_dir(&tmp)?;
        fs::create_dir(&incoming)?;
    }
    fs::write(body(&tmp), "ours")?;
    fs::write(body(&incoming), "other")?;
    let linked = matches!(source, Source::AnotherName);
    if linked {
        fs::hard_link(&tmp, &alias)?;
    }
    if both {
        fs::write(root.join("latest"), "latest")?;
    }
    let original = Metadata::direct(&tmp)?.file();
    let other = Metadata::direct(&incoming)?.file();
    let file = if delete { opened_to_go(fs::File::open(&tmp)?.into(), &tmp) } else { opened(&tmp) };
    let late = matches!(route, Route::Held | Route::Vacant | Route::CaseFallback);
    CHANGE.set(Some(Change { source: tmp.clone(), keep, after_hold: late, target: both.then(|| doc.clone()) }));
    new_parent::HOLD.set(matches!(route, Route::Held));
    unheld_tests::NO_EXCL_OR_LINK.set(matches!(route, Route::Vacant | Route::CaseFallback));
    let answer = rename_to(&file, &doc, false);
    new_parent::HOLD.set(false);
    unheld_tests::NO_EXCL_OR_LINK.set(false);
    let ran = CHANGE.take().is_none();
    let read = |p: &Path| fs::read_to_string(body(p)).ok();
    let id = |p: &Path| Metadata::direct(p).ok().map(|m| m.file());
    let contents = (read(&tmp), read(&doc));
    let again = rename_to(&file, &last, false);
    drop(file);
    let mut ok = ran
        && id(&tmp) == Some(other)
        && read(&tmp).as_deref() == Some("other")
        && root.read_dir()?.flatten().any(|e| e.file_name() == "tmp")
        && id(&alias) == linked.then_some(original);
    if keep {
        // NtCreateFile/delete_on_close_folder_not_empty。非空目录即使关时删也仍在。
        ok &= answer.is_ok()
            && contents.1.as_deref() == Some("ours")
            && again.is_ok()
            && id(&last) == (folder || !delete).then_some(original);
    } else {
        // 两头同时换的错误优先级待真机核对，只要求没有动过任何一头。
        ok &= (if both { answer.is_err() } else { answer == Err(Status::ACCESS_DENIED) })
            && again == Err(Status::ACCESS_DENIED)
            && id(&last).is_none();
    }
    if !case_only {
        ok &= if both { read(&doc).as_deref() == Some("latest") } else { id(&doc).is_none() };
    }
    if !ok {
        eprintln!("{case} 答={answer:?} 源、目标={contents:?} 再改={again:?}");
    }
    fs::remove_dir_all(root)?;
    Ok(ok)
}

fn cases(route: Route) -> io::Result<()> {
    let mut total = 0;
    let mut wrong = 0;
    for across in [false, true] {
        if across && matches!(route, Route::Case | Route::CaseFallback) {
            continue;
        }
        for source in [Source::Gone, Source::AnotherName, Source::Moved, Source::Folder] {
            if matches!(route, Route::Case | Route::CaseFallback) && matches!(source, Source::Moved | Source::Folder) {
                continue;
            }
            for delete in [false, true] {
                total += 1;
                wrong += usize::from(!exercise(route, source, across, delete, false)?);
            }
        }
        if matches!(route, Route::Held | Route::Vacant) {
            total += 1;
            wrong += usize::from(!exercise(route, Source::Gone, across, false, true)?);
        }
    }
    eprintln!("换源 {route:?} 共 {total} 组，错 {wrong} 组");
    assert_eq!(wrong, 0);
    Ok(())
}

#[test]
fn new_name() -> io::Result<()> {
    cases(Route::New)
}

#[test]
fn case_only() -> io::Result<()> {
    cases(Route::Case)
}

#[test]
fn case_without_exclusive() -> io::Result<()> {
    if crate::files::ignores_case(&std::env::temp_dir()) {
        cases(Route::CaseFallback)?;
    }
    Ok(())
}

#[test]
fn held() -> io::Result<()> {
    cases(Route::Held)
}

#[test]
fn vacant() -> io::Result<()> {
    cases(Route::Vacant)
}

// Rename/other_name_3。两个名字合并时已经挪开了目标，最后一次查源前换稿。
// 不能把新稿改到目标上，也不能收掉原稿仅剩的名字。
#[test]
fn merge() -> io::Result<()> {
    let root = tests::empty_folder("source-merge");
    let [tmp, doc, incoming] = ["tmp", "doc", "incoming"].map(|name| root.join(name));
    fs::write(&tmp, "ours")?;
    fs::hard_link(&tmp, &doc)?;
    fs::write(&incoming, "other")?;
    let file = fs::File::open(&tmp)?;
    let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
    let seen = live.look(&tmp).ok_or(io::ErrorKind::NotFound)?;
    let other = live.look(&doc).ok_or(io::ErrorKind::NotFound)?;
    let who = Mover { live: &live, seen: &seen, untold: &Untold::new(None), moved: &mut || None };
    CHANGE.set(Some(Change { source: tmp.clone(), keep: false, after_hold: false, target: None }));
    let done = take_place_of(who, &tmp, (&doc, &other), &doc, &mut None)?;
    let ran = CHANGE.take().is_none();
    let left = (fs::read_to_string(&tmp).ok(), fs::read_to_string(&doc).ok(), root.read_dir()?.count());
    fs::remove_dir_all(root)?;
    assert!(ran);
    assert_eq!((done, left), (None, (Some("other".into()), Some("ours".into()), 2)));
    Ok(())
}
