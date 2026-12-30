// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0353、Apple rename(2)、link(2)、pwrite(2)、微软 SetFileTime。
//! 在末次核对后依次执行编辑器的动作，不靠两个线程碰时机。两条清理路径用独立目录。
use super::*;
use std::cell::Cell;
use std::os::unix::fs::{symlink, FileExt, PermissionsExt};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Edit {
    Save,
    Symlink,
    HardLink,
    SameTime,
    Shorten,
    Mode,
    Parent,
    Read([u8; 4]),
    Occupied,
}

struct Plan {
    after: bool,
    edit: Edit,
    path: PathBuf,
    writer: File,
}

thread_local! {
    static NEXT: Cell<Option<Plan>> = const { Cell::new(None) };
}

pub(in crate::files) fn step(after: bool) -> io::Result<()> {
    super::super::moves::mapped::step(if after { "已移开" } else { "将移开" });
    let Some(plan) = NEXT.take() else { return Ok(()) };
    if after != plan.after {
        NEXT.set(Some(plan));
        return Ok(());
    }
    let Plan { edit, path, writer, .. } = plan;
    let next = path.with_file_name("next");
    match edit {
        Edit::Save => fs::rename(next, path),
        Edit::Symlink => {
            let tmp = path.with_file_name("tmp");
            symlink("next", &tmp)?;
            fs::rename(tmp, path)
        }
        Edit::HardLink => fs::hard_link(&path, path.with_file_name("alias")),
        Edit::Occupied => {
            writer.write_all_at(b"late", 0)?;
            fs::rename(next, path)
        }
        Edit::SameTime => {
            let old = writer.metadata()?.modified()?;
            writer.write_all_at(b"mine", 0)?;
            writer.set_modified(old)
        }
        Edit::Shorten => writer.set_len(2),
        Edit::Mode => writer.set_permissions(fs::Permissions::from_mode(0o400)),
        Edit::Parent => {
            let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            fs::rename(dir, dir.with_file_name("moved"))?;
            fs::create_dir(dir)?;
            fs::write(path, "mine")
        }
        Edit::Read(expected) => {
            let mut buf = [0; 4];
            writer.read_exact_at(&mut buf, 0)?;
            assert_eq!(buf, expected);
            Ok(())
        }
    }
}

fn exercise(restart: bool, edit: Edit, after: bool, name: &str) -> io::Result<bool> {
    let (home, dir) = tests::drop_folder(if after { 141 } else { 139 })?;
    let path = dir.join(name);
    let next = dir.join("next");
    fs::write(&path, "ours")?;
    fs::write(&next, "mine")?;
    let new = next.metadata()?.ino();
    if edit == Edit::Occupied {
        fs::write(dir.join("图 (2).png"), "busy")?;
    }
    let open = File::open(&dir)?;
    let writer = File::options().read(true).write(true).open(&path)?;
    let old = writer.metadata()?;
    let pid = std::process::id();
    let ticket = record(&home, pid, &path, &old)?;
    let guard = DropStamp::of(&old).ok_or(io::ErrorKind::InvalidData)?.guard(&path);
    NEXT.set(Some(Plan { after, edit, path: path.clone(), writer }));
    if restart {
        collect(&home, pid, &ticket.0, false)?;
        assert!(!ticket.0.try_exists()?);
    } else {
        guard.discard(&open, &path);
    }
    drop(ticket);
    let ran = NEXT.take().is_none();
    let identity = path.symlink_metadata().ok().map(|m| m.ino());
    let body = fs::read(&path).ok();
    let alias = dir.join("alias");
    let count = fs::read_dir(&dir)?.count();
    let ok = ran
        && match edit {
            Edit::Occupied => {
                let kept = dir.join("图 (3).png");
                identity == Some(new)
                    && body.as_deref() == Some(b"mine")
                    && count == 3
                    && fs::read(dir.join("图 (2).png"))? == b"busy"
                    && fs::read(&kept)? == b"late"
                    && kept.metadata()?.ino() == old.ino()
            }
            Edit::Save => identity == Some(new) && body.as_deref() == Some(b"mine") && count == 1,
            Edit::Symlink => fs::read_link(&path).ok().as_deref() == Some(Path::new("next")) && count == 2,
            Edit::Parent => {
                body.as_deref() == Some(b"mine")
                    && count == 1
                    && dir.with_file_name("moved").join("next").metadata()?.ino() == new
            }
            Edit::Read(_) => identity.is_none() && count == 1,
            _ => {
                let wanted: &[u8] = match edit {
                    Edit::SameTime => b"mine",
                    Edit::Shorten => b"ou",
                    _ => b"ours",
                };
                identity == Some(old.ino())
                    && body.as_deref() == Some(wanted)
                    && count == 2 + usize::from(edit == Edit::HardLink)
                    && (edit != Edit::HardLink || alias.metadata()?.nlink() == 2)
                    && (edit != Edit::Mode || path.metadata()?.mode() & 0o777 == 0o400)
            }
        };
    if !ok {
        eprintln!("凭据={restart} 移开后={after} {edit:?} 字节数={} 留稿={body:?} 项数={count}", name.len());
    }
    fs::remove_dir_all(home)?;
    Ok(ok)
}

