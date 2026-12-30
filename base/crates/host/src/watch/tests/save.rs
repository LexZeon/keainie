// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 Window/watch_replace、watch_between 和 WD/save_over。走宿主改名，
//! 看补报时刻和迟到消息。除了最后一题，都用真目录、真 vnode，手动交原流。
use super::*;

// Window/watch_delete_tree、watch_replace。按程序给的路径带 DELETE 打开源件。
pub(super) fn open_source(
    root: &Path,
    from: &str,
    remove: bool,
) -> Result<(crate::files::Drives, File<MacFile>), Status> {
    use crate::files::{self, Drives};
    let drives = Drives::default();
    drives.set(b'C', root.to_owned());
    let parts = from.split('/').map(|part| part.encode_utf16().collect()).collect();
    let path = base_nt::dos::FilePath { drive: b'C', parts, must_be_folder: false };
    let files::Place::Found(found) = files::locate_target(&drives, &path)? else {
        return Err(Status::OBJECT_NAME_NOT_FOUND);
    };
    let open = base_nt::file::open_options(0x11_0080, 7, 0x20)?;
    let source = files::open_existing(&found, open, false, remove)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    Ok((drives, source))
}

// Window/watch_replace。和单段改名、整路径改名共用文件表，进到真实的文件覆盖入口。
pub(super) fn save_over(root: &Path, from: &str, beside: bool, replace: bool) -> Result<(), Status> {
    save_as(root, from, "doc", beside, replace)
}

fn save_as(root: &Path, from: &str, to: &str, beside: bool, replace: bool) -> Result<(), Status> {
    use crate::files;
    let (drives, source) = open_source(root, from, false)?;
    let name: Vec<_> = to.encode_utf16().collect();
    let target = if beside {
        files::beside(&drives, &source, to)
    } else {
        let path = base_nt::dos::FilePath { drive: b'C', parts: [name.clone()].into(), must_be_folder: false };
        files::locate_target(&drives, &path)
    };
    let how = base_nt::file::LinkHow { replace, ..Default::default() };
    files::rename(&drives, &source, target?, &name, how)
}

/// Window/watch_replace、WD/save_over。真目录里改名盖掉正名，先取一次，再送迟到的原流。
#[test]
fn save_over_before_the_stream() -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-save-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    let (tmp, doc) = (root.join("稿.tmp"), root.join("doc"));
    std::fs::write(&doc, b"old")?;
    let old = doc.metadata()?.ino();
    std::fs::write(&tmp, b"new")?;
    let id = tmp.metadata()?.ino();
    let watch = with_delayed_stream(&root)?;
    let start = Instant::now();
    assert_eq!(save_over(&root, "稿.tmp", false, true), Ok(()));
    while start.elapsed() < Duration::from_millis(1500) && !watch.shared.lock().watcher.is_ready() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let early = rest_now(&watch);
    eprintln!("覆盖 {} 毫秒 {early:?}", start.elapsed().as_millis());
    watch.shared.heard(
        0,
        vec![
            Said::Name("稿.tmp".into(), CREATED | RENAMED, 10, Some(id)),
            Said::Name("doc".into(), REMOVED, 11, Some(old)),
            Said::Name("doc".into(), RENAMED, 12, Some(id)),
        ],
    );
    let late = rest_now(&watch);
    eprintln!("原流到 {late:?}");
    drop(watch);
    assert_eq!(std::fs::read(&doc)?, b"new");
    std::fs::remove_file(doc)?;
    std::fs::remove_dir(root)?;
    assert_eq!(early, ["2:doc", "4:稿.tmp", "5:doc"]);
    assert!(late.is_empty());
    Ok(())
}

