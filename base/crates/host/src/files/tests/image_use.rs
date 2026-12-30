// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真机 deleting.c、微软 DeleteFileW 和 ADR 0244。两份打开靠各自的槽锁判断对方还在不在。
use super::*;
use crate::pages::MacSource;
use crate::shared::Kind::{Image, Section};
use base_nt::section::Source;

const DELETE_NOW: Dispose = Dispose { delete: true, posix: true, ignore_read_only: false };

/// 真机的映像只有 section 也删不了。模拟摆完映像、放掉原文件映射，只剩两份映像占用。
#[test]
fn published_until_last_image() -> io::Result<()> {
    let root = empty_folder("image-publish");
    let path = root.join("original");
    std::fs::write(&path, b"original")?;
    let file = opened(&path);
    let id = file.storage().id().unwrap();
    let other = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    let source = MacSource::file(file.storage()).unwrap();
    let first = source.hold_image().unwrap().unwrap();
    let second = source.hold_image().unwrap().unwrap();
    assert!(other.others_have(id, Section));
    drop(source);
    drop(file);
    assert!(!other.others_have(id, Section));
    assert!(other.others_have(id, Image));
    drop(first);
    assert!(other.others_have(id, Image));
    drop(second);
    assert!(!other.others_have(id, Image));
    std::fs::remove_dir_all(root)
}

/// DeleteFileW：除了持有者自己，另一份打开也必须查映像。第一次失败不能留下删除标记。
#[test]
fn other_image_blocks_deletion() -> io::Result<()> {
    let root = empty_folder("image-elsewhere");
    let path = root.join("original");
    std::fs::write(&path, b"original")?;
    let file = opened(&path);
    let id = file.storage().id().unwrap();
    let other = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    assert!(other.record_add(id, Image));
    assert_eq!(file.storage().dispose(DELETE_NOW), Err(Status::CANNOT_DELETE));
    assert!(!file.storage().standard().unwrap().delete_pending);
    assert_eq!(std::fs::read(&path)?, b"original");
    other.record_remove(id, Image);
    file.storage().dispose(DELETE_NOW).unwrap();
    drop(file);
    assert!(!path.exists());
    std::fs::remove_dir_all(root)
}

/// imagewrite.c 的 1、5、6：别的进程装着的映像，要写内容、要清空的答共享合不来，带关掉时删的答 C0000121，
/// 改名盖过去答 C0000022，装以前就开着的句柄截不短；只追加、只要 DELETE 的照开。放掉以后都行。
#[test]
fn loaded_image_is_not_written_over() -> io::Result<()> {
    use base_nt::file::{Open, Want, DELETE as TO_DELETE};
    let root = empty_folder("image-write");
    let path = root.join("original");
    std::fs::write(&path, b"original")?;
    std::fs::write(root.join("next"), b"next")?;
    let before = opened(&path);
    let id = before.storage().id().unwrap();
    let other = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    let open = |access: u32, empty: bool, remove: bool| {
        let found = Found::at(path.clone(), true, true).unwrap();
        let how = Open { access, keeps_position: true, want: Want::File, share: 7, mode: 0x20 };
        open_existing(&found, how, empty, remove).map(|file| assert!(file.is_some()))
    };
    assert!(other.record_add(id, Image));
    assert_eq!(open(FILE_WRITE_DATA, false, false), Err(Status::SHARING_VIOLATION));
    assert_eq!(open(FILE_READ_DATA, true, false), Err(Status::SHARING_VIOLATION));
    assert_eq!(open(TO_DELETE, false, true), Err(Status::CANNOT_DELETE));
    for access in [FILE_APPEND_DATA, TO_DELETE, FILE_READ_DATA | FILE_EXECUTE] {
        assert_eq!(open(access, false, false), Ok(()), "{access:x}");
    }
    assert_eq!(before.storage().set_end(3), Err(Status::USER_MAPPED_FILE));
    drop(before);
    let next = opened(&root.join("next"));
    assert_eq!(rename_to(&next, &path, true), Err(Status::ACCESS_DENIED));
    assert_eq!(std::fs::read(&path)?, b"original");
    other.record_remove(id, Image);
    assert_eq!(open(FILE_WRITE_DATA, false, false), Ok(()));
    rename_to(&next, &path, true).unwrap();
    assert_eq!(std::fs::read(&path)?, b"next");
    drop(next);
    std::fs::remove_dir_all(root)
}

