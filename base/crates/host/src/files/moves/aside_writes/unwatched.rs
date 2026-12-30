// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple openat(2)、kqueue(2)、pwrite(2)。只让本线程的一次准备失败，不改进程上限。
//! SV/writing_7_MoveFileEx、link_open_target_replace。普通覆盖不能默默丢掉写者的稿件。
use super::*;
use crate::files::{link, Found, Place};
use crate::print::tests::print_while;
use base_nt::file::LinkHow;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::files::moves) enum Fault {
    Open,
    Queue,
    Register,
    Read,
}

thread_local! {
    static FAIL: Cell<Option<Fault>> = const { Cell::new(None) };
}

impl Fault {
    pub(in crate::files::moves) fn check(self) -> io::Result<()> {
        if FAIL.get() != Some(self) {
            return Ok(());
        }
        FAIL.set(None);
        let code = match self {
            Self::Open => libc::EMFILE,
            Self::Queue => libc::ENFILE,
            Self::Register => libc::ENOMEM,
            Self::Read => libc::EIO,
        };
        Err(io::Error::from_raw_os_error(code))
    }
}

#[derive(Clone, Copy, Debug)]
enum Save {
    Rename,
    Link,
    Print,
}

// 先让监听失败。若仍进了改名，别的写者正在最后核对后等长改写并还原时间。
// 拒绝覆盖时也让它完成同一次改写。两种顺序都从正名读回，随后再用原句柄试一次。
fn attempt(save: Save, fault: Fault, nested: bool, when: &'static str) -> io::Result<bool> {
    let root = tests::empty_folder(&format!("unwatched-{save:?}"));
    let [from, dst] = ["tmp", "dst"].map(|p| root.join(p));
    fs::create_dir(&dst)?;
    let dir = if nested { &dst } else { &root };
    let [doc, busy] = ["稿.pdf", "稿 (2).pdf"].map(|p| dir.join(p));
    fs::write(&from, "ours")?;
    fs::write(&doc, "old")?;
    fs::write(&busy, "busy")?;
    let source = opened(&from);
    let src = Metadata::direct(&from)?.file();
    let old = Metadata::direct(&doc)?.file();
    let file = File::options().write(true).open(&doc)?;
    let run = || -> io::Result<bool> {
        Ok(match save {
            Save::Rename => rename_to(&source, &doc, true).is_ok(),
            Save::Link => {
                let to = Place::Found(Found::at(doc.clone(), true, false)?);
                link(&source, to, LinkHow { replace: true, ..LinkHow::default() }).is_ok()
            }
            Save::Print => print_while(&doc, || Ok(()))? == Some(1),
        })
    };
    NEXT.set(Some(Writer { when, file, edit: Edit::RestoreTime, alias: None, block: None }));
    FAIL.set(Some(fault));
    let accepted = run()?;
    assert_eq!(FAIL.take(), None);
    let stopped = if let Some(writer) = NEXT.take() {
        writer.run()?;
        true
    } else {
        RESULT.take().ok_or(io::ErrorKind::InvalidData)??;
        false
    };
    let body = fs::read_to_string(&doc)?;
    let count = || -> io::Result<usize> { Ok(root.read_dir()?.count() + dst.read_dir()?.count()) };
    let mut ok = stopped
        && !accepted
        && body == "new"
        && Metadata::direct(&doc)?.file() == old
        && fs::read(&from)? == b"ours"
        && Metadata::direct(&from)?.file() == src
        && Metadata::direct(&from)?.nlink() == 1
        && source.storage().own_name().as_ref() == Some(&from)
        && fs::read(&busy)? == b"busy"
        && count()? == 4;
    if ok {
        let moved = matches!(save, Save::Rename);
        let printed = matches!(save, Save::Print);
        ok = run()?
            && fs::read_to_string(&doc)? == if printed { "private" } else { "ours" }
            && (Metadata::direct(&doc)?.file() == src) != printed
            && Metadata::direct(&doc)?.nlink() == 1 + u64::from(matches!(save, Save::Link))
            && source.storage().own_name().as_ref() == Some(if moved { &doc } else { &from })
            && from.exists() != moved
            && fs::read(&busy)? == b"busy"
            && count()? == 4 - usize::from(moved);
    }
    if !ok {
        eprintln!("{save:?} {fault:?} {when} 目标在子目录={nested} 交付={accepted} 正名={body}");
    }
    drop(source);
    fs::remove_dir_all(root)?;
    Ok(ok)
}

