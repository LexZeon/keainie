// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真机 Window/watch_rename、watch_move_tree、watch_case_names。真盘上先看到旧文件，
//! 再改名，替换 FSEvents 送来的编号和分批位置。起始记号不一定比这两件先到。
use super::*;
use std::os::unix::fs::MetadataExt;

#[test]
fn subfolder_rename_across_mark() -> std::io::Result<()> {
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-rename-mark-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    std::fs::create_dir(root.join("sub"))?;
    let own = Anchor::on(&root, moved).ok_or(std::io::ErrorKind::Unsupported)?;
    let old = "sub/稿.txt";
    let mut wrong = Vec::new();
    let mut count = 0;
    for (new, want) in [
        ("sub/存.txt", vec!["4:sub\\稿.txt", "5:sub\\存.txt"]),
        ("sub/稿.TXT", vec!["2:sub\\稿.txt", "4:sub\\稿.txt", "5:sub\\稿.TXT"]),
        ("存.txt", vec!["2:sub\\稿.txt", "1:存.txt"]),
    ] {
        for mark in 0..=3 {
            for (a, b) in [(8, 9), (9, 11), (11, 10), (11, 12)] {
                for split in [false, true] {
                    std::fs::write(root.join(old), b"original")?;
                    let disk = root.join(old).metadata()?;
                    let mut watcher = Watcher::new(base_nt::notify::FILE_NAME, true, 0, 4096);
                    watcher.has(first_names(&root).ok_or(std::io::ErrorKind::InvalidData)?);
                    watcher.numbered_from(disk.ino());
                    let mut state = State::new(root.clone(), watcher, vec![own.clone()]);
                    state.listed = true;
                    let shared = Arc::new(Shared { id: own.id, mark: 7, state: Mutex::new(state) });
                    let watch = Watch { shared: shared.clone(), _changes: None, subtree: false };
                    let say = |name: &str, flags, id| Said::Name(name.into(), flags, id, Some(disk.ino()));
                    let start = || shared.heard(0, vec![Said::Mark(7, 10)]);
                    if mark == 0 {
                        start();
                    }
                    shared.heard(0, vec![say(old, MODIFIED, 12)]);
                    if mark == 1 {
                        start();
                    }
                    std::fs::rename(root.join(old), root.join(new))?;
                    let mut batch = vec![say(old, CREATED | RENAMED, a)];
                    if split {
                        shared.heard(0, std::mem::take(&mut batch));
                    }
                    if mark == 2 {
                        start();
                    }
                    let first = rest_now(&watch);
                    batch.push(say(new, RENAMED, b));
                    shared.heard(0, batch);
                    if mark == 3 {
                        start();
                    }
                    let got = rest_now(&watch);
                    if !first.is_empty() || got != want || shared.lock().watcher.has_doubts() {
                        wrong.push((new, mark, a, b, split, first, got));
                    }
                    count += 1;
                    std::fs::remove_file(root.join(new))?;
                }
            }
        }
    }
    std::fs::remove_dir(root.join("sub"))?;
    std::fs::remove_dir(root)?;
    eprintln!("实盘改名 {count} 组，错 {} 组", wrong.len());
    for case in wrong.iter().take(8) {
        eprintln!("{case:?}");
    }
    assert!(wrong.is_empty());
    Ok(())
}

// Window/watch_delete_tree、watch_rename、watch_move_tree。先注册监看，让底座能在打开时找到它。
// 起始记号取到老文件的号，消息手动送。
fn open_old(root: &Path, remove: bool) -> std::io::Result<()> {
    let (_drives, _source) =
        super::save::open_source(root, "sub/稿.txt", remove).map_err(|s| std::io::Error::other(format!("{s:?}")))?;
    Ok(())
}

pub(super) fn at_start(root: &Path, own: &Arc<Anchor>, file: u64) -> std::io::Result<Watch> {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(std::io::Error::other)?;
    let mut watcher = Watcher::new(base_nt::notify::FILE_NAME, true, since.as_nanos() as i128, 4096);
    watcher.has(first_names(root).ok_or(std::io::ErrorKind::InvalidData)?);
    watcher.numbered_from(file);
    let mut state = State::new(root.to_owned(), watcher, vec![own.clone()]);
    state.listed = true;
    let shared = Arc::new(Shared { id: own.id, mark: 7, state: Mutex::new(state) });
    Ok(Watch::register(shared, true))
}