#[test]
#[ignore = "单独量首次登记到撤销和重复登记，见研究记录"]
fn image_record_cost() -> io::Result<()> {
    let root = empty_folder("image-time");
    let path = root.join("original");
    std::fs::write(&path, b"original")?;
    let file = opened(&path);
    let source = MacSource::file(file.storage()).unwrap();
    for repeated in [false, true] {
        let _held = repeated.then(|| source.hold_image().unwrap().unwrap());
        let mut times = [0; 9];
        for time in &mut times {
            let start = std::time::Instant::now();
            for _ in 0..512 {
                drop(std::hint::black_box(source.hold_image().unwrap().unwrap()));
            }
            *time = start.elapsed().as_nanos() / 512;
        }
        times.sort_unstable();
        println!("已有映像 {repeated}，每对 {} 纳秒", times[4]);
    }
    std::fs::remove_dir_all(root)
}

/// ADR 0244：一个槽的锁消失，只擦这个槽的位。新占槽者和同文件的数据映射都不能延长旧映像的寿命。
#[test]
fn vanished_holder_leaves_other_images_and_data_alone() -> io::Result<()> {
    let root = empty_folder("image-and-data");
    let path = root.join("original");
    std::fs::write(&path, b"original")?;
    let file = opened(&path);
    let id = file.storage().id().unwrap();
    let first = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    let second = first.another();
    let data = first.another();
    assert!(first.record_add(id, Image));
    assert!(second.record_add(id, Image));
    assert!(data.record_add(id, Section));
    drop(first);
    assert_eq!(file.storage().dispose(DELETE_NOW), Err(Status::CANNOT_DELETE));
    drop(second);
    assert_eq!(file.storage().dispose(Dispose { posix: false, ..DELETE_NOW }), Err(Status::CANNOT_DELETE));
    assert!(!IMAGES.contains(id));
    assert!(MAPPED.contains(id));
    file.storage().dispose(DELETE_NOW).unwrap();
    drop(file);
    assert!(!path.exists());
    std::fs::remove_dir_all(root)
}

/// 同名文件已经换了，旧映像的登记不能挡新文件。另一槽复用刚放开的槽，不能继承旧文件的占用。
#[test]
fn replacement_and_reused_slot() -> io::Result<()> {
    let root = empty_folder("image-name");
    let path = root.join("original");
    let moved = root.join("moved");
    std::fs::write(&path, b"old")?;
    let old_id = identity(&path)?.0;
    let old = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    assert!(old.record_add(old_id, Image));
    std::fs::rename(&path, &moved)?;
    std::fs::write(&path, b"new")?;
    let new = opened(&path);
    let new_id = new.storage().id().unwrap();
    assert_ne!(old_id, new_id);
    new.storage().dispose(DELETE_NOW).unwrap();
    drop(new);
    assert!(!path.exists());
    let file = opened(&moved);
    assert_eq!(file.storage().dispose(DELETE_NOW), Err(Status::CANNOT_DELETE));
    assert_eq!(std::fs::read(&moved)?, b"old");
    drop(old);
    let next = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    assert!(next.record_add(new_id, Image));
    file.storage().dispose(DELETE_NOW).unwrap();
    assert!(IMAGES.contains(new_id));
    drop(file);
    assert!(!moved.exists());
    std::fs::remove_dir_all(root)
}

/// ADR 0397：摆映像时原文件已有一项，恰好再放不下映像。失败重试不能漏登记。
#[test]
#[ignore = "填满整个家的文件记录，单独在空临时家跑"]
fn image_record_exhaustion() -> io::Result<()> {
    let home = crate::base_folder_from(|key| std::env::var_os(key)).ok_or_else(|| io::Error::other("没有测试家"))?;
    assert!(home.starts_with(std::env::temp_dir()) && !home.exists());
    let root = empty_folder("image-full");
    let path = root.join("original");
    std::fs::write(&path, b"original")?;
    let file = opened(&path);
    let id = file.storage().id().unwrap();
    let other = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    let ids = other.fill_records();
    other.record_remove(ids[0], Section);
    let source = MacSource::file(file.storage()).unwrap();
    for _ in 0..2 {
        assert_eq!(source.hold_image().err(), Some(Status::INSUFFICIENT_RESOURCES));
        assert!(!IMAGES.contains(id));
        assert!(other.others_have(id, Section));
    }
    other.record_remove(ids[1], Section);
    let held = source.hold_image().unwrap().unwrap();
    assert!(other.others_have(id, Image));
    drop(source);
    assert!(!other.others_have(id, Section));
    assert_eq!(file.storage().dispose(DELETE_NOW), Err(Status::CANNOT_DELETE));
    drop(held);
    assert!(!other.others_have(id, Image));
    assert_eq!(std::fs::read(&path)?, b"original");
    drop(file);
    std::fs::remove_dir_all(root)
}