fn cases(save: Save) -> io::Result<()> {
    let mut count = 0;
    let mut wrong = 0;
    for fault in [Fault::Open, Fault::Queue, Fault::Register] {
        if matches!(save, Save::Print) && fault == Fault::Open {
            continue;
        }
        for nested in [true, false] {
            for when in ["覆盖前", "覆盖后"] {
                count += 1;
                wrong += usize::from(!attempt(save, fault, nested, when)?);
            }
        }
    }
    eprintln!("监听失败 {save:?} 共 {count} 组，错 {wrong} 组");
    assert_eq!(wrong, 0);
    Ok(())
}

#[test]
fn rename_denied() -> io::Result<()> {
    cases(Save::Rename)
}

#[test]
fn link_denied() -> io::Result<()> {
    cases(Save::Link)
}

#[test]
fn print_denied() -> io::Result<()> {
    cases(Save::Print)
}

// SV/writing_7_posix、link2_ex_open_target_posix，Apple openat(2)。明说 POSIX、
// 只盖链接本身、原本没有读权限时都不登记，不能因此拒绝原本能做的改名和建链接。
#[test]
fn no_watch_needed() -> io::Result<()> {
    use crate::files::{rename, Drives};
    use std::os::unix::fs::{symlink, PermissionsExt};
    let root = tests::empty_folder("cover-no-watch");
    let [from, doc, other] = ["tmp", "doc", "other"].map(|p| root.join(p));
    fs::write(&other, "untouched")?;
    for hard in [true, false] {
        for (posix, symbolic) in [(true, false), (false, true), (false, false)] {
            fs::write(&from, "ours")?;
            if symbolic {
                symlink("other", &doc)?;
            } else {
                fs::write(&doc, "old")?;
                if !posix {
                    fs::set_permissions(&doc, fs::Permissions::from_mode(0o200))?;
                }
            }
            let source = opened(&from);
            let how = LinkHow { replace: true, posix, ..LinkHow::default() };
            let to = Place::Found(Found::at(doc.clone(), true, false)?);
            FAIL.set(Some(Fault::Queue));
            let result = if hard {
                link(&source, to, how)
            } else {
                rename(&Drives::default(), &source, to, &"doc".encode_utf16().collect::<Vec<_>>(), how)
            };
            assert_eq!(FAIL.take(), Some(Fault::Queue));
            assert_eq!(result, Ok(()), "硬链接={hard} POSIX={posix} 目标是链接={symbolic}");
            assert_eq!(fs::read(&doc)?, b"ours");
            assert_eq!(fs::read(&other)?, b"untouched");
            assert_eq!(root.read_dir()?.count(), 2 + usize::from(hard));
            drop(source);
            fs::remove_file(&doc)?;
            if hard {
                fs::remove_file(&from)?;
            }
        }
    }
    fs::remove_dir_all(root)
}

// ADR 0353、Apple kqueue(2)、renameatx_np(2)。监听失败时拖入稿仍在原名上，
// 能监听了再试，未改的原稿才收走。FAT32、exFAT 不支持独占改名，照样收走。
#[test]
fn drop_needs_watch() -> io::Result<()> {
    use crate::files::moves::unheld_tests::NO_EXCL_OR_LINK;
    use crate::files::remains::DropStamp;
    let root = tests::empty_folder("drop-watch");
    let dir = File::open(&root)?;
    let path = root.join("图.png");
    for fault in [Some(Fault::Queue), Some(Fault::Register), None] {
        fs::write(&path, "ours")?;
        let old = DropStamp::of(&path.metadata()?).ok_or(io::ErrorKind::InvalidData)?.guard(&path);
        FAIL.set(fault);
        NO_EXCL_OR_LINK.set(fault.is_none());
        old.discard(&dir, &path);
        NO_EXCL_OR_LINK.set(false);
        assert_eq!(FAIL.take(), None);
        if fault.is_some() {
            assert_eq!(fs::read(&path)?, b"ours");
            assert_eq!(root.read_dir()?.count(), 1);
            old.discard(&dir, &path);
        }
        assert_eq!(root.read_dir()?.count(), 0);
    }
    fs::remove_dir(root)
}