#[test]
fn after_check() -> io::Result<()> {
    let mut wrong = [0; 2];
    let long = format!("{}.txt", "a".repeat(251));
    for restart in [false, true] {
        for name in ["图.png", long.as_str()] {
            for edit in [
                Edit::Save,
                Edit::Symlink,
                Edit::HardLink,
                Edit::SameTime,
                Edit::Shorten,
                Edit::Mode,
                Edit::Parent,
                Edit::Read(*b"ours"),
            ] {
                wrong[usize::from(restart)] += usize::from(!exercise(restart, edit, false, name)?);
            }
        }
    }
    eprintln!("核对后各 16 组，正常和重开错 {wrong:?}");
    assert_eq!(wrong, [0, 0]);
    Ok(())
}

// Apple renameatx_np(2)：临时名已经移开，再看经旧句柄写的内容。
// 另一位写者同时占回正名时，原稿要越过已有人用的二号，放到三号。
#[test]
fn after_move() -> io::Result<()> {
    let mut wrong = [0; 2];
    for restart in [false, true] {
        for edit in [
            Edit::Save,
            Edit::Symlink,
            Edit::Occupied,
            Edit::SameTime,
            Edit::Shorten,
            Edit::Mode,
            Edit::Parent,
            Edit::Read(*b"ours"),
        ] {
            wrong[usize::from(restart)] += usize::from(!exercise(restart, edit, true, "图.png")?);
        }
    }
    eprintln!("移开后各 8 组，正常和重开错 {wrong:?}");
    assert_eq!(wrong, [0, 0]);
    Ok(())
}

#[test]
#[ignore = "手动量清理未改的拖入稿"]
fn cost() -> io::Result<()> {
    let (home, dir) = tests::drop_folder(140)?;
    let open = File::open(&dir)?;
    for restart in [false, true] {
        let mut samples = [0; 7];
        for sample in &mut samples {
            let mut files = Vec::new();
            for i in 0..100 {
                let path = dir.join(format!("稿{i}.txt"));
                fs::write(&path, "ours")?;
                let m = path.metadata()?;
                let ticket = record(&home, std::process::id(), &path, &m)?;
                let guard = DropStamp::of(&m).ok_or(io::ErrorKind::InvalidData)?.guard(&path);
                files.push((path, guard, ticket));
            }
            let now = Instant::now();
            for (path, stamp, ticket) in &files {
                if restart {
                    collect(&home, std::process::id(), &ticket.0, false)?;
                } else {
                    stamp.discard(&open, path);
                }
            }
            *sample = now.elapsed().as_nanos() / 100;
            assert_eq!(dir.read_dir()?.count(), 0);
        }
        samples.sort_unstable();
        eprintln!("凭据={restart} 每份 {} 纳秒 {samples:?}", samples[3]);
    }
    fs::remove_dir_all(home)
}

