// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 reboot.c「删」「改名，准盖掉」和 ADR 0321 第 3 条。
//! 只在本线程的临时目录，模拟写完、尚未认下这次写入时另一个写者改动正文。
use super::*;
use std::cell::Cell;
use std::fs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::reboot) enum Point {
    Draft,
    Published,
    Note(u64),
}

#[derive(Clone, Copy, Debug)]
enum Edit {
    First,
    PriorNote,
    Last,
    Short,
    Extra,
}

thread_local! {
    static CHANGE: Cell<Option<(Point, Edit)>> = const { Cell::new(None) };
}

pub(in crate::reboot) fn change(path: &Path, point: Point) -> io::Result<()> {
    let Some((_, edit)) = CHANGE.get().filter(|&(when, _)| when == point) else { return Ok(()) };
    CHANGE.set(None);
    let mut bytes = fs::read(path)?;
    fs::write(path.with_extension("before"), &bytes)?;
    match edit {
        Edit::First => *bytes.first_mut().ok_or(io::ErrorKind::UnexpectedEof)? ^= 1,
        Edit::PriorNote => {
            let end = reboot::begin(&list_of(LISTING)).len();
            *bytes.get_mut(end).ok_or(io::ErrorKind::UnexpectedEof)? ^= 1;
        }
        Edit::Last => *bytes.last_mut().ok_or(io::ErrorKind::UnexpectedEof)? ^= 1,
        Edit::Short => {
            bytes.pop();
        }
        Edit::Extra => bytes.push(1),
    }
    let file = File::options().write(true).open(path)?;
    let time = file.metadata()?.modified()?;
    file.write_all_at(&bytes, 0)?;
    file.set_len(bytes.len() as u64)?;
    file.set_modified(time)?;
    fs::write(path.with_extension("after"), bytes)
}

const LISTING: &str = r"\??\C:\old||\??\C:\temp|!\??\C:\doc||";
const BOTH: &[(&str, &str)] = &[("temp", "新版"), ("doc", "原稿")];

fn during_write(point: Point, edit: Edit) -> io::Result<()> {
    let folder = Folder::new("writing");
    let drives = folder.drives();
    put(&folder.c(), BOTH);
    put(&folder.c(), &[("old", "待删")]);
    folder.register(&drives, LISTING)?;
    let book = folder.0.join(BOOK);
    let path = if point == Point::Draft { book.with_extension("new") } else { book.clone() };
    CHANGE.set(Some((point, edit)));
    let result = folder.resume(&drives, true);
    assert!(CHANGE.take().is_none());
    let before = fs::read(book.with_extension("before"))?;
    let after = fs::read(book.with_extension("after"))?;
    let pending = folder.pending()?;
    let saved = fs::read(&path).is_ok_and(|data| data == after);
    let first_done = point == Point::Note(1);
    let mut want = expected(BOTH);
    if !first_done {
        want.insert("old".into(), "待删".into());
    }
    let copied = !matches!(point, Point::Note(_));
    assert_eq!(
        (result.is_err(), saved, pending.is_some(), tree(&folder.c())),
        (true, true, copied, want),
        "{point:?} {edit:?}"
    );
    assert_eq!(pending, copied.then(|| list_of(LISTING)));
    if point == Point::Draft {
        assert!(!book.try_exists()?);
    } else {
        fs::write(&book, before)?;
    }
    // 第一件做过了就补一份同名新稿，接手时不准再删。
    if first_done {
        put(&folder.c(), &[("old", "后来存的")]);
    }
    assert!(folder.resume(&drives, copied)?);
    let mut want = expected(&[("doc", "新版")]);
    if first_done {
        want.insert("old".into(), "后来存的".into());
    }
    assert_eq!(tree(&folder.c()), want);
    if point == Point::Draft {
        assert_eq!(fs::read(path)?, after);
    }
    folder.check_finished()
}

#[test]
fn draft() -> io::Result<()> {
    during_write(Point::Draft, Edit::Last)
}

#[test]
fn published() -> io::Result<()> {
    during_write(Point::Published, Edit::First)
}

#[test]
fn first_note() -> io::Result<()> {
    during_write(Point::Note(0), Edit::Last)
}

#[test]
fn earlier_bytes_during_second_note() -> io::Result<()> {
    during_write(Point::Note(1), Edit::First)?;
    during_write(Point::Note(1), Edit::PriorNote)
}

#[test]
fn length() -> io::Result<()> {
    for point in [Point::Note(0), Point::Note(1), Point::Draft, Point::Published] {
        for edit in [Edit::Short, Edit::Extra] {
            during_write(point, edit)?;
        }
    }
    Ok(())
}

