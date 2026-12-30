// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 EndDocPrinter、Apple NSFilePromiseProviderDelegate、renameatx_np(2)、mmap(2)。
//! 只在本线程按预排顺序动手。等稿写完才取隐藏名，读旧稿时再换它或改它。
use super::*;
use crate::files::moves::mapped;
use crate::print::{promise, tests::print_while};
use std::cell::Cell;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{symlink, FileExt};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Edit {
    Read,
    Replace,
    Link,
    Alias,
    Parent,
    Redirect,
    Rewrite,
    Shorten,
    Mapped,
}

thread_local! {
    static PLAN: Cell<Option<(Edit, bool)>> = const { Cell::new(None) };
    static LATER: Cell<Option<(PathBuf, Edit)>> = const { Cell::new(None) };
    static RESULT: Cell<Option<io::Result<PathBuf>>> = const { Cell::new(None) };
}

pub(super) fn synced(path: &Path) -> io::Result<()> {
    let Some((edit, later)) = PLAN.take() else { return Ok(()) };
    if edit == Edit::Mapped {
        let file = File::options().read(true).write(true).open(path)?;
        let len = file.metadata()?.len() as usize;
        mapped::arm(&file, len, "改输出稿", len - 1)?;
    }
    if later {
        LATER.set(Some((path.to_owned(), edit)));
    } else {
        RESULT.set(Some(change(path, edit)));
    }
    Ok(())
}

pub(in crate::files) fn reading() {
    if let Some((path, edit)) = LATER.take() {
        RESULT.set(Some(change(&path, edit)));
    }
}

