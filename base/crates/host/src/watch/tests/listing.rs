// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 Window/watch_delete_tree、watch_rename、watch_case_names、watch_move_tree。
//! 程序列目录、读开或查属性。改动直接落在盘上，只替换原流的编号和先后。
use super::*;
use base_nt::file::Storage;
use base_nt::listing::{Entry, Filter};
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;

fn list(folder: &File<MacFile>, mask: &str) -> io::Result<Vec<Entry>> {
    let upper: Vec<_> = mask.encode_utf16().collect();
    folder.storage().entries(&Filter::from_upper(&upper)).map_err(|s| io::Error::other(format!("{s:?}")))
}

fn directory(path: &Path) -> io::Result<File<MacFile>> {
    crate::files::wrap(fs::File::open(path)?.into(), false)
}

#[test]
fn first_change_after_listing() -> io::Result<()> {
    replay("列后", |_, folder, order, id| {
        let entries = list(folder, ["*", "*.TXT", "稿.TXT"][order])?;
        assert!(entries.iter().any(|e| e.id == u128::from(id) && e.end_of_file == 3));
        Ok(())
    })
}

/// Window/watch_delete_tree、watch_move_tree。共用同一套乱序和改名回放，只换看原件的办法。
fn replay(label: &str, see: impl Fn(&Path, &File<MacFile>, usize, u64) -> io::Result<()>) -> io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-listed-{}", std::process::id()));
    let sub = root.join("项目/src");
    fs::create_dir_all(&sub)?;
    let own = Anchor::on(&root, moved).ok_or(io::ErrorKind::Unsupported)?;
    let folder = directory(&sub)?;
    let old = "项目/src/稿.txt";
    let mut errors = 0;
    for (new, want) in [
        ("", vec!["2:项目\\src\\稿.txt"]),
        ("项目/src/doc", vec!["4:项目\\src\\稿.txt", "5:项目\\src\\doc"]),
        ("项目/src/稿.TXT", vec!["2:项目\\src\\稿.txt", "4:项目\\src\\稿.txt", "5:项目\\src\\稿.TXT"]),
        ("doc", vec!["2:项目\\src\\稿.txt", "1:doc"]),
    ] {
        let mut wrong = Vec::new();
        let mut count = 0;
        for &(a, b) in &[(8, 9), (10, 10), (9, 11), (11, 9), (11, 12)] {
            for order in 0..if new.is_empty() { 1 } else { 3 } {
                for &mark in if order == 0 { &[0, 2][..] } else { &[0, 1, 2][..] } {
                    fs::write(root.join(old), b"old")?;
                    let id = root.join(old).metadata()?.ino();
                    let watch = mark::at_start(&root, &own, id)?;
                    let start = || watch.shared.heard(0, vec![Said::Mark(7, 10)]);
                    let say = |name: &str, flags, n| Said::Name(name.into(), flags, n, Some(id));
                    if mark == 0 {
                        start();
                    }
                    see(&root, &folder, order, id)?;
                    assert!(rest_now(&watch).is_empty());
                    let mut batch = if new.is_empty() {
                        fs::remove_file(root.join(old))?;
                        vec![say(old, CREATED | REMOVED, a)]
                    } else {
                        fs::rename(root.join(old), root.join(new))?;
                        vec![say(old, CREATED | RENAMED, a), say(new, RENAMED, b)]
                    };
                    if order != 0 {
                        watch.shared.heard(0, vec![batch.remove(order - 1)]);
                    }
                    if mark == 1 {
                        start();
                    }
                    let first = rest_now(&watch);
                    watch.shared.heard(0, batch);
                    if mark == 2 {
                        start();
                    }
                    let got = rest_now(&watch);
                    let pending = watch.shared.lock().watcher.has_doubts();
                    if !first.is_empty() || got != want || pending {
                        wrong.push((a, b, order, mark, first, got, pending));
                    }
                    count += 1;
                    if !new.is_empty() {
                        fs::remove_file(root.join(new))?;
                    }
                }
            }
        }
        eprintln!("{label} {new:?} 共 {count} 组，错 {} 组，首例 {:?}", wrong.len(), wrong.first());
        errors += wrong.len();
    }
    drop(folder);
    fs::remove_dir_all(root)?;
    assert_eq!(errors, 0);
    Ok(())
}

