// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 RC/saving_together、Swap/a_thread/hard_link，Apple renameatx_np(2)。
//! 在末次核对和改名之间，别的写者用另一份稿子盖掉源名。对照组等到改完才另存正名。
//! 本线程只做预排的文件操作，不从名字锁回调。
use super::*;
use crate::files::{
    link,
    tests::{opened, rename_to},
    Found, Place,
};
use crate::print::tests::print_while;
use base_nt::file::{LinkHow, DELETE};
use std::cell::Cell;
use std::fs::{self, File};

thread_local! {
    static BEFORE: Cell<Option<bool>> = const { Cell::new(None) };
}

pub(super) fn exchange(at: Spot, before: bool) -> io::Result<()> {
    if BEFORE.get() == Some(before) {
        BEFORE.set(None);
        let other = at.path.with_file_name("next");
        nolinks::rename(at.beside(&other), at, 0)?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Rename,
    Fresh,
    Link,
    Print,
}

pub(in crate::files) mod mapped;

fn deliver(way: Way, from: &Path, doc: &Path, prev: Target) -> io::Result<bool> {
    Ok(match way {
        Way::Rename => rename_to(&opened(from), doc, true).is_ok(),
        Way::Fresh => {
            let f = File::open(from)?;
            let live = Live::of(f.as_raw_fd(), true).ok_or(io::ErrorKind::InvalidData)?;
            let seen = live.look(from).ok_or(io::ErrorKind::NotFound)?;
            let untold = Untold::new(Some(DELETE)).given(Duration::from_secs(60));
            let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || None };
            rename(who, from, doc, Onto::File(prev))?.is_some()
        }
        Way::Link => {
            let to = Place::Found(Found::at(doc.to_owned(), true, false)?);
            link(&opened(from), to, LinkHow { replace: true, ..LinkHow::default() }).is_ok()
        }
        Way::Print => print_while(doc, || Ok(()))? == Some(1),
    })
}

fn exercise(way: Way, before: bool, moved: bool, alias: bool, write: bool, across: bool) -> io::Result<bool> {
    let root = tests::empty_folder(&format!("cover-draft-{way:?}-{}", CLONE_ERROR.get().is_some()));
    let [dst, away, neighbor, alias_name] = ["dst", "moved", "other", "alias"].map(|s| root.join(s));
    fs::create_dir(&dst)?;
    fs::create_dir(&neighbor)?;
    fs::write(neighbor.join("稿.pdf"), "neighbor")?;
    let other_dir = root.join("src");
    fs::create_dir(&other_dir)?;
    let src_dir = if across { &other_dir } else { &dst };
    let from = src_dir.join("from");
    let doc = dst.join("稿.pdf");
    // 临时硬链接和打印稿总是在目标目录。普通改名的源可以在别处。
    let next_dir = if before && matches!(way, Way::Fresh | Way::Rename) { src_dir } else { &dst };
    let next = next_dir.join("next");
    fs::write(&from, "ours")?;
    fs::write(&doc, "old")?;
    fs::write(dst.join("稿 (2).pdf"), "busy")?;
    fs::write(&next, "later")?;
    if alias {
        fs::hard_link(&doc, &alias_name)?;
    }
    let prev = Target::of(Metadata::direct(&doc)?);
    let latest = Metadata::direct(&next)?.file();
    let src = Metadata::direct(&from)?.file();
    BEFORE.set(Some(before));
    if moved {
        parent_tests::MOVE.set(Some(dst.clone()));
    }
    if write {
        aside_writes::plan_rewrite(&doc)?;
    }
    let done = deliver(way, &from, &doc, prev)?;
    if write {
        aside_writes::written()?;
    }
    let (dir, untouched) = if moved { (&away, &dst) } else { (&dst, &neighbor) };
    let kept = dir.join("稿 (3).pdf");
    let saved = fs::read_to_string(&kept).ok();
    // 普通改名已有规矩 2 的补救，认准盖错时即使有别名也照旧留一份。
    let copy = (!alias && (before || write)) || (before && way == Way::Rename);
    let wanted = if write { "new" } else { "old" };
    let left = matches!(way, Way::Link | Way::Print);
    let at = dir.join("稿.pdf");
    let original = if across { &other_dir } else { dir }.join("from");
    let ok = done
        && BEFORE.take().is_none()
        && fs::read(&at)? == b"later"
        && Metadata::direct(&at)?.file() == latest
        && fs::read(dir.join("稿 (2).pdf"))? == b"busy"
        && saved.as_deref() == copy.then_some(wanted)
        && (!copy || Metadata::direct(&kept)?.file() != prev.file)
        && fs::read_to_string(&alias_name).ok().as_deref() == alias.then_some(wanted)
        && (!alias || Metadata::direct(&alias_name)?.file() == prev.file)
        && (!left || (Metadata::direct(&original)?.file() == src && Metadata::direct(&original)?.nlink() == 1))
        && dir.read_dir()?.count() == 2 + usize::from(copy) + usize::from(left && !across)
        && other_dir.read_dir()?.count() == usize::from(left && across)
        && untouched.read_dir()?.count() == 1
        && fs::read(untouched.join("稿.pdf"))? == b"neighbor";
    if !ok {
        eprintln!("{way:?} 改名前={before} 跨目录={across} 换目录={moved} 另名={alias} 同时写={write} 留稿={saved:?}");
    }
    fs::remove_dir_all(root)?;
    Ok(ok)
}

