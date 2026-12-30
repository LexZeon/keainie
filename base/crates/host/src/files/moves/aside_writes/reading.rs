// SPDX-License-Identifier: LGPL-2.1-or-later
//! 规矩 2、3 和 Apple pread(2)、pwrite(2)、kqueue(2)。比正文时，开着的旧句柄
//! 从头改写刚读过的区域。只在本线程预排一次，打印交付前和交付后分别试。
use super::*;
use crate::files::remains::{discard_output, DropStamp};

thread_local! {
    static SKIP: Cell<bool> = const { Cell::new(false) };
}

pub(in crate::files::moves) fn first_block() {
    crate::files::output::tests::reading();
    if !SKIP.get() {
        step("读过首块");
        step("交付后读过首块");
    }
}

// 打印交付前要先后读旧稿和临时稿。交付后的写者等到改名后才动手。
pub(in crate::files::moves) fn delivered() {
    SKIP.set(false);
}

#[test]
fn after_reading_cover() -> io::Result<()> {
    let mut wrong = [0; 3];
    for (errors, way) in wrong.iter_mut().zip([Way::Rename, Way::Fresh, Way::Link]) {
        for edit in [Edit::Read, Edit::Rewrite, Edit::RestoreTime, Edit::Append, Edit::Shorten] {
            for across in [false, true] {
                for fallback in [false, true] {
                    draft::CLONE_ERROR.set(fallback.then_some(libc::ENOTSUP));
                    let answer = cover(way, "读过首块", edit, across, Other::None);
                    draft::CLONE_ERROR.set(None);
                    *errors += usize::from(!answer?);
                }
            }
        }
    }
    eprintln!("读过旧稿后，三路覆盖各 20 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 3]);
    Ok(())
}

#[test]
fn after_reading_print() -> io::Result<()> {
    let mut wrong = [0; 2];
    for after in [false, true] {
        for edit in [Edit::Read, Edit::Rewrite, Edit::RestoreTime, Edit::Append, Edit::Shorten] {
            for moved in [false, true] {
                // 交付前拒绝时还没到换目录的一步。
                if moved && !after {
                    continue;
                }
                SKIP.set(after);
                let when = if after { "交付后读过首块" } else { "读过首块" };
                let ok = print::check(when, edit, Other::None, moved)?;
                wrong[usize::from(after)] += usize::from(!ok);
            }
        }
    }
    eprintln!("打印交付前、后 5、10 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 2]);
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Route {
    Folder,
    Drop,
    Output,
}

// 目录覆盖要在原目录还原成编号副本。拖入和输出清理放回原名，被占就跳过二号。
// 对照只读不写，不能多留文件。每组核对正文和文件号。
fn moved(route: Route, len: usize, edit: Edit, occupied: bool) -> io::Result<bool> {
    let root = tests::empty_folder("reading");
    let dir = File::open(&root)?;
    let [from, doc, busy, saved] = ["from", "稿.txt", "稿 (2).txt", "稿 (3).txt"].map(|n| root.join(n));
    let mut bytes = vec![1; len];
    fs::write(&doc, &bytes)?;
    fs::write(&busy, "busy")?;
    let file = File::options().read(true).write(true).open(&doc)?;
    let old = Metadata::direct(&doc)?.file();
    let meta = file.metadata()?;
    NEXT.set(Some(Writer { when: "读过首块", file, edit, alias: None, block: occupied.then(|| doc.clone()) }));
    let folder = matches!(route, Route::Folder);
    match route {
        Route::Folder => {
            fs::create_dir(&from)?;
            fs::write(from.join("note"), "ours")?;
            assert_eq!(rename_to(&opened(&from), &doc, true), Ok(()));
            assert_eq!(fs::read(doc.join("note"))?, b"ours");
        }
        Route::Drop => {
            DropStamp::of(&meta).ok_or(io::ErrorKind::InvalidData)?.guard(&doc).discard(&dir, &doc);
        }
        Route::Output => discard_output(Spot { folder: dir.as_raw_fd(), path: &doc }, &meta)?,
    }
    written()?;
    let keep = !matches!(edit, Edit::Read);
    match edit {
        Edit::Read => {}
        Edit::RestoreTime | Edit::Rewrite => bytes[..3].copy_from_slice(b"new"),
        Edit::Shorten => bytes.truncate(1),
        Edit::Append => bytes[3] = b'+',
    }
    let left = if folder || occupied { &saved } else { &doc };
    let ok = (!occupied || fs::read(&doc)? == b"other")
        && fs::read(&busy)? == b"busy"
        && left.exists() == keep
        && (!keep || (Metadata::direct(left)?.file() == old && fs::read(left)? == bytes))
        && root.read_dir()?.count() == 1 + usize::from(folder || occupied) + usize::from(keep);
    if !ok {
        eprintln!("{route:?} {len} 字节 {edit:?} 原名被占={occupied} 留稿={}", left.exists());
    }
    fs::remove_dir_all(root)?;
    Ok(ok)
}

#[test]
fn after_reading_moved() -> io::Result<()> {
    let mut wrong = [0; 3];
    for (errors, route) in wrong.iter_mut().zip([Route::Folder, Route::Drop, Route::Output]) {
        for len in [65536, 65537, 1048576] {
            for edit in [Edit::Read, Edit::RestoreTime, Edit::Rewrite] {
                *errors += usize::from(!moved(route, len, edit, false)?);
            }
            if !matches!(route, Route::Folder) {
                *errors += usize::from(!moved(route, len, Edit::RestoreTime, true)?);
            }
        }
    }
    eprintln!("读过首块后，目录、拖入、输出 9、12、12 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 3]);
    Ok(())
}

// RC/saving_together、Apple kqueue(2)。第一稿已经交付，放锁后又存了第二稿。
// 源又一次改名不能误报为旧稿写入，也不能掩盖同一批里旧句柄真正的等长改写。
#[test]
fn next_save_while_reading() -> io::Result<()> {
    let root = tests::empty_folder("reading-next");
    let dir = File::open(&root)?;
    let [from, doc, next, away, saved] = ["from", "doc", "next", "away", "doc (2)"].map(|n| root.join(n));
    let to = Spot { folder: dir.as_raw_fd(), path: &doc };
    let mut count = 0;
    for len in [65537, 1048576] {
        for close in [false, true] {
            for edit in [Edit::Read, Edit::RestoreTime] {
                let mut bytes = vec![1; len];
                fs::write(&doc, &bytes)?;
                fs::write(&from, "first")?;
                fs::write(&next, "second")?;
                let file = File::options().read(true).write(true).open(&doc)?;
                let source = File::open(&from)?;
                let held = Writes::covered(to, true, Some(source.as_raw_fd()))?.ok_or(io::ErrorKind::InvalidData)?;
                fs::rename(&from, &doc)?;
                let mut after = After::default();
                held.keep_if_needed(to, &mut after);
                if close {
                    drop(source);
                }
                fs::rename(&doc, &away)?;
                fs::rename(&next, &doc)?;
                NEXT.set(Some(Writer { when: "读过首块", file, edit, alias: None, block: None }));
                after.finish(to);
                written()?;
                assert_eq!(fs::read(&away)?, b"first");
                assert_eq!(fs::read(&doc)?, b"second");
                if matches!(edit, Edit::RestoreTime) {
                    bytes[..3].copy_from_slice(b"new");
                    assert_eq!(fs::read(&saved)?, bytes);
                    fs::remove_file(&saved)?;
                }
                assert_eq!(root.read_dir()?.count(), 2);
                count += 1;
            }
        }
    }
    eprintln!("放锁后又存一稿共 {count} 组");
    fs::remove_dir_all(root)
}
