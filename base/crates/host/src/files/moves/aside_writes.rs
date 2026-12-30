// SPDX-License-Identifier: LGPL-2.1-or-later
//! 与 a_folder_takes_the_name_of_a_file 一样走普通改名。Apple pwrite(2)、ftruncate(2)：
//! 目录项移开后，原来的描述符仍能写。本线程只在指定的一步做预排好的文件操作。
use super::*;
use crate::files::tests::{opened, rename_to};
use std::cell::Cell;
use std::fs::{self, File};
use std::os::unix::fs::FileExt;

#[derive(Clone, Copy, Debug)]
enum Edit {
    Read,
    Rewrite,
    RestoreTime,
    Append,
    Shorten,
}

struct Writer {
    when: &'static str,
    file: File,
    edit: Edit,
    alias: Option<PathBuf>,
    block: Option<PathBuf>,
}

thread_local! {
    static NEXT: Cell<Option<Writer>> = const { Cell::new(None) };
    static RESULT: Cell<Option<io::Result<()>>> = const { Cell::new(None) };
}

pub(super) fn step(at: &str) {
    super::draft::mapped::step(at);
    let Some(writer) = NEXT.take() else { return };
    if writer.when == at {
        RESULT.set(Some(writer.run()));
    } else {
        NEXT.set(Some(writer));
    }
}

impl Writer {
    fn run(self) -> io::Result<()> {
        let f = self.file;
        match self.edit {
            Edit::Read => f.read_exact_at(&mut [0; 3], 0)?,
            Edit::Rewrite => f.write_all_at(b"new", 0)?,
            Edit::RestoreTime => {
                let time = f.metadata()?.modified()?;
                f.write_all_at(b"new", 0)?;
                f.set_modified(time)?;
                assert_eq!(f.metadata()?.modified()?, time);
            }
            Edit::Append => f.write_all_at(b"+", 3)?,
            Edit::Shorten => f.set_len(1)?,
        }
        if let Some(path) = self.alias {
            fs::remove_file(path)?;
        }
        if let Some(path) = self.block {
            fs::write(path, "other")?;
        }
        Ok(())
    }
}

fn exercise(when: &'static str, edit: Edit, across: bool, alias: bool, block: bool) -> io::Result<bool> {
    let root = tests::empty_folder("aside-writes");
    let [from, dst, link, next] = ["from", "dst", "alias", "next"].map(|name| root.join(name));
    let dir = if across {
        fs::create_dir(&dst)?;
        &dst
    } else {
        &root
    };
    let [doc, busy, saved] = ["稿.txt", "稿 (2).txt", "稿 (3).txt"].map(|name| dir.join(name));
    fs::create_dir(&from)?;
    fs::write(from.join("note"), "ours")?;
    fs::write(&doc, "old")?;
    fs::write(&busy, "busy")?;
    let old = Metadata::direct(&doc)?.file();
    if alias {
        fs::hard_link(&doc, &link)?;
    }
    let file = File::options().read(true).write(true).open(if alias { &link } else { &doc })?;
    let source = opened(&from);
    NEXT.set(Some(Writer { when, file, edit, alias: alias.then_some(link), block: block.then(|| doc.clone()) }));
    let answer = rename_to(&source, &doc, true);
    RESULT.take().ok_or(io::ErrorKind::InvalidData)??;
    let expected = match edit {
        Edit::Read if !block => None,
        Edit::Read => Some("old"),
        Edit::Rewrite | Edit::RestoreTime => Some("new"),
        Edit::Append => Some("old+"),
        Edit::Shorten => Some("o"),
    };
    let body = fs::read_to_string(&saved).ok();
    let kept = Metadata::direct(&saved).ok().map(|m| m.file());
    let ours = if block { &from } else { &doc };
    let mut ok = answer.is_err() == block
        && body.as_deref() == expected
        && kept == expected.map(|_| old)
        && fs::read(&busy)? == b"busy"
        && fs::read(ours.join("note"))? == b"ours"
        && source.storage().own_name().as_ref() == Some(ours)
        && (!block || fs::read(&doc)? == b"other");
    let retry = rename_to(&source, &next, false);
    drop(source);
    ok &= retry.is_ok()
        && fs::read(next.join("note"))? == b"ours"
        && dir.read_dir()?.count() == 1 + usize::from(!across) + usize::from(block) + usize::from(expected.is_some());
    if !ok {
        eprintln!(
            "{when} {edit:?} 跨目录={across} 另名={alias} 阻挡={block} 答={answer:?} 留稿={body:?} 再改={retry:?}"
        );
    }
    fs::remove_dir_all(root)?;
    Ok(ok)
}