/// WD/save_over、Window/watch_between。两份监看，一份先听到建临时稿，另一份完全没听到。
/// 目标按单段名给。覆盖失败不能排补报，盖成功后两份各收全套，先到的名字只交一次。
#[test]
fn save_over_with_a_new_draft() -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-draft-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    let (tmp, doc) = (root.join("tmp"), root.join("doc"));
    std::fs::write(&doc, b"old")?;
    let a = with_delayed_stream(&root)?;
    let b = with_delayed_stream(&root)?;
    std::fs::write(&tmp, b"new")?;
    let id = tmp.metadata()?.ino();
    assert_eq!(save_over(&root, "tmp", true, false), Err(Status::OBJECT_NAME_COLLISION));
    assert!(a.shared.lock().saved.is_empty());
    assert_eq!(std::fs::read(&doc)?, b"old");
    assert_eq!(save_over(&root, "tmp", true, true), Ok(()));
    a.shared.heard(0, vec![Said::Name("tmp".into(), CREATED, 14, Some(id))]);
    for watch in [&a, &b] {
        // 不等定时器，直接复查这一次写入。
        assert!(!watch.shared.lock().saved.is_empty());
        watch.shared.lock().dirty = Instant::now().checked_sub(Duration::from_secs(1));
        watch.shared.tidy();
        assert_eq!(rest_now(watch), ["1:tmp", "2:doc", "4:tmp", "5:doc"]);
        watch.shared.heard(
            0,
            vec![
                Said::Name("tmp".into(), CREATED | RENAMED, 15, Some(id)),
                Said::Name("doc".into(), RENAMED, 16, Some(id)),
            ],
        );
        assert!(!watch.shared.lock().watcher.waiting_for_rename());
        assert!(rest_now(watch).is_empty());
    }
    drop((a, b));
    std::fs::remove_file(doc)?;
    std::fs::remove_dir(root)
}

/// Window/watch_replace、watch_move_tree。来源不在这一层，或者硬链接不唯一，
/// 两份名单相似也不能报成本层改名。
#[test]
fn save_over_needs_the_same_folder_and_a_single_name() -> std::io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-origin-{}", std::process::id()));
    std::fs::create_dir_all(root.join("in"))?;
    for from in ["in/tmp", "tmp"] {
        std::fs::write(root.join("doc"), b"old")?;
        std::fs::write(root.join(from), b"new")?;
        if from == "tmp" {
            std::fs::hard_link(root.join(from), root.join("in/link"))?;
        }
        let watch = with_delayed_stream(&root)?;
        assert_eq!(save_over(&root, from, false, true), Ok(()));
        assert!(watch.shared.lock().saved.is_empty());
        watch.shared.lock().dirty = Instant::now().checked_sub(Duration::from_secs(1));
        watch.shared.tidy();
        assert!(rest_now(&watch).is_empty());
    }
    std::fs::remove_dir_all(root)
}

/// Window/watch_replace。扣住系统事件，收到补报才放手。需要同一 APFS 卷上的真实事件流。
#[test]
#[ignore = "沙盒外用真 FSEvents 复验"]
fn save_over_with_system_events() -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let folder = Folder::new("save-over");
    folder.write("doc");
    folder.write("tmp");
    let here = folder.0.metadata()?;
    let watch = Watch::start(folder.0.clone(), (here.dev(), here.ino()), base_nt::notify::FILE_NAME, false, 4096)
        .ok_or(std::io::ErrorKind::Unsupported)?;
    assert!(watch._changes.is_some() && wait_for(|| watch.shared.lock().cut.is_some()));
    let slow = streams::slow::begin_now();
    assert_eq!(save_over(&folder.0, "tmp", false, true), Ok(()));
    assert!(wait_for(|| streams::slow::has(&folder.at("doc"), RENAMED)));
    assert!(wait_for(|| watch.shared.lock().watcher.is_ready()));
    assert_eq!(rest_now(&watch), ["2:doc", "4:tmp", "5:doc"]);
    drop(slow);
    assert!(wait_for(|| !watch.shared.lock().watcher.waiting_for_rename()));
    folder.write("next");
    assert_eq!(until(&watch, &["1"]), ["1:next"]);
    assert!(rest(&watch).is_empty());
    Ok(())
}

