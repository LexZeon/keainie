// SPDX-License-Identifier: LGPL-2.1-or-later
//! q_section.h 的 file_grows、file_smaller 和 q_eof.h 的 eof_mapped_*。
//! 把两次建映射拆到查完大小这一步，固定两次扩容的先后，不去碰可能已经截掉的映射页。
use super::*;
use crate::pages::MacSource;
use base_nt::section::Source;
use std::os::unix::fs::FileExt;

fn pair(test: &str) -> io::Result<(File<MacFile>, File<MacFile>, std::fs::File)> {
    let root = empty_folder(test);
    let (a, b) = (root.join("a"), root.join("b"));
    let watch = std::fs::File::create_new(&a)?;
    watch.write_all_at(b"abcde", 0)?;
    std::fs::hard_link(&a, &b)?;
    let open = |name| wrap(std::fs::OpenOptions::new().read(true).write(true).open(name)?.into(), true);
    let (first, second) = (open(&a)?, open(&b)?);
    std::fs::remove_dir_all(root)?;
    assert!(first.storage().id().is_some());
    assert_eq!(first.storage().id(), second.storage().id());
    Ok((first, second, watch))
}

#[test]
fn smaller_request_after_a_larger_mapping() -> io::Result<()> {
    let (a, b, watch) = pair("smaller-section")?;
    let first = MacSource::file(a.storage()).unwrap();
    let second = MacSource::file(b.storage()).unwrap();
    assert_eq!((first.size(), second.size()), (Ok(5), Ok(5)));
    second.grow(65536).unwrap();
    watch.write_all_at(b"tail", 65532)?;
    first.grow(16384).unwrap();
    assert_eq!(watch.metadata()?.len(), 65536);
    let mut tail = [0; 4];
    watch.read_exact_at(&mut tail, 65532)?;
    assert_eq!(&tail, b"tail");
    drop(second);
    assert_eq!(b.storage().set_end(16384), Err(Status::USER_MAPPED_FILE));
    assert_eq!(b.storage().set_allocation(0), Err(Status::USER_MAPPED_FILE));
    drop(first);
    b.storage().set_allocation(0).unwrap();
    assert_eq!(watch.metadata()?.len(), 0);
    Ok(())
}

#[test]
fn smaller_request_after_an_explicit_extension() -> io::Result<()> {
    let (a, b, watch) = pair("larger-end")?;
    let first = MacSource::file(a.storage()).unwrap();
    assert_eq!(first.size(), Ok(5));
    b.storage().set_end(65536).unwrap();
    first.grow(9).unwrap();
    assert_eq!(first.size(), Ok(65536));
    first.grow(131072).unwrap();
    assert_eq!(watch.metadata()?.len(), 131072);
    let mut prefix = [0; 9];
    watch.read_exact_at(&mut prefix, 0)?;
    assert_eq!(&prefix, b"abcde\0\0\0\0");
    Ok(())
}

/// 调试版同机前后量，建、放一份映射源和交替改文件尾分开数。
#[test]
#[ignore = "单独计时"]
fn section_size_cost() -> io::Result<()> {
    let (a, _, _) = pair("section-cost")?;
    for _ in 0..7 {
        let start = std::time::Instant::now();
        for _ in 0..2000 {
            drop(MacSource::file(a.storage()).unwrap());
        }
        let map = start.elapsed();
        let start = std::time::Instant::now();
        for _ in 0..1000 {
            a.storage().set_end(8192).unwrap();
            a.storage().set_end(4096).unwrap();
        }
        println!("映射源和改尾每次纳秒 {} {}", map.as_nanos() / 2000, start.elapsed().as_nanos() / 2000);
    }
    Ok(())
}

/// q_eof.h 的 eof_section_no_view_shrink、eof_section_closed_shrink。
/// 同时起步，先截短则映射源看到短文件，先登记则另一头不能截。两头都报成功也不能沿用旧长度。
#[test]
fn mapping_and_shrink_agree() -> io::Result<()> {
    let (a, b, watch) = pair("section-shrink")?;
    let (start, ready) = std::sync::mpsc::sync_channel(0);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            while ready.recv().is_ok() {
                let source = MacSource::file(a.storage()).unwrap();
                if tx.send((source.size().unwrap(), source)).is_err() {
                    break;
                }
            }
        });
        for i in 0..64 {
            b.storage().set_end(65536).unwrap();
            start.send(()).unwrap();
            let result = if i % 2 == 0 { b.storage().set_end(0) } else { b.storage().set_allocation(0) };
            let (size, source) = rx.recv().unwrap();
            assert_eq!(size, watch.metadata().unwrap().len());
            assert!(matches!((result, size), (Ok(()), 0) | (Err(Status::USER_MAPPED_FILE), 65536)));
            drop(source);
        }
        drop(start);
    });
    b.storage().set_end(0).unwrap();
    Ok(())
}