fn count_wrong(way: Way) -> io::Result<usize> {
    let mut wrong = 0;
    let count = if way == Way::Print { 16 } else { 32 };
    for bits in 0..count {
        let [before, moved, alias, write, across] = [1, 2, 4, 8, 16].map(|flag| bits & flag != 0);
        wrong += usize::from(!exercise(way, before, moved, alias, write, across)?);
    }
    eprintln!("换稿 {way:?} 共 {count} 组，错 {wrong} 组");
    Ok(wrong)
}

fn cases(way: Way) -> io::Result<()> {
    assert_eq!(count_wrong(way)?, 0);
    Ok(())
}

#[test]
fn rename_source() -> io::Result<()> {
    cases(Way::Rename)
}
#[test]
fn fresh_source() -> io::Result<()> {
    cases(Way::Fresh)
}
#[test]
fn link_source() -> io::Result<()> {
    cases(Way::Link)
}
#[test]
fn print_source() -> io::Result<()> {
    cases(Way::Print)
}

#[test]
#[ignore = "手动量刚打开就改名覆盖"]
fn fresh_cost() -> io::Result<()> {
    for size in [3, 65536, 65537, 262144, 1048576, 1048577] {
        measure(size)?;
    }
    Ok(())
}

fn measure(size: usize) -> io::Result<()> {
    let root = tests::empty_folder("draft-cost");
    let bytes = vec![1; size];
    let [from, doc] = ["tmp", "doc"].map(|s| root.join(s));
    let mut samples = [0; 7];
    for sample in &mut samples {
        let mut total = Duration::ZERO;
        let rounds = if size > 65536 { 5 } else { 100 };
        for _ in 0..rounds {
            fs::write(&from, "ours")?;
            fs::write(&doc, &bytes)?;
            let f = File::open(&from)?;
            let live = Live::of(f.as_raw_fd(), true).ok_or(io::ErrorKind::InvalidData)?;
            let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
            let untold = Untold::new(Some(DELETE)).given(Duration::from_secs(60));
            let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || None };
            let prev = Target::of(Metadata::direct(&doc)?);
            let now = Instant::now();
            let done = rename(who, &from, &doc, Onto::File(prev))?;
            total += now.elapsed();
            assert_eq!(done, Some(()));
        }
        *sample = total.as_nanos() / rounds;
    }
    samples.sort_unstable();
    eprintln!("刚开即改 {size} 字节每次 {} 纳秒 {samples:?}", samples[3]);
    assert_eq!(root.read_dir()?.count(), 1);
    fs::remove_dir_all(root)
}

// Apple kqueue(2)。旧稿可听，第二项源描述符无效，整次准备应当失败。
#[test]
fn second_registration_fails() -> io::Result<()> {
    let root = tests::empty_folder("draft-bad-fd");
    let doc = root.join("doc");
    fs::write(&doc, "old")?;
    let failed = Writes::covered((&doc).into(), true, Some(-1)).is_err();
    assert_eq!(fs::read(&doc)?, b"old");
    fs::remove_dir_all(root)?;
    assert!(failed);
    Ok(())
}

// Apple linkat(2)。源没改过名，正名却确实是它，不能仅凭没听到改名就多留一稿。
#[test]
fn same_file_without_rename() -> io::Result<()> {
    let root = tests::empty_folder("draft-no-event");
    let [from, doc] = ["tmp", "doc"].map(|s| root.join(s));
    fs::write(&from, "ours")?;
    fs::write(&doc, "old")?;
    let source = File::open(&from)?;
    let held = Writes::covered((&doc).into(), true, Some(source.as_raw_fd()))?.ok_or(io::ErrorKind::NotFound)?;
    fs::remove_file(&doc)?;
    fs::hard_link(&from, &doc)?;
    let folder = File::open(&root)?;
    let to = Spot { folder: folder.as_raw_fd(), path: &doc };
    let mut after = After::default();
    held.keep_if_needed(to, &mut after);
    after.finish(to);
    assert_eq!(root.read_dir()?.count(), 2);
    fs::remove_dir_all(root)
}

// Apple clonefile(2)。只预排卷不支持克隆，其余照常开文件、覆盖、读回正文和查目录。
thread_local! {
    pub(super) static CLONE_ERROR: Cell<Option<i32>> = const { Cell::new(None) };
}

#[test]
fn without_clone() -> io::Result<()> {
    CLONE_ERROR.set(Some(libc::ENOTSUP));
    let mut wrong = [0; 4];
    for (errors, way) in wrong.iter_mut().zip([Way::Rename, Way::Fresh, Way::Link, Way::Print]) {
        *errors = count_wrong(way)?;
    }
    CLONE_ERROR.set(None);
    eprintln!("不能克隆 32、32、32、16 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 4]);
    Ok(())
}

#[test]
fn without_clone_at_limits() {
    CLONE_ERROR.set(Some(libc::ENOTSUP));
    tests::check_saved_copies("rescue-long-doc", &format!("{}.txt", "a".repeat(251)), 0);
    tests::check_saved_copies("rescue-many-docs", "doc.txt", 99);
    CLONE_ERROR.set(None);
}