/// ADR 0306。每次重新列同一个子目录。分别计没有监看、首列和重复列。
#[test]
#[ignore = "手动计时"]
fn listing_cost() -> io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-list-cost-{}", std::process::id()));
    let sub = root.join("sub");
    fs::create_dir_all(&sub)?;
    let own = Anchor::on(&root, moved).ok_or(io::ErrorKind::Unsupported)?;
    let folder = directory(&sub)?;
    for i in 0..512 {
        fs::write(sub.join(format!("item{i}.txt")), b"old")?;
    }
    let id = sub.join("item511.txt").metadata()?.ino();
    for mask in ["*", "ITEM7.TXT"] {
        for kind in ["无", "首列", "重复"] {
            let mut times = [0; 9];
            let mut watch = None;
            if kind == "重复" {
                watch = Some(mark::at_start(&root, &own, id)?);
                drop(list(&folder, mask)?);
            }
            for t in &mut times {
                for _ in 0..12 {
                    if kind == "首列" {
                        watch = Some(mark::at_start(&root, &own, id)?);
                    }
                    let start = Instant::now();
                    let got = list(&folder, mask)?;
                    *t += start.elapsed().as_nanos();
                    assert_eq!(got.len(), if mask == "*" { 514 } else { 1 });
                }
                *t /= 12;
            }
            drop(watch);
            times.sort_unstable();
            eprintln!("512 {mask} {kind} 中位 {} 纳秒 {times:?}", times[4]);
        }
    }
    drop(folder);
    fs::remove_dir_all(root)
}

/// q_listdir.h、Window/watch_stale。监看同一目录的两份名单中，只有根还对得上的能借用
/// 查到的名字。没选中、多名、链接、在起始后写过和名字里带反斜杠的都不记。
#[test]
fn only_the_selected_originals() -> io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-select-{}", std::process::id()));
    let sub = root.join("sub");
    fs::create_dir_all(&sub)?;
    fs::create_dir(root.join("old"))?;
    for name in ["one.txt", "two.bin", "three.txt", "busy.txt", "part\\a.txt"] {
        fs::write(sub.join(name), b"old")?;
    }
    fs::hard_link(sub.join("three.txt"), sub.join("four.txt"))?;
    std::os::unix::fs::symlink("two.bin", sub.join("alias.txt"))?;
    let folder = directory(&sub)?;
    let before = list(&folder, "*.TXT")?;
    let own = Anchor::on(&root, moved).ok_or(io::ErrorKind::Unsupported)?;
    let former = Anchor::on(&root.join("old"), moved).ok_or(io::ErrorKind::Unsupported)?;
    let last = sub.join("alias.txt").symlink_metadata()?.ino();
    let a = mark::at_start(&root, &own, last)?;
    let b = mark::at_start(&root, &former, last)?;
    fs::write(sub.join("busy.txt"), b"editing")?;
    let after = list(&folder, "*.TXT")?;
    assert_eq!(before.len(), 6);
    assert_eq!(after.len(), 6);
    let two: Vec<_> = "sub\\two.bin".encode_utf16().collect();
    let second = sub.join("two.bin").metadata()?.ino();
    assert!(a.shared.lock().watcher.needs_original(&two, second));
    let all = list(&folder, "*")?;
    for item in &all {
        let name = String::from_utf16_lossy(&item.name);
        if name == "." || name == ".." {
            continue;
        }
        let path: Vec<_> = format!("sub\\{name}").encode_utf16().collect();
        let unseen = |w: &Watch| w.shared.lock().watcher.needs_original(&path, item.id as u64);
        assert!(unseen(&b), "{name}");
        assert_eq!(unseen(&a), !matches!(name.as_str(), "one.txt" | "two.bin"), "{name}");
    }
    assert!(rest_now(&a).is_empty() && rest_now(&b).is_empty());
    fs::remove_file(sub.join("one.txt"))?;
    let id = before.iter().find(|e| String::from_utf16_lossy(&e.name) == "one.txt").ok_or(io::ErrorKind::NotFound)?.id;
    for w in [&a, &b] {
        w.shared.heard(0, vec![Said::Mark(7, 10), Said::Name("sub/one.txt".into(), REMOVED, 9, Some(id as u64))]);
    }
    assert_eq!(rest_now(&a), ["2:sub\\one.txt"]);
    assert!(rest_now(&b).is_empty());
    drop(folder);
    fs::remove_dir_all(root)
}

