// SPDX-License-Identifier: LGPL-2.1-or-later
//! 换到一半断了、正好又有人动了同一个名字：用户的东西一样不少，名字上不是原来的就是新的（ADR 0401）
use super::super::tests::{dos, given, matching};
use super::super::{find, find_itself, open_existing_with};
use super::*;
use base_nt::file::Storage;
use base_nt::listing::Filter;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

const ALL: u32 = 0x1F_01FF;
type Step = Box<dyn Fn(&str) -> io::Result<()>>;
/// 是不是文件夹、先是什么（空的，或者已经设好的）、要做什么、做成了是不是链接
type Case = (bool, Option<Vec<u8>>, Vec<u8>, bool);

thread_local! {
    static STEP: std::cell::RefCell<Option<Step>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn step(at: &str) -> io::Result<()> {
    STEP.with_borrow(|step| step.as_ref().map_or(Ok(()), |step| step(at)))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// 联接的数据，指着 `to`（`D:\in`）
fn junction(to: &str) -> Vec<u8> {
    let (substitute, print) = (wide(&format!(r"\??\{to}")), wide(to));
    let (a, b) = (substitute.len() as u16 * 2, print.len() as u16 * 2);
    let mut out = base_nt::file::IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    for short in [12 + a + b, 0, 0, a, a + 2, b] {
        out.extend_from_slice(&short.to_le_bytes());
    }
    out.extend(substitute.iter().chain(&[0]).chain(&print).chain(&[0]).flat_map(|c| c.to_le_bytes()));
    out
}

fn symlink(to: &str) -> Vec<u8> {
    control::symlink_data(&wide(to), &wide(to), true)
}

fn remove(tag: u32) -> Vec<u8> {
    [&tag.to_le_bytes()[..], &[0; 4]].concat()
}

/// 照 CreateFile 带 FILE_FLAG_OPEN_REPARSE_POINT 开 `path` 自己
fn open_itself(drives: &Drives, path: &str) -> File<MacFile> {
    let how = Open { access: ALL, keeps_position: true, want: Want::Either, share: 7, mode: 0x20 };
    let found = find_itself(drives, &dos(path)).unwrap();
    open_existing_with(&found, how, false, false, None, None).unwrap().unwrap().with_mode(0x20)
}

fn change(drives: &Drives, path: &str, raw: &[u8]) -> Result<Option<File<MacFile>>, Status> {
    let file = open_itself(drives, path);
    let done = if raw.len() == 8 { clear } else { set };
    done(drives, (&file, ALL), raw)
}

/// `folder` 里程序看得到的名字，顺便把半路断了的收拾掉
fn listed(drives: &Drives, folder: &str) -> Vec<String> {
    let mask = matching("*");
    let entries = open_itself(drives, folder).storage().entries(&Filter::from_upper(&mask)).unwrap();
    let mut names: Vec<String> = entries.iter().map(|entry| String::from_utf16_lossy(&entry.name)).collect();
    names.sort();
    names.retain(|name| name != "." && name != "..");
    names
}

/// 这个进程搁着的都当是一个已经没了的进程搁的；答有几个
fn abandon(folder: &Path) -> usize {
    let mut child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
    let (dead, mine) = (child.id(), std::process::id());
    child.wait().unwrap();
    let mut count = 0;
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap();
        if let Some(rest) = name.strip_prefix(&format!(".keainie-{mine}-")) {
            std::fs::rename(entry.path(), folder.join(format!(".keainie-{dead}-{rest}"))).unwrap();
            count += 1;
        }
    }
    count
}

fn on_disk(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(folder).unwrap().flatten().map(|entry| entry.file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

/// 建、换、去掉，每一步都断一回：名字上总有一个，那头和旁边的文件都在，断了留下的列一遍就没了，再来一遍做得成
#[test]
fn every_way_to_stop_halfway_loses_nothing() {
    let mount = base_nt::file::IO_REPARSE_TAG_MOUNT_POINT;
    let link = base_nt::file::IO_REPARSE_TAG_SYMLINK;
    let cases: [Case; 7] = [
        (true, None, junction(r"D:\in"), true),
        (true, None, symlink("in"), true),
        (false, None, symlink(r"in\a.txt"), true),
        (true, Some(junction(r"D:\other")), junction(r"D:\in"), true),
        (true, Some(junction(r"D:\in")), remove(mount), false),
        (true, Some(symlink("in")), remove(link), false),
        (false, Some(symlink(r"in\a.txt")), remove(link), false),
    ];
    let mut stopped = 0;
    for (n, (folder, before, raw, becomes_link)) in cases.into_iter().enumerate() {
        for stop in ["建了链接", "建好了", "换好了"] {
            let (root, drives) = given(&format!("reparse-stop-{n}"));
            let game = root.join("game");
            let name = game.join("x");
            if folder { std::fs::create_dir(&name) } else { std::fs::write(&name, "") }.unwrap();
            if let Some(before) = &before {
                assert!(change(&drives, r"D:\x", before).unwrap().is_some());
            }
            let was_link = name.symlink_metadata().unwrap().is_symlink();
            assert_eq!(was_link, before.is_some());
            STEP.set(Some(Box::new(move |at| match at == stop {
                true => Err(io::ErrorKind::Interrupted.into()),
                false => Ok(()),
            })));
            let done = change(&drives, r"D:\x", &raw);
            STEP.set(None);
            let now = name.symlink_metadata().unwrap();
            let what = format!("第 {n} 种，停在{stop}");
            if stop == "建了链接" && !becomes_link {
                // 去掉的不建链接，走不到这一步
                assert!(done.is_ok(), "{what}");
            } else {
                stopped += 1;
                assert_eq!(done.err(), Some(Status::UNSUCCESSFUL), "{what}");
                assert_eq!(now.is_symlink(), if stop == "换好了" { becomes_link } else { was_link }, "{what}");
                assert_eq!(abandon(&game), 1, "{what}");
            }
            assert_eq!(listed(&drives, r"D:\"), ["in", "x"], "{what}");
            assert_eq!(on_disk(&game), ["in", "x"], "{what}");
            assert_eq!(std::fs::read(game.join("in/a.txt")).unwrap(), b"inside", "{what}");
            // 半路断了的再来一遍。已经成了的去掉要答「不是」，设的换一回一样的
            match change(&drives, r"D:\x", &raw) {
                Ok(again) => assert!(again.is_some(), "{what}"),
                Err(status) => assert_eq!((status, becomes_link), (Status::NOT_A_REPARSE_POINT, false), "{what}"),
            }
            assert_eq!(name.symlink_metadata().unwrap().is_symlink(), becomes_link, "{what}");
            assert_eq!(on_disk(&game), ["in", "x"], "{what}");
            std::fs::remove_dir_all(root).unwrap();
        }
    }
    assert_eq!(stopped, 4 * 3 + 3 * 2);
}

/// 换的时候别的程序往文件夹里放了东西、往文件里写了字、整个换成了别的：都还在原来的名字上，旁边不留东西
#[test]
fn what_arrives_during_the_exchange_stays() {
    for (n, at) in ["建好了", "换好了"].into_iter().enumerate() {
        for what in ["放进去", "写进去", "换掉"] {
            let (root, drives) = given(&format!("reparse-race-{n}-{}", what.len()));
            let (game, name) = (root.join("game"), root.join("game/x"));
            let folder = what != "写进去";
            if folder { std::fs::create_dir(&name) } else { std::fs::write(&name, "") }.unwrap();
            let old = std::fs::File::open(&name).unwrap();
            let once = std::cell::Cell::new(false);
            let (here, from) = (game.clone(), name.clone());
            STEP.set(Some(Box::new(move |now| {
                if now != at || once.replace(true) {
                    return Ok(());
                }
                // 换好以后，原来那个在旁边
                let beside = || on_disk(&here).into_iter().find(|name| name.starts_with(".keainie-")).unwrap();
                let old = if at == "换好了" { here.join(beside()) } else { from.clone() };
                match what {
                    "放进去" => std::fs::write(old.join("save.dat"), "user"),
                    "写进去" => std::fs::write(old, "user"),
                    _ => {
                        std::fs::rename(&from, here.join("moved"))?;
                        std::fs::create_dir(&from)?;
                        std::fs::write(from.join("save.dat"), "user")
                    }
                }
            })));
            let raw = if folder { junction(r"D:\in") } else { symlink(r"in\a.txt") };
            let done = change(&drives, r"D:\x", &raw);
            STEP.set(None);
            let read = |path: PathBuf| std::fs::read_to_string(path).unwrap_or_default();
            let what = format!("{at}以后{what}");
            if what.ends_with("换掉") {
                // 原来那个空文件夹搬到了别处：不管跟着换了没有，别人的都在
                assert_eq!(read(name.join("save.dat")), "user", "{what}");
            } else {
                assert!(done.is_err(), "{what}");
                assert_eq!(name.symlink_metadata().unwrap().ino(), old.metadata().unwrap().ino(), "{what}");
                let kept = if folder { name.join("save.dat") } else { name.clone() };
                assert_eq!(read(kept), "user", "{what}");
            }
            assert!(!on_disk(&game).iter().any(|name| name.starts_with(".keainie-")), "{what}");
            std::fs::remove_dir_all(root).unwrap();
        }
    }
}

/// 换好以后马上断了，换下来的那个里头又正好有人放了东西：不删，列的时候照样看得见
#[test]
fn a_leftover_with_something_inside_is_shown() {
    let (root, drives) = given("reparse-leftover");
    let game = root.join("game");
    std::fs::create_dir(game.join("x")).unwrap();
    STEP.set(Some(Box::new(|at| if at == "换好了" { Err(io::ErrorKind::Interrupted.into()) } else { Ok(()) })));
    assert!(change(&drives, r"D:\x", &junction(r"D:\in")).is_err());
    STEP.set(None);
    assert_eq!(abandon(&game), 1);
    let left = on_disk(&game).into_iter().find(|name| name.starts_with(".keainie-")).unwrap();
    std::fs::write(game.join(&left).join("save.dat"), "user").unwrap();
    assert_eq!(listed(&drives, r"D:\"), [left.as_str(), "in", "x"]);
    assert_eq!(std::fs::read_to_string(game.join(left).join("save.dat")).unwrap(), "user");
    std::fs::remove_dir_all(root).unwrap();
}

/// 联接指到没给程序的地方、`..` 爬出盘、只读挂着的系统文件夹：建得了，走不出去，从它进系统文件夹也一样不许改
#[test]
fn a_link_does_not_lead_out_of_the_drives() {
    let (root, drives) = given("reparse-fence");
    let system = root.join("runtime");
    std::fs::create_dir(&system).unwrap();
    std::fs::write(system.join("kernel32.dll"), "ours").unwrap();
    drives.mount_read_only(b'C', r"windows\system32", system.clone());
    let made = |name: &str, raw: &[u8]| {
        std::fs::create_dir(root.join("game").join(name)).unwrap();
        change(&drives, &format!(r"D:\{name}"), raw).unwrap().unwrap()
    };
    let missing = Err(Status::OBJECT_PATH_NOT_FOUND);
    let status = |path: &str| find(&drives, &dos(path)).map(|found| found.read_only);
    // 没有的盘、共享、爬过了根
    made("drive", &junction(r"Q:\secret"));
    assert_eq!(status(r"D:\drive"), missing);
    made("share", &junction(r"UNC\host\share"));
    assert_eq!(status(r"D:\share"), Err(Status::BAD_NETWORK_NAME));
    made("up", &symlink(r"..\secret"));
    assert_eq!(status(r"D:\up"), Err(Status::IO_REPARSE_DATA_INVALID));
    assert_eq!(status(r"D:\up\a.txt"), missing);
    made("far", &symlink(r"..\..\..\..\..\..\..\..\..\..\..\..\etc"));
    assert_eq!(status(r"D:\far"), Err(Status::IO_REPARSE_DATA_INVALID));
    assert_eq!(status(r"D:\far\hosts"), missing);
    // 里面的走得到，也能写
    made("near", &junction(r"D:\in"));
    assert_eq!(status(r"D:\near\a.txt"), Ok(false));
    // 从联接走进系统文件夹
    made("system", &junction(r"C:\windows\system32"));
    assert_eq!(status(r"D:\system"), Ok(true));
    assert_eq!(status(r"D:\system\kernel32.dll"), Ok(true));
    let place = super::super::locate(&drives, &dos(r"D:\system\new.dll"));
    assert!(matches!(place, Ok(super::super::Place::Missing { read_only: true, .. })), "{place:?}");
    std::fs::remove_dir_all(root).unwrap();
}

/// 记的读坏了、别的版本的当没有；没坏的原样读回
#[test]
fn a_broken_record_is_only_a_mac_link() {
    let (root, drives) = given("reparse-record");
    let at = root.join("game/x");
    std::fs::create_dir(&at).unwrap();
    // 名字长得一次读不完
    let deep = format!(r"D:\{}", ["long-folder-name"; 40].join(r"\"));
    let raw = junction(&deep);
    let file = change(&drives, r"D:\x", &raw).unwrap().unwrap();
    assert!(raw.len() > 1024);
    assert_eq!(file.storage().reparse_data(), Some(raw.clone()));
    let link = nolinks::open_itself(&at).unwrap();
    assert_eq!(kept(link.as_raw_fd()).unwrap().data, raw);
    assert_eq!(marked_at(&at), Some(Points::Junction));
    let good = [&[VERSION], &raw[..]].concat();
    for bad in [&b""[..], &[VERSION], &[9, 3, 0, 0, 0xa0], &good[..good.len() - 1]] {
        // 安全：link 是打开的，名字以 0 结尾
        let done = unsafe {
            libc::fremovexattr(link.as_raw_fd(), NAME.as_ptr(), 0);
            libc::fsetxattr(link.as_raw_fd(), NAME.as_ptr(), bad.as_ptr().cast(), bad.len(), 0, 0)
        };
        assert_eq!(done, 0);
        assert!(kept(link.as_raw_fd()).is_none());
    }
    // 抄走时没带权限位的，照 Mac 的链接看：断着的算文件的。设只读再取消，还认得
    // 安全：link 是打开的
    let mode = |mode| assert_eq!(unsafe { libc::fchmod(link.as_raw_fd(), mode) }, 0);
    for points in [Points::File, Points::Folder, Points::Junction] {
        mode((0o700 | mark(points)) & !0o222);
        assert_eq!(marked_at(&at), Some(points));
    }
    for ordinary in [0o755, 0o777, 0o700, 0o750, 0o555] {
        mode(ordinary);
        assert_eq!((marked_at(&at), points_at(&at, &Metadata::of_itself(&at).unwrap())), (None, Points::File));
    }
    std::fs::remove_dir_all(root).unwrap();
}

/// 空文件、空文件夹身上的附加流：变成链接、再变回来都还在（nt-answers/adsuse.c 的 link_with_stream）
#[test]
fn streams_stay_through_the_exchange() {
    let (root, drives) = given("reparse-streams");
    let game = root.join("game");
    let key = c"io.github.lexzeon.keainie.stream.test";
    let get = |path: &Path| {
        let mut bytes = [0u8; 20];
        let file = nolinks::open_itself(path).unwrap();
        // 安全：file 是打开的，名字以 0 结尾，bytes 是自己的内存
        let n = unsafe { libc::fgetxattr(file.as_raw_fd(), key.as_ptr(), bytes.as_mut_ptr().cast(), 20, 0, 0) };
        usize::try_from(n).ok().map(|n| bytes[..n].to_vec())
    };
    std::fs::write(game.join("f"), "").unwrap();
    std::fs::create_dir(game.join("d")).unwrap();
    for (name, data, tag) in [
        ("f", symlink("in"), base_nt::file::IO_REPARSE_TAG_SYMLINK),
        ("d", junction(r"D:\in"), base_nt::file::IO_REPARSE_TAG_MOUNT_POINT),
    ] {
        let (path, dos) = (game.join(name), format!(r"D:\{name}"));
        let file = std::fs::File::open(&path).unwrap();
        // 安全：同上
        assert_eq!(unsafe { libc::fsetxattr(file.as_raw_fd(), key.as_ptr(), b"kept".as_ptr().cast(), 4, 0, 0) }, 0);
        change(&drives, &dos, &data).unwrap();
        assert!(path.is_symlink());
        assert_eq!(get(&path).as_deref(), Some(&b"kept"[..]), "{name}");
        // 换个地方指，还在
        change(&drives, &dos, &data).unwrap();
        change(&drives, &dos, &remove(tag)).unwrap();
        assert!(!path.is_symlink());
        assert_eq!(get(&path).as_deref(), Some(&b"kept"[..]), "{name}");
    }
    std::fs::remove_dir_all(root).unwrap();
}