/// ADR 0244：同一张共享表再开一次，从第二份上看映射和文件尾的限制。两份都在本进程。
#[test]
fn other_mapping_holds_the_end() -> io::Result<()> {
    let (a, b, watch) = pair("section-elsewhere")?;
    let other = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    let id = a.storage().id().unwrap();
    assert!(other.record_add(id, crate::shared::Kind::Section));
    assert_eq!(b.storage().set_end(0), Err(Status::USER_MAPPED_FILE));
    assert_eq!(a.storage().set_allocation(0), Err(Status::USER_MAPPED_FILE));
    b.storage().set_end(16384).unwrap();
    assert_eq!(watch.metadata()?.len(), 16384);
    other.record_remove(id, crate::shared::Kind::Section);
    a.storage().set_allocation(0).unwrap();
    assert_eq!(watch.metadata()?.len(), 0);
    Ok(())
}

/// q_write.h 的 current_position、past_end_fills_zero、end_of_file、append_only。
/// 模拟 grow 已经在锁内确认只有 5 字节，等另一名字开始写，再落下那次扩容。
/// 先写的尾巴不能被截掉，后写的追加应从新尾开始。
fn grow_during_write(test: &str, at: WriteAt) -> io::Result<()> {
    let (a, b, watch) = pair(test)?;
    let source = MacSource::file(a.storage()).unwrap();
    b.storage().set_position(20);
    let (ready, start) = std::sync::mpsc::sync_channel(0);
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let guard = crate::shared::lock_length(a.storage().id().unwrap())?;
        assert_eq!(source.size(), Ok(5));
        let writer = b.storage();
        scope.spawn(move || {
            ready.send(()).unwrap();
            let result = at.write(writer, b"abcdefghijklmnop");
            let _ = done.send(result);
        });
        start.recv().unwrap();
        let early = finished.recv_timeout(std::time::Duration::from_millis(30)).ok();
        watch.set_len(9)?;
        drop(guard);
        early.unwrap_or_else(|| finished.recv().unwrap()).unwrap();
        Ok::<_, io::Error>(())
    })?;
    let offset = match at {
        WriteAt::Append => 9,
        _ => 20,
    };
    assert_eq!(watch.metadata()?.len(), offset + 16);
    let mut content = [0; 16];
    watch.read_exact_at(&mut content, offset)?;
    assert_eq!(&content, b"abcdefghijklmnop");
    assert_eq!(b.storage().position(), if matches!(at, WriteAt::Offset) { 20 } else { offset + 16 });
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum WriteAt {
    Here,
    Offset,
    Append,
}

impl WriteAt {
    fn write(self, file: &MacFile, data: &[u8]) -> Result<(), Status> {
        let (addr, len) = (data.as_ptr() as u64, data.len() as u32);
        match self {
            Self::Here => file.write_here(addr, len),
            Self::Offset => file.write_at(addr, len, 20),
            Self::Append => file.append(addr, len),
        }
    }
}

#[test]
fn grow_during_current_write() -> io::Result<()> {
    grow_during_write("grow-current", WriteAt::Here)
}

#[test]
fn grow_during_positioned_write() -> io::Result<()> {
    grow_during_write("grow-offset", WriteAt::Offset)
}

#[test]
fn grow_during_append() -> io::Result<()> {
    grow_during_write("grow-append", WriteAt::Append)
}

#[test]
#[ignore = "单独计时"]
fn writing_cost() -> io::Result<()> {
    let (a, _, watch) = pair("writing-cost")?;
    let f = a.storage();
    let bytes = [1; 4096];
    for size in [64, bytes.len()] {
        for at in [WriteAt::Here, WriteAt::Offset, WriteAt::Append] {
            let mut times = [0; 7];
            for t in &mut times {
                watch.set_len(0)?;
                f.set_position(0);
                let start = std::time::Instant::now();
                for _ in 0..2000 {
                    at.write(f, &bytes[..size]).unwrap();
                }
                *t = start.elapsed().as_nanos() / 2000;
            }
            times.sort_unstable();
            println!("{size} 字节 {at:?} 每次纳秒 {} {times:?}", times[3]);
        }
    }
    Ok(())
}