#[test]
fn occupied_book_keeps_changed_draft() -> io::Result<()> {
    let folder = Folder::new("draft-occupied");
    let path = folder.0.join(BOOK);
    fs::write(&path, "原件")?;
    CHANGE.set(Some((Point::Draft, Edit::Last)));
    assert!(begin(&path, reboot::begin(&list_of(LISTING))).is_err());
    assert!(CHANGE.take().is_none());
    assert_eq!(fs::read_to_string(&path)?, "原件");
    assert_eq!(fs::read(path.with_extension("new"))?, fs::read(path.with_extension("after"))?);
    Ok(())
}

/// ADR 0321 第 3 条：不人工修复，坏本按原样留底，不照坏进度接着覆盖。
#[test]
fn broken_note_on_reopen() -> io::Result<()> {
    let folder = Folder::new("broken-write");
    let drives = folder.drives();
    put(&folder.c(), BOTH);
    put(&folder.c(), &[("old", "待删")]);
    folder.register(&drives, LISTING)?;
    CHANGE.set(Some((Point::Note(1), Edit::PriorNote)));
    assert!(folder.resume(&drives, true).is_err());
    assert!(CHANGE.take().is_none());
    assert_eq!(tree(&folder.c()), expected(BOTH));
    put(&folder.c(), &[("old", "后来存的")]);
    assert!(!folder.resume(&drives, true)?);
    let path = folder.0.join(BOOK);
    assert_eq!(fs::read(path.with_extension("broken"))?, fs::read(path.with_extension("after"))?);
    assert_eq!(tree(&folder.c()), expected(&[("old", "后来存的"), ("temp", "新版"), ("doc", "原稿")]));
    folder.check_finished()
}

/// Apple pread(2)：首块相同不足以认领草稿，查块尾、下一块开头和不足一块的末尾。
#[test]
fn across_blocks() -> io::Result<()> {
    let folder = Folder::new("blocks");
    let path = folder.0.join(BOOK);
    let bytes = reboot::begin(&list_of(&r"\??\C:\absent||".repeat(1200)));
    let file = Record::create(&path)?;
    file.write_all_at(&bytes, 0)?;
    for at in [16383, 16384, 32768, bytes.len() - 1] {
        let original = *bytes.get(at).ok_or(io::ErrorKind::UnexpectedEof)?;
        file.write_all_at(&[original ^ 1], at as u64)?;
        assert!(Record::check_copy(&path, &file, &bytes).is_err());
        file.write_all_at(&[original], at as u64)?;
        Record::check_copy(&path, &file, &bytes)?;
    }
    Ok(())
}

/// Apple write(2)、pwrite(2)：只收回没写完且没有改动的草稿。
#[test]
fn partial_draft() -> io::Result<()> {
    use std::io::Write;
    let folder = Folder::new("partial-draft");
    let bytes = reboot::begin(&list_of(LISTING));
    for edit in [None, Some(Edit::Last), Some(Edit::Short), Some(Edit::Extra)] {
        let (path, mut file) = new_draft(&folder.0)?;
        file.write_all(&bytes[..bytes.len() / 2])?;
        if let Some(edit) = edit {
            CHANGE.set(Some((Point::Draft, edit)));
            change(&path, Point::Draft)?;
        }
        discard_draft(&path, &mut file, &bytes);
        if edit.is_none() {
            assert!(!path.try_exists()?);
        } else {
            assert_eq!(fs::read(&path)?, fs::read(path.with_extension("after"))?);
        }
    }
    Ok(())
}

#[test]
#[ignore = "单独量一张单子写进度和收尾的耗时"]
fn cost_of_progress() -> io::Result<()> {
    for n in [8, 128, 512] {
        let list = r"\??\C:\absent||".repeat(n) + "|";
        let mut times = vec![];
        for _ in 0..7 {
            let folder = Folder::new("progress-time");
            let (registry, drives) = (registry(), folder.drives());
            ask(&registry, &folder, &drives, &list);
            let start = std::time::Instant::now();
            assert!(!settle_until(&registry, &drives, &folder.0, true, &mut |_| Ok(()))?);
            times.push(start.elapsed().as_micros());
            assert!(listed(&registry).is_none());
            assert!(!folder.0.join(BOOK).try_exists()?);
        }
        times.sort_unstable();
        eprintln!("{n} 件中位 {} 微秒，{times:?}", times[3]);
    }
    Ok(())
}