fn cases(edit: Edit) -> io::Result<()> {
    let mut count = 0;
    let mut wrong = 0;
    for when in ["藏起来以后", "拿走以后", "动手以前", "动完手"] {
        for across in [false, true] {
            for alias in [false, true] {
                if alias && matches!(edit, Edit::Read) {
                    continue;
                }
                for block in [false, true] {
                    if block && when == "动完手" {
                        continue;
                    }
                    count += 1;
                    wrong += usize::from(!exercise(when, edit, across, alias, block)?);
                }
            }
        }
    }
    eprintln!("移开后 {edit:?} 共 {count} 组，错 {wrong} 组");
    assert_eq!(wrong, 0);
    Ok(())
}

#[test]
fn read_only() -> io::Result<()> {
    cases(Edit::Read)
}

#[test]
fn rewrite() -> io::Result<()> {
    cases(Edit::Rewrite)
}

#[test]
fn restore_time() -> io::Result<()> {
    cases(Edit::RestoreTime)
}

#[test]
fn append() -> io::Result<()> {
    cases(Edit::Append)
}

#[test]
fn shorten() -> io::Result<()> {
    cases(Edit::Shorten)
}

// Apple openat(2)。只听写入，不读正文。登记时路径换了人或指到链接，不能拿别人的事件作准。
#[test]
fn watch_the_checked_file() -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let root = tests::empty_folder("aside-registration");
    let [doc, away] = ["doc", "away"].map(|p| root.join(p));
    let f = File::create_new(&doc)?;
    f.write_all_at(b"old", 0)?;
    let target = Target::of(Metadata::direct(&doc)?);
    let listen = || writes::Writes::start((&doc).into(), target);
    let watch = listen()?.ok_or(io::ErrorKind::InvalidData)?;
    fs::rename(&doc, &away)?;
    assert!(watch.quiet());
    assert!(listen()?.is_none());
    fs::write(&doc, "other")?;
    assert!(listen()?.is_none());
    fs::remove_file(&doc)?;
    symlink("away", &doc)?;
    assert!(listen()?.is_none());
    assert!(watch.quiet());
    let time = f.metadata()?.modified()?;
    f.write_all_at(b"new", 0)?;
    f.set_modified(time)?;
    assert_eq!(f.metadata()?.modified()?, time);
    assert!(!watch.quiet());
    fs::remove_dir_all(root)
}

// Swap/rename_across、ADR 0375。原目录换位，改写的旧稿也要留在原目录。
#[test]
fn edited_copy_follows_the_open_folder() -> io::Result<()> {
    let root = tests::empty_folder("aside-written-parent");
    let [from, dst, moved, other] = ["from", "dst", "moved", "other"].map(|p| root.join(p));
    for dir in [&from, &dst, &other] {
        fs::create_dir(dir)?;
    }
    fs::write(from.join("note"), "ours")?;
    fs::write(other.join("doc"), "neighbor")?;
    let doc = dst.join("doc");
    fs::write(&doc, "old")?;
    let old = Metadata::direct(&doc)?.file();
    let source = opened(&from);
    let file = File::options().write(true).open(&doc)?;
    new_parent::schedule(dst.clone(), false);
    NEXT.set(Some(Writer { when: "动完手", file, edit: Edit::RestoreTime, alias: None, block: None }));
    let result = rename_to(&source, &doc, true);
    RESULT.take().ok_or(io::ErrorKind::InvalidData)??;
    assert_eq!(result, Ok(()));
    assert_eq!(fs::read(moved.join("doc/note"))?, b"ours");
    let saved = moved.join("doc (2)");
    assert_eq!(Metadata::direct(&saved)?.file(), old);
    assert_eq!(fs::read(saved)?, b"new");
    assert_eq!(fs::read(&doc)?, b"neighbor");
    assert_eq!(dst.read_dir()?.count(), 1);
    assert_eq!(moved.read_dir()?.count(), 2);
    drop(source);
    fs::remove_dir_all(root)
}

// Apple open(2)。本机只写不可读的文件连 O_EVTONLY 也拒绝。此时还没有挪动任何名字。
#[test]
fn denied_before_displacing() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let root = tests::empty_folder("aside-denied");
    let [from, doc] = ["from", "doc"].map(|p| root.join(p));
    fs::create_dir(&from)?;
    fs::write(&doc, "old")?;
    let old = Metadata::direct(&doc)?.file();
    let source = opened(&from);
    fs::set_permissions(&doc, fs::Permissions::from_mode(0o200))?;
    let result = rename_to(&source, &doc, true);
    assert_eq!(result, Err(crate::files::Status::ACCESS_DENIED));
    assert_eq!(Metadata::direct(&doc)?.file(), old);
    assert_eq!(source.storage().own_name().as_ref(), Some(&from));
    assert_eq!(root.read_dir()?.count(), 2);
    drop(source);
    fs::remove_dir_all(root)
}