// ADR 0353、真机 dragreal 的 Enter、Apple mmap(2)。先记下交付时的状态，
// 再从收件人手里的共享映射改一个字节。正常退出和重开都等到清理完才撤映射。
fn mapped_case(restart: bool, when: &'static str, len: usize, offset: usize, occupied: bool) -> io::Result<bool> {
    use super::super::moves::mapped;
    let (home, dir) = tests::drop_folder(142)?;
    let path = dir.join("图.png");
    let mut bytes = vec![1; len];
    fs::write(&path, &bytes)?;
    let open = File::open(&dir)?;
    let old = path.metadata()?;
    let stamp = DropStamp::of(&old).ok_or(io::ErrorKind::InvalidData)?.guard(&path);
    let pid = std::process::id();
    let ticket = record_with(&home, pid, &path, &old, Some(stamp))?;
    let writer = File::options().read(true).write(true).open(&path)?;
    mapped::arm(&writer, len, when, offset)?;
    mapped::step("交付后");
    let kept = if occupied {
        fs::write(dir.join("图 (2).png"), "busy")?;
        fs::write(dir.join("next"), "mine")?;
        NEXT.set(Some(Plan { after: true, edit: Edit::Save, path: path.clone(), writer }));
        dir.join("图 (3).png")
    } else {
        drop(writer);
        path.clone()
    };
    if restart {
        collect(&home, pid, &ticket.0, false)?;
        assert!(!ticket.0.try_exists()?);
    } else {
        stamp.discard(&open, &path);
    }
    drop(ticket);
    let changed = mapped::changed();
    let saved = kept.metadata().ok().map(|m| m.ino());
    bytes[offset] = 9;
    let ok = NEXT.take().is_none()
        && changed == (when != "不改")
        && if changed {
            saved == Some(old.ino())
                && fs::read(&kept)? == bytes
                && if occupied {
                    fs::read(&path)? == b"mine"
                        && fs::read(dir.join("图 (2).png"))? == b"busy"
                        && dir.read_dir()?.count() == 3
                } else {
                    dir.read_dir()?.count() == 1
                }
        } else {
            dir.read_dir()?.count() == 0
        };
    if !ok {
        eprintln!("凭据={restart} {when} {len} 字节偏移 {offset} 占名={occupied} 原件还在={}", saved.is_some());
    }
    fs::remove_dir_all(home)?;
    Ok(ok)
}

#[test]
fn mapped_cleanup() -> io::Result<()> {
    let mut total = 0;
    for restart in [false, true] {
        let mut wrong = [0; 5];
        for (errors, (when, occupied)) in wrong.iter_mut().zip([
            ("交付后", false),
            ("将移开", false),
            ("已移开", false),
            ("已移开", true),
            ("不改", false),
        ]) {
            for (len, offset) in [(1, 0), (4097, 4096), (16385, 16384), (65536, 0), (65536, 32768), (65536, 65535)] {
                *errors += usize::from(!mapped_case(restart, when, len, offset, occupied)?);
            }
        }
        eprintln!("凭据={restart} 映射各 6 组，交付后、移开前、移开后、占名、未改错 {wrong:?}");
        total += wrong.iter().sum::<usize>();
    }
    assert_eq!(total, 0);
    Ok(())
}

pub(in crate::files) mod output;

// ADR 0353、Apple mmap(2)。交付后和移开后再写分别要靠交付凭据和移开前的正文发现。
#[test]
fn multi_block_drop() -> io::Result<()> {
    let mut wrong = [0; 2];
    for (errors, restart) in wrong.iter_mut().zip([false, true]) {
        for (len, offset) in [(65537, 0), (131072, 65536), (1048576, 1048575)] {
            for when in ["交付后", "将移开", "已移开", "不改"] {
                *errors += usize::from(!mapped_case(restart, when, len, offset, when == "已移开")?);
            }
        }
    }
    eprintln!("分块拖入两路各 12 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 2]);
    Ok(())
}
