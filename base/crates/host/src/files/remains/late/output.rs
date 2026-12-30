// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软 EndDocPrinter、Apple NSFilePromiseProviderDelegate、renameatx_np(2)。
//! 文件名由交付时现取。等确实到了收残稿这一步，再在本线程按预排动作换件。
use super::*;
use crate::print::{promise, tests::print_while};

thread_local! {
    static EDIT: Cell<Option<(Edit, bool)>> = const { Cell::new(None) };
    static FOUND: Cell<Option<(PathBuf, u64)>> = const { Cell::new(None) };
}

fn numbered(path: &Path, n: u32) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(" ({n})"));
    name.into()
}

pub(in crate::files) fn prepare(path: &Path) -> io::Result<()> {
    let Some((edit, after)) = EDIT.take() else { return Ok(()) };
    let writer = File::options().read(true).write(true).open(path)?;
    FOUND.set(Some((path.to_owned(), writer.metadata()?.ino())));
    if edit == Edit::Occupied {
        fs::write(numbered(path, 2), "busy")?;
    }
    NEXT.set(Some(Plan { edit, after, path: path.to_owned(), writer }));
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Route {
    Print,
    Promise,
    Restart,
}

fn fail(route: Route, home: &Path, dir: &Path) -> io::Result<()> {
    let doc = dir.join("稿.pdf");
    match route {
        Route::Print => {
            // 选址时没有文件，结束前有人先存稿，独占交付要失败。
            assert_eq!(print_while(&doc, || fs::write(&doc, "saved"))?, None);
        }
        Route::Promise => {
            let result = promise(doc.clone(), |f| {
                f.write_all(b"ours")?;
                fs::write(&doc, "saved")?;
                Err(io::ErrorKind::Interrupted.into())
            });
            assert_eq!(result.err().map(|e| e.kind()), Some(io::ErrorKind::Interrupted));
        }
        Route::Restart => {
            fs::write(&doc, "saved")?;
            let pid = std::process::id();
            let path = dir.join(format!(".keainie-print-{pid}-123"));
            let mut f = File::create_new(&path)?;
            let note = record(home, pid, &path, &f.metadata()?)?;
            f.write_all(b"ours")?;
            drop(f);
            collect(home, pid, &note.0, false)?;
            assert!(!note.0.try_exists()?);
        }
    }
    Ok(())
}

fn exercise(route: Route, edit: Edit, after: bool) -> io::Result<bool> {
    let home = crate::temp_dir().canonicalize()?.join(format!("output-{}-{after}", std::process::id()));
    let dir = home.join("chosen");
    fs::create_dir(&home)?;
    fs::create_dir(&dir)?;
    let next = dir.join("next");
    fs::write(&next, "mine")?;
    let new = next.metadata()?.ino();
    EDIT.set(Some((edit, after)));
    fail(route, &home, &dir)?;
    let (path, old) = FOUND.take().ok_or(io::ErrorKind::NotFound)?;
    let id = path.symlink_metadata().ok().map(|m| m.ino());
    let body = fs::read(&path).ok();
    let original = if edit == Edit::Parent { home.join("moved") } else { dir.clone() };
    let count = original.read_dir()?.count();
    let mut wanted = if matches!(route, Route::Print) { b"private".to_vec() } else { b"ours".to_vec() };
    let ok = NEXT.take().is_none()
        && fs::read(original.join("稿.pdf"))? == b"saved"
        && match edit {
            Edit::Parent => count == 2 && dir.read_dir()?.count() == 1 && body.as_deref() == Some(b"mine"),
            Edit::Save => id == Some(new) && body.as_deref() == Some(b"mine") && count == 2,
            Edit::Symlink => {
                fs::read_link(&path).ok().as_deref() == Some(Path::new("next"))
                    && count == 3
                    && fs::read(&next)? == b"mine"
            }
            Edit::Occupied => {
                wanted[..4].copy_from_slice(b"late");
                let kept = numbered(&path, 3);
                count == 4
                    && id == Some(new)
                    && body.as_deref() == Some(b"mine")
                    && fs::read(numbered(&path, 2))? == b"busy"
                    && fs::read(&kept)? == wanted
                    && kept.metadata()?.ino() == old
            }
            Edit::Read(_) => count == 2 && id.is_none(),
            _ => {
                if edit == Edit::SameTime {
                    wanted[..4].copy_from_slice(b"mine");
                }
                if edit == Edit::Shorten {
                    wanted.truncate(2);
                }
                id == Some(old)
                    && body.as_ref() == Some(&wanted)
                    && count == 3 + usize::from(edit == Edit::HardLink)
                    && (edit != Edit::HardLink || dir.join("alias").metadata()?.ino() == old)
                    && (edit != Edit::Mode || path.metadata()?.mode() & 0o777 == 0o400)
            }
        };
    if !ok {
        eprintln!("{route:?} 移开后={after} {edit:?} 剩 {count} 项，原名={body:?}");
    }
    fs::remove_dir_all(home)?;
    Ok(ok)
}

fn cases(after: bool) -> io::Result<()> {
    let mut wrong = [0; 3];
    for (errors, route) in wrong.iter_mut().zip([Route::Print, Route::Promise, Route::Restart]) {
        let prefix = if matches!(route, Route::Print) { b"priv" } else { b"ours" };
        for edit in [
            Edit::Save,
            Edit::Symlink,
            Edit::SameTime,
            Edit::Shorten,
            Edit::Mode,
            Edit::Parent,
            Edit::Read(*prefix),
            if after { Edit::Occupied } else { Edit::HardLink },
        ] {
            *errors += usize::from(!exercise(route, edit, after)?);
        }
    }
    eprintln!("移开后={after} 各 8 组，打印、拖出、重开错 {wrong:?}");
    assert_eq!(wrong, [0; 3]);
    Ok(())
}

#[test]
fn before_move() -> io::Result<()> {
    cases(false)
}

#[test]
fn after_move() -> io::Result<()> {
    cases(true)
}

#[test]
#[ignore = "手动量重开清理输出残稿"]
fn cost() -> io::Result<()> {
    let home = crate::temp_dir().canonicalize()?.join(format!("output-cost-{}", std::process::id()));
    let dir = home.join("chosen");
    fs::create_dir(&home)?;
    fs::create_dir(&dir)?;
    let pid = std::process::id();
    let mut samples = [0; 7];
    for sample in &mut samples {
        let mut tickets = Vec::new();
        for n in 0..100 {
            let path = dir.join(format!(".keainie-print-{pid}-{n}"));
            let mut f = File::create_new(&path)?;
            tickets.push(record(&home, pid, &path, &f.metadata()?)?);
            f.write_all(b"ours")?;
        }
        let now = Instant::now();
        for ticket in &tickets {
            collect(&home, pid, &ticket.0, false)?;
        }
        *sample = now.elapsed().as_nanos() / 100;
        assert_eq!(dir.read_dir()?.count(), 0);
    }
    samples.sort_unstable();
    eprintln!("重开每份 {} 纳秒 {samples:?}", samples[3]);
    fs::remove_dir_all(home)
}

// Apple mmap(2)、pread(2)。凭据只认建稿时三项，第一次清理时才知道有多少正文。
// 让同一个描述符在移开前后改末字节，不刷回。未改的对照另测空稿和超过上限的稿件。
#[test]
fn mapped_and_boundaries() -> io::Result<()> {
    use crate::files::moves::mapped;
    let pid = std::process::id();
    let home = crate::temp_dir().canonicalize()?.join(format!("output-map-{pid}"));
    fs::create_dir(&home)?;
    let path = home.join(format!(".keainie-print-{pid}-0"));
    for len in [0, 1, 4097, 16385, 65536, 65537, 1048576, 1048577] {
        for when in ["将移开", "已移开", "不改"] {
            let edit = when != "不改";
            if edit && !moves::CHECK_CONTENT.contains(&(len as u64)) {
                continue;
            }
            let mut f = File::create_new(&path)?;
            let meta = f.metadata()?;
            let ticket = record(&home, pid, &path, &meta)?;
            let mut expected = vec![1; len];
            f.write_all(&expected)?;
            if edit {
                mapped::arm(&f, len, when, len - 1)?;
                expected[len - 1] = 9;
            }
            collect(&home, pid, &ticket.0, false)?;
            assert_eq!(mapped::changed(), edit);
            assert!(!ticket.0.try_exists()?);
            if edit {
                assert_eq!(path.metadata()?.ino(), meta.ino());
                assert!(fs::read(&path)? == expected);
                fs::remove_file(&path)?;
            }
            assert_eq!(home.read_dir()?.count(), 1);
        }
    }
    fs::remove_dir_all(home)
}

// Apple link(2)、rename(2)。本题只让子进程登记和写稿，跳过正常撤凭据。
// 原主退出后连收两次，只收单名原稿。换件、另名、未登记的同前缀文件留在原处。
#[test]
fn output_after_exit() -> Result<(), Box<dyn std::error::Error>> {
    const CHILD: &str = "KEAINIE_TEST_OUTPUT_CHILD";
    let pid = std::process::id();
    let temp = crate::temp_dir().canonicalize()?;
    let home = |id: u32| temp.join(format!("output-exit-{id}"));
    let draft = |dir: &Path, owner, n| dir.join(format!(".keainie-print-{owner}-{n}"));
    if let Ok(parent) = std::env::var(CHILD) {
        let dir = home(parent.parse()?);
        for n in 0..4 {
            let path = draft(&dir, pid, n);
            let mut f = File::create_new(&path)?;
            if n != 3 {
                std::mem::forget(record(&dir, pid, &path, &f.metadata()?)?);
            }
            f.write_all(b"ours")?;
            if n == 1 {
                fs::hard_link(path, dir.join("alias"))?;
            } else if n == 2 {
                fs::rename(&path, dir.join("old"))?;
                fs::write(path, "saved")?;
            }
        }
        return Ok(());
    }
    let dir = home(pid);
    fs::create_dir(&dir)?;
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .args(["--exact", "files::remains::late::output::output_after_exit"])
        .env(CHILD, pid.to_string())
        .spawn()?;
    let owner = child.id();
    assert!(child.wait()?.success());
    assert_eq!(dir.join(NOTES).read_dir()?.count(), 3);
    for _ in 0..2 {
        sweep(&dir);
        assert_eq!(dir.join(NOTES).read_dir()?.count(), 0);
        assert!(!draft(&dir, owner, 0).try_exists()?);
        assert_eq!(draft(&dir, owner, 1).metadata()?.ino(), dir.join("alias").metadata()?.ino());
        assert_eq!(fs::read(draft(&dir, owner, 2))?, b"saved");
        assert_eq!(fs::read(dir.join("old"))?, b"ours");
        assert_eq!(fs::read(draft(&dir, owner, 3))?, b"ours");
        assert_eq!(dir.read_dir()?.count(), 6);
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}