/// Swap/list、Window/watch_moved。手动停在列完到交回之间，换子目录或只动目录里的名字。
#[test]
fn directory_changes_during_listing() -> io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-relist-{}", std::process::id()));
    for change in ["保持", "另建", "搬走", "换回"] {
        let sub = root.join("sub");
        fs::create_dir_all(&sub)?;
        fs::write(sub.join("doc"), b"old")?;
        let folder = directory(&sub)?;
        let file = crate::files::wrap(fs::File::open(sub.join("doc"))?.into(), true)?;
        let entries = list(&folder, "DOC")?;
        let own = Anchor::on(&root, moved).ok_or(io::ErrorKind::Unsupported)?;
        let id = sub.join("doc").metadata()?.ino();
        let watch = mark::at_start(&root, &own, id)?;
        let fd = folder.storage().raw();
        let stat = |f: &File<MacFile>| f.storage().stat().map_err(|s| io::Error::other(format!("{s:?}")));
        let mut scan = Listing::start(fd, &stat(&folder)?).ok_or(io::ErrorKind::InvalidData)?;
        scan.observe(0, "doc".as_ref(), &stat(&file)?);
        if change == "另建" {
            fs::write(sub.join("new"), b"")?;
        }
        if change == "搬走" || change == "换回" {
            fs::rename(&sub, root.join("away"))?;
            if change == "换回" {
                fs::rename(root.join("away"), &sub)?;
            } else {
                fs::create_dir(&sub)?;
                fs::write(sub.join("doc"), b"other")?;
            }
        }
        scan.finish(fd, &entries);
        let name: Vec<_> = "sub\\doc".encode_utf16().collect();
        assert_eq!(watch.shared.lock().watcher.needs_original(&name, id), change != "保持", "{change}");
        drop(watch);
        drop((own, folder, file));
        fs::remove_dir_all(&root)?;
    }
    Ok(())
}

/// Window/watch_delete_tree、watch_rename。沙盒外核对真实事件，随后再建一件查迟到重报。
#[test]
#[ignore = "沙盒外用真 FSEvents 复验"]
fn listed_with_system_events() -> io::Result<()> {
    check_system_events(|folder| {
        assert_eq!(list(&directory(&folder.at("in"))?, "DOC")?.len(), 1);
        Ok(())
    })
}

/// Window/watch_delete_tree、watch_rename。按名字查属性和读开后由 Mac 直接改名或删除。
#[test]
#[ignore = "沙盒外用真 FSEvents 复验"]
fn lookup_with_system_events() -> io::Result<()> {
    for read in [false, true] {
        check_system_events(|folder| {
            let drives = crate::files::Drives::default();
            drives.set(b'C', folder.0.clone());
            assert_eq!(probe(&drives, (&dos("IN/DOC")).into(), read)?, folder.at("in/doc").metadata()?.ino());
            Ok(())
        })?;
    }
    Ok(())
}

fn check_system_events(see: impl Fn(&Folder) -> io::Result<()>) -> io::Result<()> {
    for remove in [false, true] {
        let folder = Folder::new("listed");
        folder.write("in/doc");
        let here = folder.0.metadata()?;
        let watch = Watch::start(folder.0.clone(), (here.dev(), here.ino()), base_nt::notify::FILE_NAME, true, 4096)
            .ok_or(io::ErrorKind::Unsupported)?;
        see(&folder)?;
        if remove {
            folder.delete("in/doc");
            assert_eq!(until(&watch, &["2"]), ["2:in\\doc"]);
        } else {
            folder.rename("in/doc", "in/new");
            assert_eq!(until(&watch, &["4", "5"]), ["4:in\\doc", "5:in\\new"]);
        }
        folder.write("next");
        assert_eq!(until(&watch, &["1"]), ["1:next"]);
        assert!(rest(&watch).is_empty());
    }
    Ok(())
}

fn dos(name: &str) -> base_nt::dos::FilePath {
    let parts = name.split('/').map(|s| s.encode_utf16().collect()).collect();
    base_nt::dos::FilePath { drive: b'C', parts, must_be_folder: false }
}

/// NtQueryAttributesFile/other_case_sensitive、Swap/list。程序的大小写不一定和盘上一样，
/// 有时是照开着的目录查。旧名必须是盘上的写法。
fn probe(drives: &crate::files::Drives, asked: crate::files::Asked, read: bool) -> io::Result<u64> {
    use crate::files;
    let err = |s| io::Error::other(format!("{s:?}"));
    if read {
        let how = base_nt::file::open_options(0x10_0081, 7, 0x20).map_err(err)?;
        let file = files::open_once(drives, asked, how, false, false).map_err(err)?.ok_or(io::ErrorKind::NotFound)?;
        Ok(file.storage().stat().map_err(err)?.st_ino)
    } else {
        let found = files::for_attributes(drives, asked).map_err(err)?;
        std::hint::black_box(files::network_open_information(&found));
        Ok(found.metadata.ino())
    }
}

fn try_lookup(read: bool) -> io::Result<()> {
    replay(if read { "读开" } else { "查属性" }, |root, _, order, id| {
        let drives = crate::files::Drives::default();
        drives.set(b'C', root.to_owned());
        let got = if order == 2 {
            let below = crate::files::Below {
                root: Arc::new(directory(&root.join("项目/src"))?),
                parts: dos("稿.TXT").parts,
                must_be_folder: false,
            };
            probe(&drives, (&below).into(), read)?
        } else {
            let path = dos(["项目/src/稿.txt", "项目/SRC/稿.TXT"][order]);
            probe(&drives, (&path).into(), read)?
        };
        assert_eq!(got, id);
        Ok(())
    })
}