/// WD/save_over、Window/watch_between。同一临时名连存三稿，第二、三稿之间不等复查。
/// 先扣住名字消息，最后把三稿一起交回来，看会不会把早已盖掉的稿子报回来。
#[test]
fn repeated_saves_before_the_stream() -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-resave-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    let (tmp, doc) = (root.join("tmp"), root.join("doc"));
    std::fs::write(&doc, b"old")?;
    let watch = with_delayed_stream(&root)?;
    let mut news = Vec::new();
    let mut got = Vec::new();
    for count in [1, 2] {
        let start = Instant::now();
        for _ in 0..count {
            let old = doc.metadata()?.ino();
            let seq = news.len() as u64 + 10;
            std::fs::write(&tmp, seq.to_string())?;
            let id = tmp.metadata()?.ino();
            assert_eq!(save_over(&root, "tmp", seq.is_multiple_of(2), true), Ok(()));
            news.extend([
                Said::Name("tmp".into(), CREATED | RENAMED, seq, Some(id)),
                Said::Name("doc".into(), REMOVED, seq + 1, Some(old)),
                Said::Name("doc".into(), RENAMED, seq + 2, Some(id)),
            ]);
        }
        while start.elapsed() < Duration::from_millis(1500) && !watch.shared.lock().watcher.is_ready() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let early = rest_now(&watch);
        eprintln!("连存 {count} 稿 {} 毫秒 {early:?}", start.elapsed().as_millis());
        got.extend(early);
    }
    watch.shared.heard(0, news);
    let late = rest_now(&watch);
    eprintln!("原流到 {late:?}");
    drop(watch);
    assert_eq!(std::fs::read(&doc)?, b"16");
    std::fs::remove_file(doc)?;
    std::fs::remove_dir(root)?;
    assert_eq!(got, ["1:tmp", "2:doc", "4:tmp", "5:doc"].repeat(3));
    assert!(late.is_empty());
    Ok(())
}

/// WD/save_over、Window/watch_between。末稿改好以前扣住真流，确认连存两次只交两套动作。
#[test]
#[ignore = "沙盒外用真 FSEvents 复验"]
fn repeated_saves_with_system_events() -> std::io::Result<()> {
    two_saves_with_system_events("tmp")
}

/// WD/save_over、Window/watch_replace。第二次改用另一临时名，迟到的第一稿不能再报。
#[test]
#[ignore = "沙盒外用真 FSEvents 复验"]
fn changing_drafts_with_system_events() -> std::io::Result<()> {
    two_saves_with_system_events("next.tmp")
}

fn two_saves_with_system_events(second: &str) -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let folder = Folder::new("resave");
    folder.write("doc");
    let here = folder.0.metadata()?;
    let watch = Watch::start(folder.0.clone(), (here.dev(), here.ino()), base_nt::notify::FILE_NAME, false, 4096)
        .ok_or(std::io::ErrorKind::Unsupported)?;
    assert!(watch._changes.is_some() && wait_for(|| watch.shared.lock().cut.is_some()));
    let slow = streams::slow::begin_now();
    for (name, beside) in [("tmp", true), (second, false)] {
        folder.write(name);
        assert_eq!(save_over(&folder.0, name, beside, true), Ok(()));
    }
    assert!(wait_for(|| streams::slow::has(&folder.at("doc"), RENAMED)));
    let mut expected = vec!["1:tmp".to_owned(), "2:doc".into(), "4:tmp".into(), "5:doc".into()];
    expected.extend([format!("1:{second}"), "2:doc".into(), format!("4:{second}"), "5:doc".into()]);
    assert_eq!(until(&watch, &[""; 8]), expected);
    drop(slow);
    folder.write("next");
    assert_eq!(until(&watch, &["1"]), ["1:next"]);
    assert!(rest(&watch).is_empty());
    Ok(())
}