// Server 2025 的 SV/writing_*、Swap/hard_link。Mac 程序持有的描述符不在底座的共享表中。
// 在末次核对之后或 renameatx_np 刚返回时预排写入，只有丢了最后一个名字才需要克隆。
#[derive(Clone, Copy, Debug)]
enum Way {
    Rename,
    Fresh,
    Link,
}

#[derive(Clone, Copy, Debug)]
enum Other {
    None,
    Stays,
    Removed,
}

fn cover(way: Way, when: &'static str, edit: Edit, across: bool, other: Other) -> io::Result<bool> {
    use crate::files::{link, Found, Place};
    use base_nt::file::{LinkHow, DELETE};
    let root = tests::empty_folder("cover-writes");
    let [from, dst, alias] = ["from", "dst", "alias"].map(|p| root.join(p));
    fs::create_dir(&dst)?;
    let dir = if across { &dst } else { &root };
    let [doc, busy, saved] = ["稿.txt", "稿 (2).txt", "稿 (3).txt"].map(|p| dir.join(p));
    fs::write(&from, "ours")?;
    fs::write(&doc, "old")?;
    fs::write(&busy, "busy")?;
    let name = if matches!(other, Other::None) {
        &doc
    } else {
        fs::hard_link(&doc, &alias)?;
        &alias
    };
    let file = File::options().read(true).write(true).open(name)?;
    let old = Target::of(Metadata::direct(&doc)?);
    let src = Metadata::direct(&from)?.file();
    NEXT.set(Some(Writer {
        when,
        file,
        edit,
        alias: matches!(other, Other::Removed).then(|| alias.clone()),
        block: None,
    }));
    let ok = match way {
        Way::Fresh => {
            let file = File::open(&from)?;
            let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::InvalidData)?;
            let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
            let untold = Untold::new(Some(DELETE)).given(Duration::from_secs(60));
            let who = Mover { live: &live, seen: &seen, untold: &untold, moved: &mut || None };
            rename(who, &from, &doc, Onto::File(old))?.is_some()
        }
        Way::Rename => {
            let source = opened(&from);
            rename_to(&source, &doc, true).is_ok() && source.storage().own_name().as_ref() == Some(&doc)
        }
        Way::Link => {
            let source = opened(&from);
            let to = Place::Found(Found::at(doc.clone(), true, false)?);
            link(&source, to, LinkHow { replace: true, ..LinkHow::default() }).is_ok()
                && source.storage().own_name().as_ref() == Some(&from)
        }
    };
    RESULT.take().ok_or(io::ErrorKind::InvalidData)??;
    let written = match edit {
        Edit::Read => "old",
        Edit::Rewrite | Edit::RestoreTime => "new",
        Edit::Append => "old+",
        Edit::Shorten => "o",
    };
    let linked = matches!(way, Way::Link);
    let stays = matches!(other, Other::Stays);
    let copy = !stays && !matches!(edit, Edit::Read);
    let kept = fs::read_to_string(&saved).ok();
    let ok = ok
        && fs::read(&doc)? == b"ours"
        && Metadata::direct(&doc)?.file() == src
        && Metadata::direct(&doc)?.nlink() == 1 + u64::from(linked)
        && from.exists() == linked
        && (!linked || Metadata::direct(&from)?.file() == src)
        && fs::read(&busy)? == b"busy"
        && kept.as_deref() == copy.then_some(written)
        && (!copy || Metadata::direct(&saved)?.file() != old.file)
        && fs::read_to_string(&alias).ok().as_deref() == stays.then_some(written)
        && root.read_dir()?.count() + dst.read_dir()?.count()
            == 3 + usize::from(linked) + usize::from(stays) + usize::from(copy);
    if !ok {
        eprintln!("{way:?} {when} {edit:?} 跨目录={across} 另名={other:?} 留稿={kept:?}");
    }
    fs::remove_dir_all(root)?;
    Ok(ok)
}

fn covers(way: Way) -> io::Result<()> {
    let mut wrong = 0;
    let mut count = 0;
    for when in ["覆盖前", "覆盖后"] {
        for edit in [Edit::Read, Edit::Rewrite, Edit::RestoreTime, Edit::Append, Edit::Shorten] {
            for across in [false, true] {
                for other in [Other::None, Other::Stays, Other::Removed] {
                    count += 1;
                    wrong += usize::from(!cover(way, when, edit, across, other)?);
                }
            }
        }
    }
    eprintln!("覆盖 {way:?} 共 {count} 组，错 {wrong} 组");
    assert_eq!(wrong, 0);
    Ok(())
}

#[test]
fn cover_rename() -> io::Result<()> {
    covers(Way::Rename)
}

#[test]
fn cover_fresh() -> io::Result<()> {
    covers(Way::Fresh)
}

#[test]
fn cover_link() -> io::Result<()> {
    covers(Way::Link)
}

