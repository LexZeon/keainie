// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025，Linkroot/{below,whole}_delete_read_only{,_link}、basic_via_delete_readonly。
//! 查过名字才换稿或设只读，分别试整路径和目录句柄。时机是宿主自己的，拿实际打开的那份核对。
use super::*;
use base_nt::file::{Open, Want, DELETE};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;

fn how(access: u32) -> Open {
    Open { access, keeps_position: true, want: Want::File, share: 0, mode: 0x20 }
}

fn lookup(path: &Path, relative: bool) -> io::Result<Found> {
    let mut found = Found::at(path.to_path_buf(), true, true)?;
    if relative {
        let parent = path.parent().ok_or(io::ErrorKind::NotFound)?;
        found.within = Some(Within::Own(Arc::new(fs::File::open(parent)?.into())));
    }
    Ok(found)
}

fn answer(result: Result<Option<File<MacFile>>, Status>) -> Result<bool, Status> {
    result.map(|file| file.is_some())
}

#[test]
fn changed_before_delete() -> io::Result<()> {
    let mut wrong = Vec::new();
    for relative in [false, true] {
        for swap in [false, true] {
            for via in [false, true] {
                let (root, drives) = dispose_drive("protect-delete");
                let [doc, old, alias, link] = ["doc", "old", "alias", "link"].map(|s| root.join(s));
                fs::write(&doc, "before")?;
                symlink("doc", &link)?;
                let path = base_nt::dos::FilePath {
                    drive: b'C',
                    parts: vec![matching(if via { "link" } else { "doc" })],
                    must_be_folder: false,
                };
                let below = Below {
                    root: Arc::new(wrap(fs::File::open(&root)?.into(), true)?),
                    parts: path.parts.clone(),
                    must_be_folder: false,
                };
                let asked = if relative { Asked::from(&below) } else { Asked::from(&path) };
                let find = || find_to_open(&drives, asked, how(DELETE), false);
                let mut found = find().map_err(|s| io::Error::other(format!("{s:?}")))?;
                if swap {
                    fs::rename(&doc, &old)?;
                    fs::write(&doc, "after")?;
                }
                fs::hard_link(&doc, &alias)?;
                fs::set_permissions(&alias, fs::Permissions::from_mode(0o444))?;
                let id = identity(&alias)?.0;
                let mut first = true;
                let result = answer(until_settled(|| {
                    if !std::mem::take(&mut first) {
                        found = find()?;
                    }
                    open_existing(&found, how(DELETE), false, true)
                }));
                if result != Err(Status::CANNOT_DELETE) || identity(&doc).ok() != Some((id, 2)) {
                    wrong.push((relative, swap, via, result, doc.try_exists()?));
                }
                assert_eq!(fs::read_to_string(&alias)?, if swap { "after" } else { "before" });
                assert_eq!(fs::read_link(link)?, Path::new("doc"));
                if swap {
                    assert_eq!(fs::read(old)?, b"before");
                }
                assert!(!shares().contains_key(&id));
                fs::remove_dir_all(root)?;
            }
        }
    }
    eprintln!("关时删 8 组，错 {} 组 {wrong:?}", wrong.len());
    assert!(wrong.is_empty());
    Ok(())
}

#[test]
fn changed_before_overwrite() -> io::Result<()> {
    let mut wrong = Vec::new();
    for relative in [false, true] {
        for remove in [false, true] {
            let root = empty_folder("protect-cover");
            let [doc, old] = ["doc", "old"].map(|s| root.join(s));
            fs::write(&doc, "before")?;
            let found = lookup(&doc, relative)?;
            fs::rename(&doc, &old)?;
            fs::write(&doc, "after")?;
            let result = answer(open_existing(&found, how(DELETE | FILE_WRITE_DATA), true, remove));
            let kept = fs::read_to_string(&doc).ok();
            if result != Ok(false) || kept.as_deref() != Some("after") {
                wrong.push((relative, remove, result, kept));
            }
            // 可写新稿重新查名后仍能按要求覆盖，原件不变。
            let again = lookup(&doc, relative)?;
            assert_eq!(answer(open_existing(&again, how(DELETE | FILE_WRITE_DATA), true, remove)), Ok(true));
            assert_eq!(doc.try_exists()?, !remove);
            if !remove {
                assert!(fs::read(&doc)?.is_empty());
            }
            assert_eq!(fs::read(old)?, b"before");
            fs::remove_dir_all(root)?;
        }
    }
    eprintln!("换稿后首次打开 4 组，错 {} 组 {wrong:?}", wrong.len());
    assert!(wrong.is_empty());
    Ok(())
}