fn change(path: &Path, edit: Edit) -> io::Result<PathBuf> {
    let dir = path.parent().ok_or(ErrorKind::InvalidInput)?;
    let other = dir.with_file_name("other");
    let moved = dir.with_file_name("moved");
    match edit {
        Edit::Read => File::open(path)?.read_exact_at(&mut [0; 1], 0)?,
        Edit::Replace => fs::rename(other, path)?,
        Edit::Alias => fs::hard_link(path, dir.with_file_name("alias"))?,
        Edit::Link => {
            fs::remove_file(path)?;
            symlink(other, path)?;
        }
        Edit::Parent | Edit::Redirect => {
            fs::rename(dir, &moved)?;
            if edit == Edit::Redirect {
                symlink(moved, dir)?;
            } else {
                fs::create_dir(dir)?;
                fs::write(dir.join("稿.pdf"), "neighbor")?;
                fs::write(path, "neighbor-draft")?;
            }
        }
        Edit::Rewrite => {
            let f = File::options().write(true).open(path)?;
            let time = f.metadata()?.modified()?;
            f.write_all_at(b"X", 0)?;
            f.set_modified(time)?;
        }
        Edit::Shorten => File::options().write(true).open(path)?.set_len(1)?,
        Edit::Mapped => mapped::step("改输出稿"),
    }
    Ok(path.to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Route {
    Replace,
    New,
    Promise,
}

fn exercise(route: Route, edit: Edit, later: bool, len: usize) -> io::Result<bool> {
    let root = crate::files::tests::empty_folder("output-ready");
    let [dir, moved, other, alias] = ["chosen", "moved", "other", "alias"].map(|n| root.join(n));
    fs::create_dir(&dir)?;
    let doc = dir.join("稿.pdf");
    let busy = dir.join("稿 (2).pdf");
    fs::write(&busy, "busy")?;
    fs::write(&other, "other")?;
    let old = vec![5; len];
    let replace = route == Route::Replace;
    if replace {
        fs::write(&doc, &old)?;
    }
    let id = doc.metadata().ok().map(|m| m.ino());
    let mut ours = if route == Route::Promise { vec![7; len] } else { b"private".to_vec() };
    PLAN.set(Some((edit, later)));
    let accepted = if route == Route::Promise {
        promise(doc.clone(), |file| file.write_all(&ours)).is_ok()
    } else {
        print_while(&doc, || Ok(()))? == Some(1)
    };
    let path = RESULT.take().ok_or(ErrorKind::InvalidData)??;
    if edit == Edit::Mapped {
        assert!(mapped::changed());
    }
    let parent = matches!(edit, Edit::Parent | Edit::Redirect);
    let dst = if parent { &moved } else { &dir };
    let target = dst.join("稿.pdf");
    let draft = dst.join(path.file_name().ok_or(ErrorKind::InvalidData)?);
    let delivered = edit == Edit::Read;
    let kept = !delivered && !parent;
    let expected = match edit {
        Edit::Replace | Edit::Link => b"other".to_vec(),
        Edit::Rewrite => {
            ours[0] = b'X';
            ours.clone()
        }
        Edit::Shorten => vec![ours[0]],
        Edit::Mapped => {
            *ours.last_mut().ok_or(ErrorKind::InvalidInput)? = 9;
            ours.clone()
        }
        _ => ours.clone(),
    };
    let right_target = if delivered {
        fs::read(&target)? == ours
    } else {
        target.metadata().ok().map(|m| m.ino()) == id && fs::read(&target).ok().as_ref() == replace.then_some(&old)
    };
    let ok = accepted == delivered
        && right_target
        && fs::read(dst.join("稿 (2).pdf"))? == b"busy"
        && fs::read(&draft).ok().as_ref() == kept.then_some(&expected)
        && draft.is_symlink() == (edit == Edit::Link)
        && (edit != Edit::Alias || alias.metadata()?.ino() == draft.metadata()?.ino())
        && (edit != Edit::Parent || (fs::read(&doc)? == b"neighbor" && fs::read(&path)? == b"neighbor-draft"))
        && dst.read_dir()?.count() == 1 + usize::from(replace || delivered) + usize::from(kept);
    if !ok {
        eprintln!("{route:?} {edit:?} 读旧稿时={later} 长度={len} 交付={accepted} 临时名还在={}", draft.exists());
    } else if !delivered {
        // 换目录和链接时改从真实位置重试。前次留下的改稿不随重试消失。
        assert_eq!(print_while(&target, || Ok(()))?, Some(1));
        assert_eq!(fs::read(&target)?, b"private");
        assert_eq!(fs::read(&draft).ok().as_ref(), kept.then_some(&expected));
    }
    fs::remove_dir_all(root)?;
    Ok(ok)
}

#[test]
fn changed_while_finishing() -> io::Result<()> {
    let mut wrong = [0; 4];
    for (index, (route, later)) in
        [(Route::Replace, true), (Route::Replace, false), (Route::New, false), (Route::Promise, false)]
            .into_iter()
            .enumerate()
    {
        for len in [7, 65537, 1048576] {
            for edit in [
                Edit::Read,
                Edit::Replace,
                Edit::Link,
                Edit::Alias,
                Edit::Parent,
                Edit::Redirect,
                Edit::Rewrite,
                Edit::Shorten,
                Edit::Mapped,
            ] {
                wrong[index] += usize::from(!exercise(route, edit, later, len)?);
            }
        }
    }
    eprintln!("读旧稿时、同步后覆盖、新建、拖出各 27 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 4]);
    Ok(())
}

#[test]
#[ignore = "手动量整份输出交付"]
fn output_cost() -> io::Result<()> {
    let root = crate::files::tests::empty_folder("output-cost");
    let doc = root.join("稿.pdf");
    for replace in [true, false] {
        for len in [7, 65537, 1048576] {
            let bytes = vec![7; len];
            let mut times = [0; 7];
            if replace {
                fs::write(&doc, &bytes)?;
            }
            for time in &mut times {
                let mut total = std::time::Duration::ZERO;
                for _ in 0..10 {
                    let start = std::time::Instant::now();
                    Output::select(doc.clone(), replace)?.save(|f| f.write_all(&bytes))?;
                    total += start.elapsed();
                    if !replace {
                        fs::remove_file(&doc)?;
                    }
                }
                *time = total.as_nanos() / 10;
            }
            if replace {
                fs::remove_file(&doc)?;
            }
            times.sort_unstable();
            eprintln!("覆盖={replace} {len} 字节每次 {} 纳秒", times[3]);
        }
    }
    fs::remove_dir_all(root)
}

// EndDocPrinter、NSFilePromiseProviderDelegate。正名已经被人先存了一次，查共享或独占改名
// 就会失败。这时临时稿也被人改过，清理仍要和写完那份比，不能重新认领。
#[test]
fn both_changed() -> io::Result<()> {
    let mut count = 0;
    for replace in [true, false] {
        for edit in [Edit::Read, Edit::Mapped, Edit::Rewrite, Edit::Shorten, Edit::Alias] {
            let root = crate::files::tests::empty_folder("output-both");
            let dir = root.join("dir");
            fs::create_dir(&dir)?;
            let doc = dir.join("稿.pdf");
            if replace {
                fs::write(&doc, "old")?;
            }
            let mut bytes = vec![1; 65537];
            PLAN.set(Some((edit, false)));
            let output = Output::select(doc.clone(), replace)?;
            let result = output.save(|file| {
                file.write_all(&bytes)?;
                fs::write(&doc, "saved")
            });
            let path = RESULT.take().ok_or(ErrorKind::InvalidData)??;
            assert!(result.is_err());
            assert_eq!(fs::read(&doc)?, b"saved");
            match edit {
                Edit::Mapped => {
                    assert!(mapped::changed());
                    bytes[65536] = 9;
                }
                Edit::Rewrite => bytes[0] = b'X',
                Edit::Shorten => bytes.truncate(1),
                Edit::Alias => assert_eq!(path.metadata()?.nlink(), 2),
                _ => {}
            }
            assert_eq!(fs::read(&path).ok(), (edit != Edit::Read).then_some(bytes));
            fs::remove_dir_all(root)?;
            count += 1;
        }
    }
    eprintln!("两稿都动过及只读对照共 {count} 组");
    Ok(())
}
