// SPDX-License-Identifier: LGPL-2.1-or-later
use super::*;

/// 真 Windows dispose2_cancel、xgone/unmarked_there：另一边可以取消，关完名字还在。
/// 这里让另一边按看到的账取消，再把内容换成新稿。它看不到的删除，不能等它关完再执行。
fn check(open_full: bool, request: Option<Dispose>) -> std::io::Result<()> {
    let there = another_process().ok_or_else(|| std::io::Error::other("没有共享表"))?;
    let root = empty_folder(&format!("full-delete-{open_full}-{}", request.is_some()));
    let path = root.join("doc");
    std::fs::write(&path, "原稿")?;
    let name = name_of(&path);
    let other = there.opens_put(name.id, name.name).ok_or_else(|| std::io::Error::other("另一边没登记上"))?;
    let room = crate::shared::ROOM_LEFT.get();
    let file = opened(&path);
    let leaving = if request.is_none() { Some(opened_to_go(std::fs::File::open(&path)?.into(), &path)) } else { None };
    if open_full {
        open_files().unlist_for_test(name.id, file.storage().link);
        crate::shared::ROOM_LEFT.set(0);
    }
    crate::shared::GOINGS_FULL.set(!open_full);
    let result = if let Some(how) = request {
        Some(file.storage().dispose(how))
    } else {
        drop(leaving);
        None
    };
    crate::shared::GOINGS_FULL.set(false);
    crate::shared::ROOM_LEFT.set(room);
    let pending = file.storage().doom();
    let notes = there.going_of(name.id);
    for note in &notes {
        there.going_drop(note);
    }
    std::fs::write(&path, "新稿")?;
    there.opens_take(other);
    drop(file);
    let left = std::fs::read_to_string(&path).ok();
    std::fs::remove_dir_all(root)?;
    assert_eq!(left.as_deref(), Some("新稿"), "设删除 {result:?}，本地 {pending:?}，另一边 {} 条", notes.len());
    assert!(notes.is_empty());
    assert_eq!(pending, (false, 0));
    assert_eq!(result, request.map(|_| Err(Status::INSUFFICIENT_RESOURCES)));
    Ok(())
}

#[test]
fn rejects_disposition() -> std::io::Result<()> {
    check(false, Some(DELETE))?;
    check(false, Some(Dispose { posix: true, ..DELETE }))
}

#[test]
fn rejects_disposition_without_a_reserved_open() -> std::io::Result<()> {
    check(true, Some(DELETE))?;
    check(true, Some(Dispose { posix: true, ..DELETE }))
}

#[test]
fn on_early_close() -> std::io::Result<()> {
    check(false, None)?;
    check(true, None)
}

/// 真 Windows dispose2_cancel_reset：取消后可以再设。底座单独验资源耗尽后的重试。
/// 独占新家，免得占走其他测试的格子。另一份映射登记 512 个真文件，不用同时持有 512 个 fd。
#[test]
#[ignore = "会填满整个家的待删表，单独在空的临时家跑，见 docs/research/full-delete.md"]
fn retry_after_freeing_one_of_512_names() -> std::io::Result<()> {
    let home =
        crate::base_folder_from(|key| std::env::var_os(key)).ok_or_else(|| std::io::Error::other("没有测试家"))?;
    assert!(home.starts_with(std::env::temp_dir()) && !home.exists(), "只在新的临时家跑");
    let there = another_process().ok_or_else(|| std::io::Error::other("没有共享表"))?;
    let root = empty_folder("all-pending");
    let mut held = Vec::new();
    for i in 0..512 {
        let path = root.join(i.to_string());
        std::fs::write(&path, "旧稿")?;
        let name = name_of(&path);
        let open = there.opens_put(name.id, name.name).ok_or_else(|| std::io::Error::other("打开名已满"))?;
        assert!(there.going_put(&name));
        held.push((name, open));
    }
    let path = root.join("next");
    std::fs::write(&path, "新稿")?;
    let file = opened(&path);
    let id = name_of(&path).id;
    assert_eq!(file.storage().dispose(DELETE), Err(Status::INSUFFICIENT_RESOURCES));
    assert_eq!(file.storage().doom(), (false, 0));
    assert!(there.going_of(id).is_empty());
    let (first, _) = &held[0];
    let old = opened(&first.path);
    assert_eq!(old.storage().doom(), (true, 1));
    assert_eq!(old.storage().dispose(DELETE), Ok(()));
    assert_eq!(old.storage().dispose(Dispose { delete: false, ..DELETE }), Ok(()));
    drop(old);
    assert!(there.going_of(first.id).is_empty());
    assert_eq!(file.storage().dispose(DELETE), Ok(()));
    assert_eq!(there.going_of(id).len(), 1);
    there.going_drop(&name_of(&path));
    drop(file);
    assert_eq!(std::fs::read_to_string(&path)?, "新稿");
    for (i, (name, open)) in held.into_iter().enumerate() {
        assert_eq!(there.going_of(name.id).len(), usize::from(i != 0));
        assert_eq!(std::fs::read_to_string(&name.path)?, "旧稿");
        there.going_drop(&name);
        there.opens_take(open);
    }
    assert!(!there.going_any());
    std::fs::remove_dir_all(root)
}