/// 直接跑 grow。先追加，文件长 21；先扩容，追加从 9 起。定点写两种次序都到 36。
#[test]
fn racing_write_keeps_every_byte() -> io::Result<()> {
    let (a, b, watch) = pair("grow-race")?;
    let (tx, rx) = std::sync::mpsc::sync_channel(0);
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            while let Ok((at, byte)) = rx.recv() {
                let result = WriteAt::write(at, b.storage(), &[byte; 16]);
                if done.send(result).is_err() {
                    break;
                }
            }
        });
        for byte in 1..=96 {
            a.storage().set_end(5).unwrap();
            let source = MacSource::file(a.storage()).unwrap();
            let at = if byte % 2 == 0 { WriteAt::Append } else { WriteAt::Offset };
            tx.send((at, byte)).unwrap();
            source.grow(9).unwrap();
            finished.recv().unwrap().unwrap();
            let len = source.size().unwrap();
            assert!(matches!((at, len), (WriteAt::Append, 21 | 25) | (WriteAt::Offset, 36)));
            let mut tail = [0; 16];
            watch.read_exact_at(&mut tail, len - 16).unwrap();
            assert_eq!(tail, [byte; 16]);
        }
        drop(tx);
    });
    Ok(())
}

/// q_lock.h 的 write_other_handle_exclusive 和 write_other_handle_after_unlock。
/// 拒写后还可从同一打开继续追加，临时 O_APPEND 不能影响下一次从当前位置写。
#[test]
fn append_checks_the_tail_then_restores_flags() -> io::Result<()> {
    let (a, b, watch) = pair("append-lock")?;
    let (first, second) = (a.storage(), b.storage());
    let data = b"X".as_ptr() as u64;
    first.lock(5, 1, 0, true).unwrap();
    assert_eq!(second.append(data, 1), Err(Status::FILE_LOCK_CONFLICT));
    assert_eq!((watch.metadata()?.len(), second.position()), (5, 0));
    first.unlock(5, 1, 0).unwrap();
    second.append(data, 1).unwrap();
    assert_eq!(second.position(), 6);
    second.set_position(0);
    second.write_here(data, 1).unwrap();
    let mut bytes = [0; 6];
    watch.read_exact_at(&mut bytes, 0)?;
    assert_eq!((&bytes, watch.metadata()?.len()), (b"XbcdeX", 6));
    Ok(())
}

/// fcntl(2)：同一打开临时改的标志会影响副本。写失败也要还原，并放掉写锁。
#[test]
fn failed_append_leaves_no_flag_or_turn() -> io::Result<()> {
    let root = empty_folder("failed-append");
    let path = root.join("file");
    std::fs::write(&path, b"abcde")?;
    let file = std::fs::File::open(&path)?;
    let reader = wrap(file.try_clone()?.into(), true)?;
    let writer = wrap(std::fs::OpenOptions::new().append(true).open(&path)?.into(), true)?;
    std::fs::remove_dir_all(root)?;
    let data = b"X".as_ptr() as u64;
    assert!(reader.storage().append(data, 1).is_err());
    // 安全：副本仍开着，F_GETFL 不带指针。
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    assert!(flags >= 0 && flags & libc::O_APPEND == 0);
    writer.storage().write_here(data, 1).unwrap();
    writer.storage().append(data, 1).unwrap();
    let mut bytes = [0; 7];
    file.read_exact_at(&mut bytes, 0)?;
    assert_eq!(&bytes, b"abcdeXX");
    Ok(())
}

/// 真机 eof_section_no_view_shrink、alloc_mapped_shrink。底座另验表满时不能建出别人看不见的映射。
#[test]
#[ignore = "填满整个家的文件记录，单独在空临时家跑，见 docs/research/record-room.md"]
fn section_record_exhaustion() -> io::Result<()> {
    let home = crate::base_folder_from(|key| std::env::var_os(key)).ok_or_else(|| io::Error::other("没有测试家"))?;
    assert!(home.starts_with(std::env::temp_dir()) && !home.exists());
    let (a, b, watch) = pair("full-section")?;
    let id = a.storage().id().unwrap();
    let other = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    let ids = other.fill_records();
    let first = MacSource::file(a.storage());
    assert_eq!(
        (first.as_ref().err().copied(), other.others_have(id, crate::shared::Kind::Section)),
        (Some(Status::INSUFFICIENT_RESOURCES), false)
    );
    assert!(!MAPPED.local().contains_key(&id));
    other.record_remove(ids[0], crate::shared::Kind::Section);
    let hold = MacSource::file(a.storage()).unwrap();
    let second = MacSource::file(b.storage()).unwrap();
    assert!(other.others_have(id, crate::shared::Kind::Section));
    drop(hold);
    assert!(other.others_have(id, crate::shared::Kind::Section));
    assert_eq!(a.storage().set_allocation(0), Err(Status::USER_MAPPED_FILE));
    assert_eq!(watch.metadata()?.len(), 5);
    drop(second);
    assert!(!other.others_have(id, crate::shared::Kind::Section));
    b.storage().set_end(0).unwrap();
    assert_eq!(watch.metadata()?.len(), 0);
    Ok(())
}

