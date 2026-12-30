// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 NtCreateFile/create、open_if_keeps、NtOpenFile/missing。
//! Apple unlink(2)、rename(2)：原描述符还能写，最后一个名字却可能已经没了。
//! Mac 端直接动文件，不打底座的改名记号。
use super::*;
use base_nt::file::{Open, Want, DELETE};
use std::{cell::Cell, fs, path::PathBuf};

#[derive(Clone, Copy, Debug)]
enum Change {
    Unlink,
    Replace,
    Move,
    Alias,
}

thread_local! {
    static NEXT: Cell<Option<(bool, PathBuf, Change)>> = const { Cell::new(None) };
    static ORIGINAL: Cell<Option<Id>> = const { Cell::new(None) };
}

pub(crate) fn remove_during_open(doc: PathBuf, replace: bool) {
    NEXT.set(Some((true, doc, if replace { Change::Replace } else { Change::Unlink })));
}

// 两个时机，打开后还没登记，或登记和共享检查都已完成。
pub(in crate::files) fn change(late: bool) -> io::Result<()> {
    let Some((after, doc, what)) = NEXT.take() else { return Ok(()) };
    if late != after {
        NEXT.set(Some((after, doc, what)));
        return Ok(());
    }
    ORIGINAL.set(Some(identity(&doc)?.0));
    let old = doc.with_file_name("old");
    match what {
        Change::Unlink => fs::remove_file(doc),
        Change::Replace => {
            fs::write(&old, "other")?;
            fs::rename(old, doc)
        }
        Change::Move => fs::rename(doc, old),
        Change::Alias => {
            fs::hard_link(&doc, old)?;
            fs::remove_file(doc)
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Way {
    Create,
    Write,
    Append,
}

impl Way {
    fn once(
        self,
        root: &std::path::Path,
        drives: &Drives,
        asked: Asked,
        remove: bool,
    ) -> Result<Option<File<MacFile>>, Status> {
        let access = if matches!(self, Self::Append) { FILE_APPEND_DATA } else { FILE_WRITE_DATA };
        let how = Open {
            access: access | if remove { DELETE } else { 0 },
            keeps_position: true,
            want: Want::File,
            share: 0,
            mode: 0x20,
        };
        if matches!(self, Self::Create) {
            let within = match asked.from {
                From::Drive(_) => None,
                From::Open(below) => Some(Within::Handle(below.root.clone())),
            };
            let at = Inside { folder: root, direct: true, within: within.as_ref() };
            return make(at, "doc", false, how, remove, 0).map(Some);
        }
        open_once(drives, asked, how, false, remove)
    }

    fn write(self, file: &MacFile) -> Result<(), Status> {
        let data = b"saved".as_ptr() as u64;
        if matches!(self, Self::Append) {
            file.append(data, 5)
        } else {
            file.write_here(data, 5)
        }
    }
}

fn exercise(way: Way, changes: &[Change]) -> io::Result<()> {
    let mut wrong = Vec::new();
    let mut count = 0;
    for &what in changes {
        for late in [false, true] {
            for relative in [false, true] {
                for remove in [false, true] {
                    count += 1;
                    let mut tries = 0;
                    loop {
                        let root = empty_folder(&format!("orphan-{way:?}-{what:?}"));
                        let doc = root.join("doc");
                        if !matches!(way, Way::Create) {
                            fs::write(&doc, "old")?;
                        }
                        let drives = Drives::default();
                        drives.give(root.clone(), root.join("none"));
                        let path = dos(r"C:\doc");
                        let below = Below {
                            root: Arc::new(wrap(fs::File::open(&root)?.into(), true)?),
                            parts: path.parts.clone(),
                            must_be_folder: false,
                        };
                        let asked = if relative { Asked::from(&below) } else { Asked::from(&path) };
                        NEXT.set(Some((late, doc.clone(), what)));
                        let once = || way.once(&root, &drives, asked, remove);
                        let before = names::moves();
                        let result = once();
                        let disturbed = names::moves() != before;
                        assert!(NEXT.take().is_none());
                        let id = ORIGINAL.take().ok_or(io::ErrorKind::NotFound)?;
                        let lost = matches!(what, Change::Unlink | Change::Replace);
                        let expected = match (lost, way) {
                            // names 规矩 4，带删除权的打开在登记前已失去原名，会先要求重找。
                            (false, Way::Write | Way::Append) if !late && remove => Ok(false),
                            (false, _) => Ok(true),
                            (true, Way::Create) => Err(Status::OBJECT_NAME_COLLISION),
                            _ => Ok(false),
                        };
                        let got = result.as_ref().map(Option::is_some).map_err(|e| *e);
                        // names 规矩 4：同时跑的别的测试也在动名字，这一回答「重找」不算错，整组重做，不放宽答案。
                        if disturbed && got == Ok(false) && expected == Ok(true) {
                            tries += 1;
                            assert!(tries < 1000, "一直有人动名字");
                            drop(below);
                            fs::remove_dir_all(root)?;
                            continue;
                        }
                        let written = if let Ok(Some(file)) = result {
                            let storage = file.storage();
                            let links = storage.stat().unwrap().st_nlink;
                            let wrote = way.write(storage);
                            Some((links, wrote))
                        } else {
                            None
                        };
                        if got != expected {
                            wrong.push((what, late, relative, remove, got, written));
                        }
                        assert!(!shares().contains_key(&id));
                        if matches!(what, Change::Replace) {
                            assert_eq!(fs::read(&doc)?, b"other");
                        } else {
                            assert!(!doc.try_exists()?);
                        }
                        if !lost && !remove {
                            assert_eq!(written, Some((1, Ok(()))));
                            assert_eq!(
                                fs::read_to_string(root.join("old"))?,
                                if matches!(way, Way::Append) { "oldsaved" } else { "saved" }
                            );
                        }
                        drop(below);
                        fs::remove_dir_all(root)?;
                        break;
                    }
                }
            }
        }
    }
    eprintln!("{way:?} {changes:?} 共 {count} 组，错 {} 组，首错 {:?}", wrong.len(), wrong.first());
    assert!(wrong.is_empty());
    Ok(())
}

#[test]
fn create() -> io::Result<()> {
    exercise(Way::Create, &[Change::Unlink, Change::Replace])
}

#[test]
fn write() -> io::Result<()> {
    exercise(Way::Write, &[Change::Unlink, Change::Replace])
}

#[test]
fn append() -> io::Result<()> {
    exercise(Way::Append, &[Change::Unlink, Change::Replace])
}

#[test]
fn still_named() -> io::Result<()> {
    for way in [Way::Create, Way::Write, Way::Append] {
        exercise(way, &[Change::Move, Change::Alias])?;
    }
    Ok(())
}

#[test]
#[ignore = "手动量普通写开和新建时间"]
fn cost() -> io::Result<()> {
    let root = empty_folder("orphan-cost");
    let drives = Drives::default();
    drives.give(root.clone(), root.join("none"));
    let path = dos(r"C:\doc");
    for way in [Way::Create, Way::Write, Way::Append] {
        if matches!(way, Way::Write) {
            fs::write(root.join("doc"), "old")?;
        }
        let mut times = Vec::new();
        for _ in 0..7 {
            let start = std::time::Instant::now();
            for _ in 0..300 {
                let file = way
                    .once(&root, &drives, Asked::from(&path), false)
                    .map_err(|s| io::Error::other(format!("{s:?}")))?;
                assert!(file.is_some());
                drop(file);
                if matches!(way, Way::Create) {
                    fs::remove_file(root.join("doc"))?;
                }
            }
            times.push(start.elapsed().as_nanos() / 300);
        }
        times.sort_unstable();
        eprintln!("{way:?} 每次纳秒 {}", times[3]);
    }
    fs::remove_dir_all(root)
}