/// WD/save_over、Window/watch_between。编辑器一次存两件，再交错地存三稿。
/// 每次先等复查，最后才交回两件的消息，不能按正名分组打乱先后。
#[test]
fn several_documents_before_the_stream() -> std::io::Result<()> {
    let doc = ("稿.tmp", "正文", true);
    let index = ("x.tmp", "index", false);
    delayed_saves("同目录", [&[doc, index], &[index, doc, index]], "正文", [b"19", b"22"])
}

/// WD/save_over、Window/watch_replace、watch_between。每次另取临时名，跨两次复查，
/// 第二次还交错存索引、重用最早的临时名。等所有补报后才送回五稿的原流。
#[test]
fn changing_drafts_before_the_stream() -> std::io::Result<()> {
    delayed_saves(
        "轮换",
        [
            &[("甲.tmp", "doc", true), ("乙.tmp", "doc", false)],
            &[("丙.tmp", "doc", true), ("x.tmp", "index", false), ("甲.tmp", "doc", true)],
        ],
        "doc",
        [b"22", b"19"],
    )
}

fn delayed_saves(
    label: &str,
    rounds: [&[(&str, &str, bool)]; 2],
    doc: &str,
    expected: [&[u8]; 2],
) -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-project-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    for name in [doc, "index"] {
        std::fs::write(root.join(name), b"old")?;
    }
    let watch = with_delayed_stream(&root)?;
    let mut news = Vec::new();
    let mut got = Vec::new();
    let mut want = Vec::new();
    for round in rounds {
        let start = Instant::now();
        for &(from, to, beside) in round {
            let old = root.join(to).metadata()?.ino();
            let seq = news.len() as u64 + 10;
            std::fs::write(root.join(from), seq.to_string())?;
            let id = root.join(from).metadata()?.ino();
            assert_eq!(save_as(&root, from, to, beside, true), Ok(()));
            news.extend([
                Said::Name(from.into(), CREATED | RENAMED, seq, Some(id)),
                Said::Name(to.into(), REMOVED, seq + 1, Some(old)),
                Said::Name(to.into(), RENAMED, seq + 2, Some(id)),
            ]);
            want.extend([format!("1:{from}"), format!("2:{to}"), format!("4:{from}"), format!("5:{to}")]);
        }
        while start.elapsed() < Duration::from_millis(1500) && !watch.shared.lock().watcher.is_ready() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let early = rest_now(&watch);
        eprintln!("{label} {} 稿 {} 毫秒 {early:?}", round.len(), start.elapsed().as_millis());
        got.extend(early);
    }
    watch.shared.heard(0, news);
    let late = rest_now(&watch);
    eprintln!("{label}原流到 {late:?}");
    let waiting = watch.shared.lock().watcher.waiting_for_rename();
    drop(watch);
    let doc = std::fs::read(root.join(doc))?;
    let index = std::fs::read(root.join("index"))?;
    std::fs::remove_dir_all(root)?;
    assert_eq!([doc.as_slice(), index.as_slice()], expected);
    assert_eq!(got, want);
    assert!(late.is_empty() && !waiting);
    Ok(())
}

/// Window/watch_between。先建两件再覆盖，不能把第二件的新增插到第一件改名后面。
#[test]
fn both_drafts_created_before_either_save() -> std::io::Result<()> {
    prewritten("index")?;
    prewritten("doc")
}

fn prewritten(to: &str) -> std::io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-two-drafts-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    for name in ["doc", "index"] {
        std::fs::write(root.join(name), b"old")?;
    }
    let watch = with_delayed_stream(&root)?;
    for name in ["tmp", "x.tmp"] {
        std::fs::write(root.join(name), b"new")?;
    }
    assert_eq!(save_as(&root, "tmp", "doc", false, true), Ok(()));
    assert_eq!(save_as(&root, "x.tmp", to, true, true), Ok(()));
    assert!(watch.shared.lock().saved.is_empty());
    watch.shared.lock().dirty = Instant::now().checked_sub(Duration::from_secs(1));
    watch.shared.tidy();
    assert!(rest_now(&watch).is_empty());
    drop(watch);
    std::fs::remove_dir_all(root)
}