// Apple NSFilePromiseProviderDelegate、kqueue(2)、renameatx_np(2)。写稿中断，
// 清理失败不能把原错误改成清理错误，也不能原地删。不支持独占改名的盘见 unheld_tests 的 output。
#[test]
fn output_cleanup_failure() -> io::Result<()> {
    use std::io::Write;
    let root = tests::empty_folder("failed-output-watch");
    let path = root.join("稿.pdf");
    for fault in [Fault::Queue, Fault::Register] {
        FAIL.set(Some(fault));
        let result = crate::print::promise(path.clone(), |f| {
            f.write_all(b"ours")?;
            Err(io::ErrorKind::Interrupted.into())
        });
        assert_eq!(FAIL.take(), None);
        assert_eq!(result.err().map(|e| e.kind()), Some(io::ErrorKind::Interrupted));
        assert!(!path.try_exists()?);
        assert_eq!(root.read_dir()?.count(), 1);
        let draft = root.read_dir()?.next().ok_or(io::ErrorKind::NotFound)??.path();
        assert_eq!(fs::read(&draft)?, b"ours");
        fs::remove_file(&draft)?;
    }
    fs::remove_dir(root)
}

// Apple pread(2)。本地稿在范围内读盘失败不降级成只听事件。访达不覆盖，根本不读旧稿。
#[test]
fn unreadable_original() -> io::Result<()> {
    use crate::files::Output;
    let root = tests::empty_folder("read-old");
    let [from, doc] = ["from", "doc"].map(|n| root.join(n));
    fs::create_dir(&from)?;
    let source = opened(&from);
    for len in [0, 1, 65536, 65537, 1048576, 1048577] {
        let bytes = vec![7; len];
        fs::write(&doc, &bytes)?;
        let old = Metadata::direct(&doc)?.file();
        let checked = (1..=1048576).contains(&len);
        FAIL.set(Some(Fault::Read));
        assert_eq!(Output::vacant(doc.clone()).err().map(|e| e.kind()), Some(io::ErrorKind::AlreadyExists));
        assert_eq!(FAIL.get(), Some(Fault::Read));
        let selected = Output::new(doc.clone());
        assert_eq!(selected.err().and_then(|e| e.raw_os_error()), checked.then_some(libc::EIO));
        assert_eq!(FAIL.take(), (!checked).then_some(Fault::Read));
        FAIL.set(Some(Fault::Read));
        let moved = rename_to(&source, &doc, true);
        assert_eq!(FAIL.take(), (!checked).then_some(Fault::Read));
        if checked {
            assert!(moved.is_err());
            assert_eq!(fs::read(&doc)?, bytes);
            assert_eq!(Metadata::direct(&doc)?.file(), old);
            assert_eq!(source.storage().own_name().as_ref(), Some(&from));
            assert_eq!(root.read_dir()?.count(), 2);
            assert_eq!(rename_to(&source, &doc, true), Ok(()));
        } else {
            assert_eq!(moved, Ok(()));
        }
        assert_eq!(root.read_dir()?.count(), 1);
        assert_eq!(rename_to(&source, &from, false), Ok(()));
    }
    drop(source);
    fs::remove_dir_all(root)
}

// Apple pread(2)。旧稿能读却报错，普通覆盖不能视为未改，恢复后原句柄仍可重试。
#[test]
fn reading_failed() -> io::Result<()> {
    let mut wrong = [0; 2];
    for (errors, save) in wrong.iter_mut().zip([Save::Rename, Save::Link]) {
        for nested in [false, true] {
            for when in ["覆盖前", "覆盖后"] {
                *errors += usize::from(!attempt(save, Fault::Read, nested, when)?);
            }
        }
    }
    eprintln!("初读失败，改名、硬链接各 4 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 2]);
    Ok(())
}