/// 真机 share_read_then_overwrite、share_read_then_supersede 要保留原文。底座登记不全也不能清空。
#[test]
#[ignore = "填满整个家的文件记录，单独在空临时家跑，见 docs/research/record-room.md"]
fn overwrite_record_exhaustion() -> io::Result<()> {
    use base_nt::file::{Open, Want};
    let home = crate::base_folder_from(|key| std::env::var_os(key)).ok_or_else(|| io::Error::other("没有测试家"))?;
    assert!(home.starts_with(std::env::temp_dir()) && !home.exists());
    let (root, drives) = dispose_drive("full-overwrite");
    let path = root.join("doc");
    std::fs::write(&path, b"original")?;
    let id = identity(&path)?.0;
    let other = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    let ids = other.fill_records();
    let open = || {
        let found = find(&drives, &dos(r"C:\doc"))?;
        let how = Open { access: 2, keeps_position: true, want: Want::File, share: 0, mode: 0x20 };
        open_existing(&found, how, true, false)
    };
    for &free in &ids[..4] {
        let result = open();
        let left = std::fs::read(&path)?;
        assert_eq!((result.err(), left.as_slice()), (Some(Status::INSUFFICIENT_RESOURCES), b"original".as_slice()));
        assert!(!shares().contains_key(&id));
        assert!(!other.others_have(id, crate::shared::Kind::UsesWrite));
        other.record_remove(free, crate::shared::Kind::Section);
    }
    let writer = open().unwrap().unwrap();
    assert!(other.others_have(id, crate::shared::Kind::UsesWrite));
    assert!(other.others_have(id, crate::shared::Kind::DeniesDelete));
    assert_eq!(std::fs::metadata(&path)?.len(), 0);
    drop(writer);
    assert!(!other.others_have(id, crate::shared::Kind::UsesWrite));
    std::fs::remove_dir_all(root)
}

/// FILE_OPEN_REPARSE_POINT 清空链接本身（plain_drives_still_work_through_links）。
/// 旧链接有位置，新文件记不下时，链接和它指向的原件都得在。
#[test]
#[ignore = "填满整个家的文件记录，单独在空临时家跑，见 docs/research/record-room.md"]
fn link_record_exhaustion() -> io::Result<()> {
    use base_nt::file::{Open, Want};
    let home = crate::base_folder_from(|key| std::env::var_os(key)).ok_or_else(|| io::Error::other("没有测试家"))?;
    assert!(home.starts_with(std::env::temp_dir()) && !home.exists());
    let root = empty_folder("full-link");
    let drives = Drives::default();
    drives.set(b'D', root.clone());
    let path = root.join("link");
    let doc = root.join("doc");
    std::fs::write(&doc, b"original")?;
    std::os::unix::fs::symlink("doc", &path)?;
    let other = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    let ids = other.fill_records();
    let open = || {
        let found = find_itself(&drives, &dos(r"D:\link"))?;
        let how = Open { access: 2, keeps_position: true, want: Want::Either, share: 7, mode: 0x20 };
        open_existing(&found, how, true, false)
    };
    other.record_remove(ids[0], crate::shared::Kind::Section);
    assert_eq!(open().err(), Some(Status::INSUFFICIENT_RESOURCES));
    assert!(path.is_symlink());
    assert_eq!(root.read_dir()?.count(), 2);
    other.record_remove(ids[1], crate::shared::Kind::Section);
    let writer = open().unwrap().unwrap();
    assert!(!path.is_symlink());
    assert!(other.others_have(identity(&path)?.0, crate::shared::Kind::UsesWrite));
    assert_eq!(std::fs::read(&doc)?, b"original");
    drop(writer);
    std::fs::remove_dir_all(root)
}