#[test]
fn first_change_after_read() -> io::Result<()> {
    try_lookup(true)
}

#[test]
fn first_change_after_attributes() -> io::Result<()> {
    try_lookup(false)
}

/// ADR 0306。已有文件分别查一遍和多遍，登记监看的时间不算。
#[test]
#[ignore = "手动计时"]
fn lookup_cost() -> io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-look-{}", std::process::id()));
    fs::create_dir_all(root.join("sub"))?;
    let own = Anchor::on(&root, moved).ok_or(io::ErrorKind::Unsupported)?;
    let drives = crate::files::Drives::default();
    drives.set(b'C', root.clone());
    let mut paths = Vec::new();
    for i in 0..256 {
        let name = format!("sub/item{i}.txt");
        fs::write(root.join(&name), b"old")?;
        paths.push(dos(&name));
    }
    let id = root.join("sub/item255.txt").metadata()?.ino();
    for read in [false, true] {
        for kind in ["无", "首次", "重复"] {
            let mut times = [0; 9];
            let mut watch = None;
            if kind == "重复" {
                watch = Some(mark::at_start(&root, &own, id)?);
                for path in &paths {
                    probe(&drives, path.into(), read)?;
                }
            }
            for t in &mut times {
                if kind == "首次" {
                    watch = Some(mark::at_start(&root, &own, id)?);
                }
                let start = Instant::now();
                for path in &paths {
                    probe(&drives, path.into(), read)?;
                }
                *t = start.elapsed().as_nanos() / paths.len() as u128;
            }
            drop(watch);
            times.sort_unstable();
            eprintln!("读开 {read} {kind} 中位 {} 纳秒 {times:?}", times[4]);
        }
    }
    fs::remove_dir_all(root)
}

/// Window/watch_moved、watch_stale、Swap/list。在查到状态、要问全名之间换掉路径。
/// 根目录、原件和中间层有一处对不上就不能记。两份监看同时有效时只问一次全名。
#[test]
fn lookup_rechecks_the_path() -> io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-probe-{}", std::process::id()));
    for change in ["不动", "换文件", "改写", "添名", "换成链接", "换根", "关闭"] {
        let sub = root.join("in/sub");
        fs::create_dir_all(&sub)?;
        let path = sub.join("doc");
        fs::write(&path, b"old")?;
        let stat = crate::files::Metadata::direct(&path)?.0;
        let id = stat.st_ino;
        let mut watches = Vec::new();
        for at in [&root, &root.join("in")] {
            let own = Anchor::on(at, moved).ok_or(io::ErrorKind::Unsupported)?;
            watches.push(mark::at_start(at, &own, id)?);
        }
        let mut times = 0;
        let swapped = root.with_extension("away");
        let swap = || -> io::Result<()> {
            match change {
                "换文件" => {
                    fs::rename(&path, root.join("old"))?;
                    fs::write(&path, b"new")?;
                }
                "改写" => fs::write(&path, b"edited")?,
                "添名" => fs::hard_link(&path, root.join("copy"))?,
                "换成链接" => {
                    fs::rename(&sub, root.join("old"))?;
                    std::os::unix::fs::symlink("../old", &sub)?;
                }
                "换根" => {
                    fs::rename(&root, &swapped)?;
                    fs::create_dir_all(root.join("in"))?;
                    fs::rename(swapped.join("in/sub"), &sub)?;
                }
                "关闭" => {
                    for w in &watches {
                        w.shared.lock().closed = true;
                    }
                }
                _ => {}
            }
            Ok(())
        };
        let mut result = Ok(());
        looked_up(&stat, || {
            times += 1;
            result = swap();
            Some(path.clone())
        });
        result?;
        assert_eq!(times, 1);
        for (w, name) in watches.iter().zip(["in\\sub\\doc", "sub\\doc"]) {
            let name: Vec<_> = name.encode_utf16().collect();
            assert_eq!(w.shared.lock().watcher.needs_original(&name, id), change != "不动", "{change}");
            assert!(rest_now(w).is_empty());
        }
        if change == "不动" {
            looked_up(&stat, || {
                times += 1;
                Some(path.clone())
            });
            assert_eq!(times, 1);
        }
        drop(watches);
        if change == "换根" {
            fs::remove_dir_all(swapped)?;
        }
        fs::remove_dir_all(&root)?;
    }
    Ok(())
}