#[test]
fn first_news_is_departure() -> std::io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-first-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    std::fs::create_dir(root.join("sub"))?;
    let own = Anchor::on(&root, moved).ok_or(std::io::ErrorKind::Unsupported)?;
    let old = "sub/稿.txt";
    let mut errors = 0;
    for (new, want) in [
        ("", vec!["2:sub\\稿.txt"]),
        ("sub/doc", vec!["4:sub\\稿.txt", "5:sub\\doc"]),
        ("doc", vec!["2:sub\\稿.txt", "1:doc"]),
    ] {
        let mut wrong = Vec::new();
        let mut count = 0;
        // 删除只有一条消息，改名的两头可以分批。记号放在各批之间或两端。
        let numbers: &[_] = if new.is_empty() {
            &[(8, 0), (9, 0), (10, 0), (11, 0)]
        } else {
            &[(8, 9), (9, 11), (10, 12), (11, 10), (11, 12)]
        };
        for &(a, b) in numbers {
            for &split in if new.is_empty() { &[false][..] } else { &[false, true][..] } {
                for &mark in if split { &[0, 1, 2][..] } else { &[0, 2][..] } {
                    std::fs::write(root.join(old), b"original")?;
                    let id = root.join(old).metadata()?.ino();
                    let watch = at_start(&root, &own, id)?;
                    let say = |name: &str, flags, n| Said::Name(name.into(), flags, n, Some(id));
                    let start = || watch.shared.heard(0, vec![Said::Mark(7, 10)]);
                    if mark == 0 {
                        start();
                    }
                    let mut batch = if new.is_empty() {
                        open_old(&root, true)?;
                        vec![say(old, CREATED | REMOVED, a)]
                    } else {
                        assert_eq!(super::save::save_over(&root, old, new.contains('/'), false), Ok(()));
                        vec![say(old, CREATED | RENAMED, a)]
                    };
                    assert!(!root.join(old).try_exists()?);
                    assert!(rest_now(&watch).is_empty());
                    if split {
                        watch.shared.heard(0, std::mem::take(&mut batch));
                    }
                    if mark == 1 {
                        start();
                    }
                    let first = rest_now(&watch);
                    if !new.is_empty() {
                        batch.push(say(new, RENAMED, b));
                    }
                    watch.shared.heard(0, batch);
                    if mark == 2 {
                        start();
                    }
                    let got = rest_now(&watch);
                    if !first.is_empty() || got != want || watch.shared.lock().watcher.has_doubts() {
                        wrong.push((mark, a, b, split, first, got));
                    }
                    count += 1;
                    if !new.is_empty() {
                        std::fs::remove_file(root.join(new))?;
                    }
                }
            }
        }
        eprintln!("{new:?} {count} 组，错 {} 组，首例 {:?}", wrong.len(), wrong.first());
        errors += wrong.len();
    }
    std::fs::remove_dir(root.join("sub"))?;
    std::fs::remove_dir(root)?;
    assert_eq!(errors, 0);
    Ok(())
}

/// 只计 DELETE 查名、打开和关掉，文件没有删除。看递归监看期间查原件的代价。
#[test]
#[ignore = "手动计时"]
fn time_open_with_delete() -> std::io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-time-open-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    std::fs::create_dir(root.join("sub"))?;
    let own = Anchor::on(&root, moved).ok_or(std::io::ErrorKind::Unsupported)?;
    let path = root.join("sub/稿.txt");
    std::fs::write(&path, b"original")?;
    let id = path.metadata()?.ino();
    for deep in [false, true] {
        let _watch = if deep { Some(at_start(&root, &own, id)?) } else { None };
        let mut times = [0; 7];
        for time in &mut times {
            let start = Instant::now();
            for _ in 0..256 {
                open_old(&root, false)?;
            }
            *time = start.elapsed().as_nanos() / 256;
        }
        times.sort_unstable();
        eprintln!("递归监看 {deep}，带 DELETE 打开并关掉，中位 {} 纳秒 {times:?}", times[3]);
    }
    std::fs::remove_file(path)?;
    std::fs::remove_dir(root.join("sub"))?;
    std::fs::remove_dir(root)?;
    Ok(())
}

/// Window/watch_moved、watch_delete_tree。两份监看指着同一路径，一份的根已经换人。
/// 用另一目录的句柄模拟还没跟过来的旧根，不能把新根里的文件补到那份名单上。
#[test]
fn only_the_current_root_sees_the_open() -> std::io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-roots-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    std::fs::create_dir(root.join("sub"))?;
    std::fs::create_dir(root.join("elsewhere"))?;
    let original = Anchor::on(&root.join("elsewhere"), moved).ok_or(std::io::ErrorKind::Unsupported)?;
    let current = Anchor::on(&root, moved).ok_or(std::io::ErrorKind::Unsupported)?;
    let path = "sub/稿.txt";
    std::fs::write(root.join(path), b"original")?;
    let id = root.join(path).metadata()?.ino();
    let a = at_start(&root, &original, id)?;
    let b = at_start(&root, &current, id)?;
    open_old(&root, true)?;
    for watch in [&a, &b] {
        watch.shared.heard(0, vec![Said::Mark(7, 10), Said::Name(path.into(), REMOVED, 9, Some(id))]);
    }
    assert!(rest_now(&a).is_empty());
    assert_eq!(rest_now(&b), ["2:sub\\稿.txt"]);
    std::fs::remove_dir(root.join("elsewhere"))?;
    std::fs::remove_dir(root.join("sub"))?;
    std::fs::remove_dir(root)?;
    Ok(())
}

