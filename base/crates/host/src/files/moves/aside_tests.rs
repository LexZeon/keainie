// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 Rename/other_name_3、Swap/rename_across，Apple renameatx_np(2)、unlinkat(2)。
//! 直接调改名这一步，不拿名字锁。移开旧稿用的临时名也会重名，也可能被另一份文件占去。
use super::{
    tests::{empty_folder, STEP_IN},
    *,
};
use std::fs;
use std::os::unix::fs::MetadataExt;

#[test]
fn occupied_aside() -> io::Result<()> {
    let root = empty_folder("aside-busy");
    let doc = root.join("doc");
    fs::write(&doc, "old")?;
    let id = Metadata::direct(&doc)?.file();
    let busy = unused_beside(&doc, true)?;
    fs::write(&busy, "other")?;
    let mine = |at: Spot| Metadata::direct(at).is_ok_and(|now| now.file() == id);
    let away = take_away_as((&doc).into(), busy.clone(), &mine)?.ok_or(io::ErrorKind::NotFound)?;
    away.back();
    let result = (fs::read_to_string(&doc).ok(), fs::read_to_string(busy).ok(), root.read_dir()?.count());
    fs::remove_dir_all(root)?;
    assert_eq!(result, (Some("old".into()), Some("other".into()), 2));
    Ok(())
}