// Server 2025 的 Rename/open_1、open_3、SV/writing_7_posix 和 link2_ex_open_target_posix。
// 经底座打开，普通覆盖拒绝，显式 POSIX 替换允许旧句柄继续写，正名只看到新稿。
#[test]
fn registered_writer() -> io::Result<()> {
    use crate::files::{link, open_existing, rename, Drives, Found, Place, Status};
    use base_nt::file::{LinkHow, Open, Want, FILE_READ_DATA, FILE_WRITE_DATA, SYNCHRONIZE};
    for hard in [false, true] {
        for posix in [false, true] {
            let root = tests::empty_folder("cover-registered");
            let [from, doc] = ["from", "doc"].map(|p| root.join(p));
            fs::write(&from, "ours")?;
            fs::write(&doc, "old")?;
            let source = opened(&from);
            let found = Found::at(doc.clone(), true, false)?;
            let open = Open {
                access: FILE_READ_DATA | FILE_WRITE_DATA | SYNCHRONIZE,
                keeps_position: true,
                want: Want::File,
                share: 7,
                mode: 0x20,
            };
            let held = open_existing(&found, open, false, false)
                .map_err(|s| io::Error::other(format!("{s:?}")))?
                .ok_or(io::ErrorKind::NotFound)?;
            let file = File::from(held.storage().fd.try_clone()?);
            if posix {
                NEXT.set(Some(Writer {
                    when: "覆盖后",
                    file: file.try_clone()?,
                    edit: Edit::Append,
                    alias: None,
                    block: None,
                }));
            }
            let how = LinkHow { replace: true, posix, ..LinkHow::default() };
            let result = if hard {
                link(&source, Place::Found(found), how)
            } else {
                rename(&Drives::default(), &source, Place::Found(found), &"doc".encode_utf16().collect::<Vec<_>>(), how)
            };
            if posix {
                assert_eq!(result, Ok(()));
                RESULT.take().ok_or(io::ErrorKind::InvalidData)??;
            } else {
                assert_eq!(result, Err(Status::ACCESS_DENIED));
                file.write_all_at(b"+", 3)?;
            }
            let mut old = [0; 4];
            file.read_exact_at(&mut old, 0)?;
            assert_eq!(&old, b"old+");
            drop((source, held, file));
            assert_eq!(fs::read(&doc)?, if posix { b"ours" } else { b"old+" });
            assert_eq!(root.read_dir()?.count(), 1 + usize::from(hard || !posix));
            fs::remove_dir_all(root)?;
        }
    }
    Ok(())
}

// Swap/rename_across、hard_link。覆盖前目录换了位置，副本不能出现在邻居家。
#[test]
fn cover_follows_folder() -> io::Result<()> {
    use crate::files::{link, Found, Place};
    use base_nt::file::LinkHow;
    for hard in [true, false] {
        let root = tests::empty_folder("cover-folder");
        let [from, dst, moved, other] = ["from", "dst", "moved", "other"].map(|p| root.join(p));
        fs::create_dir(&dst)?;
        fs::create_dir(&other)?;
        fs::write(&from, "ours")?;
        fs::write(other.join("doc"), "neighbor")?;
        let doc = dst.join("doc");
        fs::write(&doc, "old")?;
        let source = opened(&from);
        let file = File::options().write(true).open(&doc)?;
        parent_tests::MOVE.set(Some(dst.clone()));
        NEXT.set(Some(Writer { when: "覆盖前", file, edit: Edit::RestoreTime, alias: None, block: None }));
        let result = if hard {
            let to = Place::Found(Found::at(doc.clone(), true, false)?);
            link(&source, to, LinkHow { replace: true, ..LinkHow::default() })
        } else {
            rename_to(&source, &doc, true)
        };
        assert_eq!(result, Ok(()));
        RESULT.take().ok_or(io::ErrorKind::InvalidData)??;
        assert_eq!(fs::read(moved.join("doc"))?, b"ours");
        assert_eq!(fs::read(moved.join("doc (2)"))?, b"new");
        assert_eq!(fs::read(&doc)?, b"neighbor");
        assert_eq!(dst.read_dir()?.count(), 1);
        assert_eq!(moved.read_dir()?.count(), 2);
        drop(source);
        fs::remove_dir_all(root)?;
    }
    Ok(())
}

mod print;
pub(super) mod reading;
pub(super) mod unwatched;

// 同时换稿和写旧件，两个留副本的理由只应得到一份副本。
pub(super) fn plan_rewrite(doc: &Path) -> io::Result<()> {
    let file = File::options().write(true).open(doc)?;
    NEXT.set(Some(Writer { when: "覆盖前", file, edit: Edit::RestoreTime, alias: None, block: None }));
    Ok(())
}

pub(super) fn written() -> io::Result<()> {
    RESULT.take().ok_or(io::ErrorKind::InvalidData)?
}