/// Window/watch_rename、watch_delete_tree。真流刚开始就改名或关时删，下一条新增不能夹带旧消息。
#[test]
#[ignore = "沙盒外用真 FSEvents 复验"]
fn first_departure_with_system_events() -> std::io::Result<()> {
    for remove in [false, true] {
        let folder = Folder::new("first-departure");
        std::fs::create_dir(folder.at("sub"))?;
        folder.write("sub/稿.txt");
        let here = folder.0.metadata()?;
        let watch = Watch::start(folder.0.clone(), (here.dev(), here.ino()), base_nt::notify::FILE_NAME, true, 4096)
            .ok_or(std::io::ErrorKind::Unsupported)?;
        if remove {
            open_old(&folder.0, true)?;
            assert_eq!(until(&watch, &["2"]), ["2:sub\\稿.txt"]);
        } else {
            assert_eq!(super::save::save_over(&folder.0, "sub/稿.txt", true, false), Ok(()));
            assert_eq!(until(&watch, &["4", "5"]), ["4:sub\\稿.txt", "5:sub\\doc"]);
        }
        folder.write("next");
        assert_eq!(until(&watch, &["1"]), ["1:next"]);
        assert!(rest(&watch).is_empty());
    }
    Ok(())
}

/// Window/watch_rename、watch_move_tree、watch_case_names。先听到新名，隔批才来旧名。
/// 中间读不能交半对，后来在新名上删除也要认得。
#[test]
fn destination_first() -> std::io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-arrival-{}", std::process::id()));
    std::fs::create_dir_all(root.join("sub"))?;
    let own = Anchor::on(&root, moved).ok_or(std::io::ErrorKind::Unsupported)?;
    let old = "sub/稿.txt";
    let mut errors = 0;
    for (new, want) in [
        ("sub/doc", vec!["4:sub\\稿.txt", "5:sub\\doc"]),
        ("sub/稿.TXT", vec!["2:sub\\稿.txt", "4:sub\\稿.txt", "5:sub\\稿.TXT"]),
        ("doc", vec!["2:sub\\稿.txt", "1:doc"]),
    ] {
        let mut wrong = Vec::new();
        let mut count = 0;
        for a in [8, 10, 12] {
            for b in [9, 10, 11] {
                for mark in 0..=2 {
                    std::fs::write(root.join(old), b"original")?;
                    let id = root.join(old).metadata()?.ino();
                    let watch = at_start(&root, &own, id)?;
                    let say =
                        |name: &str, flags, n| watch.shared.heard(0, vec![Said::Name(name.into(), flags, n, Some(id))]);
                    let start = || watch.shared.heard(0, vec![Said::Mark(7, 10)]);
                    if mark == 0 {
                        start();
                    }
                    if new == "sub/稿.TXT" {
                        open_old(&root, false)?;
                        std::fs::rename(root.join(old), root.join(new))?;
                    } else {
                        assert_eq!(super::save::save_over(&root, old, new.contains('/'), false), Ok(()));
                    }
                    say(new, RENAMED, a);
                    if mark == 1 {
                        start();
                    }
                    let first = rest_now(&watch);
                    say(old, CREATED | RENAMED, b);
                    if mark == 2 {
                        start();
                    }
                    let got = rest_now(&watch);
                    let held = watch.shared.lock().watcher.has_doubts();
                    std::fs::remove_file(root.join(new))?;
                    say(new, REMOVED, 14);
                    let last = rest_now(&watch);
                    if !first.is_empty() || got != want || held || last != [format!("2:{}", new.replace('/', "\\"))] {
                        wrong.push((a, b, mark, first, got, held, last));
                    }
                    count += 1;
                }
            }
        }
        eprintln!("{new:?} 新名先到 {count} 组，错 {} 组，首例 {:?}", wrong.len(), wrong.first());
        errors += wrong.len();
    }
    std::fs::remove_dir(root.join("sub"))?;
    std::fs::remove_dir(root)?;
    assert_eq!(errors, 0);
    Ok(())
}