/// WD/save_over、Window/watch_between。沙盒外扣住真实系统事件，放行后只应收到新名字。
#[test]
#[ignore = "沙盒外用真 FSEvents 复验"]
fn several_documents_with_system_events() -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let folder = Folder::new("multi-save");
    folder.write("doc");
    folder.write("index");
    let here = folder.0.metadata()?;
    let watch = Watch::start(folder.0.clone(), (here.dev(), here.ino()), base_nt::notify::FILE_NAME, false, 4096)
        .ok_or(std::io::ErrorKind::Unsupported)?;
    assert!(watch._changes.is_some() && wait_for(|| watch.shared.lock().cut.is_some()));
    let slow = streams::slow::begin_now();
    for (from, to) in [("tmp", "doc"), ("x.tmp", "index")] {
        folder.write(from);
        assert_eq!(save_as(&folder.0, from, to, true, true), Ok(()));
    }
    assert!(wait_for(|| streams::slow::has(&folder.at("index"), RENAMED)));
    assert_eq!(
        until(&watch, &[""; 8]),
        ["1:tmp", "2:doc", "4:tmp", "5:doc", "1:x.tmp", "2:index", "4:x.tmp", "5:index"]
    );
    drop(slow);
    folder.write("next");
    assert_eq!(until(&watch, &["1"]), ["1:next"]);
    assert!(rest(&watch).is_empty());
    Ok(())
}

/// Window/watch_create、watch_between。走底座的独占新建，写入后关掉，另开句柄改名。
fn prepare(root: &Path, name: &str, byte: u8) -> Result<(), Status> {
    use base_nt::file::Storage;
    let how = base_nt::file::open_options(0x0012_0116, 7, 0x20)?;
    let made = crate::files::make((root, false), name, false, how, false, 0)?;
    made.storage().write_at((&raw const byte) as u64, 1, 0)
}

/// WD/save_over、Window/watch_between。正文、索引先写后存，改名次序与建稿次序相反。
/// 再给正文连存两稿。临时名重用，前一轮的原流一直没到。
#[test]
fn prepared_drafts_before_the_stream() -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-prepared-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    for name in ["doc", "index"] {
        std::fs::write(root.join(name), b"old")?;
    }
    let watch = with_delayed_stream(&root)?;
    let mut news = Vec::new();
    let mut got = Vec::new();
    let mut want = Vec::new();
    for (first, second, target) in [("乙.tmp", "甲.tmp", "index"), ("甲.tmp", "丙.tmp", "doc")] {
        let start = Instant::now();
        for name in [first, second] {
            assert_eq!(prepare(&root, name, want.len() as u8), Ok(()));
            want.push(format!("1:{name}"));
        }
        for (from, to, beside) in [(second, "doc", true), (first, target, false)] {
            let old = root.join(to).metadata()?.ino();
            let id = root.join(from).metadata()?.ino();
            let seq = news.len() as u64 + 10;
            assert_eq!(save_as(&root, from, to, beside, true), Ok(()));
            news.extend([
                Said::Name(from.into(), CREATED | RENAMED, seq, Some(id)),
                Said::Name(to.into(), REMOVED, seq + 1, Some(old)),
                Said::Name(to.into(), RENAMED, seq + 2, Some(id)),
            ]);
            want.extend([format!("2:{to}"), format!("4:{from}"), format!("5:{to}")]);
        }
        while start.elapsed() < Duration::from_millis(1500) && !watch.shared.lock().watcher.is_ready() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let early = rest_now(&watch);
        eprintln!("预建 {target} {} 毫秒 {early:?}", start.elapsed().as_millis());
        got.extend(early);
    }
    watch.shared.heard(0, news);
    let late = rest_now(&watch);
    eprintln!("预建原流到 {late:?}");
    let waiting = watch.shared.lock().watcher.waiting_for_rename();
    drop(watch);
    assert_eq!(std::fs::read(root.join("doc"))?, [8]);
    assert_eq!(std::fs::read(root.join("index"))?, [0]);
    std::fs::remove_dir_all(root)?;
    assert_eq!(got, want);
    assert!(late.is_empty() && !waiting);
    Ok(())
}