fn with_aside(dir: &Path, change: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    for entry in dir.read_dir()? {
        let entry = entry?;
        if aside(&entry.file_name()).is_some() {
            return change(&entry.path());
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

fn changed_aside(folder: bool, step: &'static str) -> io::Result<()> {
    let root = empty_folder(&format!("aside-reuse-{folder}-{step}"));
    let [from, to, new, kept] = ["from", "to", "new", "kept"].map(|name| root.join(name));
    fs::write(&to, "old")?;
    if folder {
        fs::create_dir(&from)?;
        fs::write(from.join("note"), "ours")?;
    } else {
        fs::hard_link(&to, &from)?;
    }
    fs::write(&new, "other")?;
    let id = new.metadata()?.ino();
    let file = fs::File::open(&from)?;
    let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
    let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
    let old = Target::of(Metadata::direct(&to)?);
    let other = live.look(&to);
    let dir = root.clone();
    let success = step == "动完手";
    STEP_IN.set(Some(Box::new(move |at| {
        if at == step {
            assert!(with_aside(&dir, |path| {
                fs::rename(path, dir.join("kept"))?;
                fs::rename(&new, path)?;
                if !success {
                    fs::write(dir.join("to"), "taken")?;
                }
                Ok(())
            })
            .is_ok());
        }
    })));
    let who = Mover { live: &live, seen: &seen, untold: &Untold::new(None), moved: &mut || None };
    let done = if folder {
        rename(who, &from, &to, Onto::File(old))
    } else {
        take_place_of(who, &from, (&to, &other.ok_or(io::ErrorKind::NotFound)?), &to, &mut None)
    };
    STEP_IN.set(None);
    if success {
        assert_eq!(done?, Some(()));
        assert!(!from.try_exists()?);
    } else {
        assert_eq!(done.err().and_then(|e| e.raw_os_error()), Some(libc::EEXIST));
        assert_eq!(fs::read(&to)?, b"taken");
    }
    let ours = if success { &to } else { &from };
    assert!(live.holds(ours));
    if folder {
        assert_eq!(fs::read(ours.join("note"))?, b"ours");
    }
    assert_eq!(fs::read(kept)?, b"old");
    let mut found = None;
    for entry in root.read_dir()? {
        let entry = entry?;
        if entry.metadata()?.ino() == id {
            found = Some((is_aside(&entry.file_name()), fs::read_to_string(entry.path())?));
        }
    }
    fs::remove_dir_all(root)?;
    assert_eq!(found, Some((true, "other".into())), "{folder} {step}");
    Ok(())
}

#[test]
fn link_after_move() -> io::Result<()> {
    changed_aside(false, "动完手")
}

#[test]
fn folder_after_move() -> io::Result<()> {
    changed_aside(true, "动完手")
}

#[test]
fn link_when_blocked() -> io::Result<()> {
    changed_aside(false, "动手以前")
}

#[test]
fn folder_when_blocked() -> io::Result<()> {
    changed_aside(true, "动手以前")
}

// 规矩 4。原来的链接挪走后再给同一个文件加一个新名字，不能当成原来的删掉或放回。
#[test]
fn another_link_on_aside() -> io::Result<()> {
    let root = empty_folder("aside-another");
    let [from, to, kept] = ["from", "to", "kept"].map(|name| root.join(name));
    fs::write(&from, "old")?;
    fs::hard_link(&from, &to)?;
    let file = fs::File::open(&from)?;
    let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
    let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
    let other = live.look(&to).ok_or(io::ErrorKind::NotFound)?;
    let dir = root.clone();
    STEP_IN.set(Some(Box::new(move |at| {
        if at == "动完手" {
            assert!(with_aside(&dir, |path| {
                fs::rename(path, dir.join("kept"))?;
                fs::hard_link(dir.join("to"), path)
            })
            .is_ok());
        }
    })));
    let who = Mover { live: &live, seen: &seen, untold: &Untold::new(None), moved: &mut || None };
    let done = take_place_of(who, &from, (&to, &other), &to, &mut None);
    STEP_IN.set(None);
    assert_eq!(done?, Some(()));
    assert_eq!(to.metadata()?.nlink(), 3);
    assert!(live.same_age(&kept, &other));
    with_aside(&root, |path| {
        assert!(live.holds(path));
        assert!(!live.same_age(path, &other));
        Ok(())
    })?;
    fs::remove_dir_all(root)
}

// Rename/readonly_1。核对后才被设成只读，目录已经改过去了，按规矩 2 留下旧稿。
#[test]
fn protected_aside() -> io::Result<()> {
    let root = empty_folder("aside-protected");
    let [from, to, saved] = ["from", "to", "to (2)"].map(|name| root.join(name));
    fs::create_dir(&from)?;
    fs::write(&to, "old")?;
    let file = fs::File::open(&from)?;
    let live = Live::of(file.as_raw_fd(), true).ok_or(io::ErrorKind::NotFound)?;
    let seen = live.look(&from).ok_or(io::ErrorKind::NotFound)?;
    let old = Target::of(Metadata::direct(&to)?);
    let dir = root.clone();
    STEP_IN.set(Some(Box::new(move |at| {
        if at == "动完手" {
            assert!(with_aside(&dir, |path| {
                let mut mode = path.metadata()?.permissions();
                mode.set_readonly(true);
                fs::set_permissions(path, mode)
            })
            .is_ok());
        }
    })));
    let who = Mover { live: &live, seen: &seen, untold: &Untold::new(None), moved: &mut || None };
    let done = rename(who, &from, &to, Onto::File(old));
    STEP_IN.set(None);
    assert_eq!(done?, Some(()));
    assert!(live.holds(&to));
    assert_eq!(fs::read(&saved)?, b"old");
    assert_eq!(Metadata::direct(&saved)?.file(), old.file);
    assert!(saved.metadata()?.permissions().readonly());
    fs::remove_dir_all(root)
}

// 规矩 3 和 Apple unlinkat(2)。看完占位链接后，同名的普通文件不能跟着被删。
#[test]
fn replaced_holding_survives_recovery() -> io::Result<()> {
    use std::os::fd::AsFd;
    let dir = empty_folder("holding-replaced");
    let folder = fs::File::open(&dir)?;
    let name = format!(".keainie-{}-ab-1-稿.tmp", std::process::id());
    let at = dir.join(&name);
    std::os::unix::fs::symlink(held_link("缺件"), &at)?;
    let new = dir.join("new");
    fs::write(&new, "新稿")?;
    let id = new.metadata()?.ino();
    let target = at.clone();
    let item = temporary(name.as_ref()).ok_or(io::ErrorKind::InvalidData)?;
    STEP_IN.set(Some(Box::new(move |step| {
        if step == "认出旧占位" {
            assert!(fs::rename(&new, &target).is_ok());
        }
    })));
    let done = put_back(folder.as_fd(), item);
    STEP_IN.set(None);
    let found = at.metadata().ok().map(|m| m.ino());
    assert_eq!((done, found), (Leftover::Stays, Some(id)));
    assert_eq!(fs::read_to_string(at)?, "新稿");
    assert!(!dir.join("稿").try_exists()?);
    fs::remove_dir_all(dir)
}

// readlinkat(2) 交回链接里的原文。取走以后才换上来的普通链接，指向相同也不能删。
#[test]
fn ordinary_link_survives_a_holding_cleanup() -> io::Result<()> {
    let dir = empty_folder("holding-ordinary");
    let at = dir.join("入口");
    let new = dir.join("new");
    std::os::unix::fs::symlink(held_link("稿"), &at)?;
    std::os::unix::fs::symlink("./稿", &new)?;
    let id = new.symlink_metadata()?.ino();
    let root = dir.clone();
    STEP_IN.set(Some(Box::new(move |step| {
        if step == "藏起来以后" {
            assert!(with_aside(&root, |path| fs::rename(&new, path)).is_ok());
        }
    })));
    clear_holding(&at);
    STEP_IN.set(None);
    assert_eq!(at.symlink_metadata()?.ino(), id);
    assert_eq!(fs::read_link(at)?.as_os_str(), "./稿");
    assert_eq!(dir.read_dir()?.count(), 1);
    fs::remove_dir_all(dir)
}

// Apple readlinkat(2) 交还原字节。holding 只会先往上，再往下，最后一段是文件名。
#[test]
fn holding_prefix_must_have_a_generated_tail() -> io::Result<()> {
    for from in ["稿", ".隐藏", "..稿", "a/b", "a/b/c"] {
        let source = Path::new(from);
        for to in ["new", "a/new", "a/c/d/new", "c/d/e/new"] {
            let text = holding(source, Path::new(to)).ok_or(io::ErrorKind::InvalidData)?;
            assert!(holds_a_name(Path::new(&text)), "{text:?}");
        }
    }
    let raw = std::ffi::OsStr::from_bytes(b"a/\xff");
    let link = holding(Path::new(raw), Path::new("b/new")).ok_or(io::ErrorKind::InvalidData)?;
    assert!(holds_a_name(Path::new(&link)));
    for tail in ["", ".", "..", "../", "../..", "/a", "a/", "./a", "a//b", "a/./b", "a/..", "..//a", "a/../b/稿"] {
        assert!(!holds_a_name(Path::new(&held_link(tail))), "{tail:?}");
    }
    Ok(())
}

// Server 2025，Linkroot/file_link_empty_attributes。删链接中断，原名空着，恢复的是链接自己。
#[test]
fn holding_prefix_restores_the_link_itself() -> io::Result<()> {
    use std::os::fd::AsFd;
    let dir = empty_folder("holding-back");
    let name = format!(".keainie-{}-ab-1-入口.tmp", std::process::id());
    let text = held_link("./稿");
    let aside = dir.join(&name);
    fs::write(dir.join("稿"), "正文")?;
    std::os::unix::fs::symlink(&text, &aside)?;
    let id = aside.symlink_metadata()?.ino();
    let folder = fs::File::open(&dir)?;
    let item = temporary(name.as_ref()).ok_or(io::ErrorKind::InvalidData)?;
    let done = put_back(folder.as_fd(), item);
    let restored = dir.join("入口");
    let now = restored.symlink_metadata().ok().map(|m| m.ino());
    let target = fs::read_link(restored).ok().map(PathBuf::into_os_string);
    let body = fs::read_to_string(dir.join("稿"))?;
    let count = dir.read_dir()?.count();
    fs::remove_dir_all(dir)?;
    assert_eq!((done, now, target, body, count), (Leftover::Back, Some(id), Some(text.into()), "正文".into(), 2));
    Ok(())
}

/// 规矩 3 和 Apple renameatx_np(2)。临时文件移开后，另一个打开从原描述符写入，
/// 或直接换掉临时名。两种都要把后来的一份留在盘上。
#[test]
fn discard_blank_rechecks_after_moving() -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    for replace in [false, true] {
        let root = empty_folder("discard-blank");
        let temp = unused_beside(&root.join("link"), false)?;
        let file = fs::File::create_new(&temp)?;
        let id = Metadata::direct(&temp)?.file();
        let there = root.clone();
        STEP_IN.set(Some(Box::new(move |step| {
            if step == "藏起来以后" {
                if replace {
                    assert!(with_aside(&there, |path| {
                        let other = there.join("other");
                        fs::write(&other, "later")?;
                        fs::rename(other, path)
                    })
                    .is_ok());
                } else {
                    assert!(file.write_all_at(b"later", 0).is_ok());
                }
            }
        })));
        discard_blank((&temp).into(), id);
        STEP_IN.set(None);
        assert_eq!(fs::read(&temp)?, b"later");
        assert_eq!(root.read_dir()?.count(), 1);
        fs::remove_dir_all(root)?;
    }
    Ok(())
}