/// Apple fchmod(2)、open(2)。先拿到可写 fd 再设只读，Mac 仍允许从它清空。
#[test]
fn protected_after_open() -> io::Result<()> {
    let mut wrong = Vec::new();
    for relative in [false, true] {
        for (remove, bits) in [(true, 1), (false, 1), (false, 2), (false, 4)] {
            let root = empty_folder("protect-after");
            let doc = root.join("doc");
            fs::write(&doc, "before")?;
            let found = lookup(&doc, relative)?;
            let opened = Opened::at(found.spot(), libc::O_RDWR, names::moves())?;
            crate::winmeta::set_new(opened.fd.as_raw_fd(), bits).map_err(|s| io::Error::other(format!("{s:?}")))?;
            let result = answer(finish_open(
                &found,
                how(if remove { DELETE } else { FILE_WRITE_DATA }),
                OnOpen { empty: !remove, remove, over: (!remove).then_some(PLAIN) },
                opened,
                &found,
                None,
            ));
            let kept = fs::read_to_string(&doc).ok();
            let expected = if remove { Status::CANNOT_DELETE } else { Status::ACCESS_DENIED };
            if result != Err(expected) || kept.as_deref() != Some("before") {
                wrong.push((relative, remove, bits, result, kept));
            }
            assert!(!shares().contains_key(&found.metadata.file()));
            // 拒绝后独占读，查原稿内容和保护位。经同一打开只改属性，解除后重试。
            let reader = open_existing(&lookup(&doc, relative)?, how(FILE_READ_DATA | 0x100), false, false)
                .map_err(|s| io::Error::other(format!("{s:?}")))?
                .ok_or(io::ErrorKind::NotFound)?;
            let storage = reader.storage();
            let basic = storage.basic().map_err(|s| io::Error::other(format!("{s:?}")))?;
            assert_eq!(u32::from(basic[32]) & 7, bits);
            let mut clear = [0; 40];
            clear[32] = 0x80;
            assert_eq!(base_nt::file::basic_from(&clear).and_then(|set| storage.set_basic(set)), Ok(()));
            drop(reader);
            let retry = lookup(&doc, relative)?;
            assert_eq!(
                answer(open_existing_with(&retry, how(DELETE | FILE_WRITE_DATA), !remove, remove, Some(PLAIN), None)),
                Ok(true)
            );
            assert_eq!(doc.try_exists()?, !remove);
            if !remove {
                assert!(fs::read(&doc)?.is_empty());
            }
            fs::remove_dir_all(root)?;
        }
    }
    eprintln!("打开后设保护属性 8 组，错 {} 组 {wrong:?}", wrong.len());
    assert!(wrong.is_empty());
    Ok(())
}

/// ADR 0251。只量同一份普通文件的普通覆盖和关时删除，建回文件算在删除里。
#[test]
#[ignore = "手动量打开和关闭的时间"]
fn opening_cost() -> io::Result<()> {
    let root = empty_folder("protect-cost");
    let doc = root.join("doc");
    for remove in [false, true] {
        let mut times = Vec::new();
        fs::write(&doc, "")?;
        let how = how(if remove { DELETE } else { FILE_WRITE_DATA });
        for _ in 0..7 {
            let start = std::time::Instant::now();
            for _ in 0..500 {
                let found = lookup(&doc, false)?;
                assert_eq!(answer(open_existing_with(&found, how, !remove, remove, Some(PLAIN), None)), Ok(true));
                if remove {
                    fs::File::create_new(&doc)?;
                }
            }
            times.push(start.elapsed().as_nanos() / 500);
        }
        times.sort_unstable();
        eprintln!("关时删={remove} 每次纳秒 {times:?}");
    }
    fs::remove_dir_all(root)
}