/// Window/watch_create。量有单层监看时同目录新建、写一字节、关闭的开销。
#[test]
#[ignore = "单独计时"]
fn draft_creation_cost() -> std::io::Result<()> {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-create-cost-{}", std::process::id()));
    let mut times = Vec::new();
    for round in 0..6 {
        std::fs::create_dir(&root)?;
        let watch = with_delayed_stream(&root)?;
        let start = Instant::now();
        for i in 0..64 {
            assert_eq!(prepare(&root, &format!("{i}.tmp"), i), Ok(()));
        }
        if round != 0 {
            times.push(start.elapsed().as_nanos() / 64);
        }
        drop(watch);
        std::fs::remove_dir_all(&root)?;
    }
    eprintln!("预建每份纳秒 {times:?}");
    Ok(())
}

/// Window/watch_create、watch_between。只听到首份建成，不能把其余两份的次序也丢掉。
#[test]
fn prepared_after_one_creation_arrives() -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let root = std::env::temp_dir().canonicalize()?.join(format!("keainie-first-draft-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    std::fs::write(root.join("doc"), b"old")?;
    let watch = with_delayed_stream(&root)?;
    for name in ["a", "b", "c"] {
        assert_eq!(prepare(&root, name, 1), Ok(()));
    }
    watch.shared.heard(0, vec![Said::Name("a".into(), CREATED, 10, Some(root.join("a").metadata()?.ino()))]);
    assert_eq!(rest_now(&watch), ["1:a"]);
    for name in ["c", "a", "b"] {
        assert_eq!(save_over(&root, name, false, true), Ok(()));
    }
    watch.shared.lock().dirty = Instant::now().checked_sub(Duration::from_secs(1));
    watch.shared.tidy();
    let got = rest_now(&watch);
    drop(watch);
    std::fs::remove_dir_all(root)?;
    assert_eq!(got, ["1:b", "1:c", "2:doc", "4:c", "5:doc", "2:doc", "4:a", "5:doc", "2:doc", "4:b", "5:doc"]);
    Ok(())
}

/// Window/watch_between、watch_replace。沙盒外验证先建两份、反序改名，原流恢复后只报新文件。
#[test]
#[ignore = "沙盒外用真 FSEvents 复验"]
fn prepared_with_system_events() -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let folder = Folder::new("prepared-save");
    folder.write("doc");
    let here = folder.0.metadata()?;
    let watch = Watch::start(folder.0.clone(), (here.dev(), here.ino()), base_nt::notify::FILE_NAME, false, 4096)
        .ok_or(std::io::ErrorKind::Unsupported)?;
    assert!(watch._changes.is_some() && wait_for(|| watch.shared.lock().cut.is_some()));
    let slow = streams::slow::begin_now();
    for name in ["a", "b"] {
        assert_eq!(prepare(&folder.0, name, 1), Ok(()));
    }
    for name in ["b", "a"] {
        assert_eq!(save_over(&folder.0, name, true, true), Ok(()));
    }
    assert!(wait_for(|| streams::slow::has(&folder.at("doc"), RENAMED)));
    assert_eq!(until(&watch, &[""; 8]), ["1:a", "1:b", "2:doc", "4:b", "5:doc", "2:doc", "4:a", "5:doc"]);
    drop(slow);
    folder.write("next");
    assert_eq!(until(&watch, &["1"]), ["1:next"]);
    assert!(rest(&watch).is_empty());
    Ok(())
}
