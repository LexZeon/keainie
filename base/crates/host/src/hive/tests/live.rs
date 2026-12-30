// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 1 条和 regshare.c 的 child_writes、hears_same_value、hears_unvalue。
//! 账本打开后按 Apple rename(2)、link(2)、symlink(2) 换件。记不上的不能改本地，复原后还能重试。

use super::*;
use std::fs;

#[test]
fn replaced_while_open() -> io::Result<()> {
    let folder = Folder::new("live-replaced");
    let (a, b) = (process(&folder), process(&folder));
    let key = make(&a, r"\Vendor", 0).0;
    let name = wide("model");
    let write = |data: &[u8]| a.set_value(&key, &name, 3, data);
    write(b"old").unwrap();
    let peer = b.open(None, &path(r"\Vendor"), 0).unwrap();
    let watch = OpenKey::new(key.clone(), 0);
    let event = Arc::new(base_nt::Event::new(true, false));
    watch.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone()).unwrap();

    // 新账连内容也一样，单凭长度、账尾或首页都认不出。旧账仍有一个名字。
    let file = folder.ledger();
    let saved = folder.0.join("saved");
    let original = fs::read(&file)?;
    fs::rename(&file, &saved)?;
    fs::write(&file, &original)?;
    assert_eq!(write(b"new"), Err(Status::REGISTRY_IO_FAILED));
    assert!(!event.is_set());
    b.fresh();
    assert_eq!(key.value(&name).unwrap().1, b"old");
    assert_eq!(peer.value(&name).unwrap().1, b"old");
    assert!(fs::read(&file)? == original && fs::read(&saved)? == original);
    fs::rename(&file, folder.0.join("other"))?;
    fs::rename(saved, file)?;
    write(b"new").unwrap();
    assert!(event.is_set());
    b.fresh();
    assert_eq!(peer.value(&name).unwrap().1, b"new");
    drop((a, b));
    assert_eq!(value(&process(&folder), r"\Vendor", "model").unwrap(), b"new");
    Ok(())
}

#[test]
fn added_alias_before_growth() -> io::Result<()> {
    let folder = Folder::new("live-linked");
    let a = process(&folder);
    let key = make(&a, r"\Vendor", 0).0;
    let alias = folder.0.join("alias");
    let file = folder.ledger();
    let before = fs::read(&file)?;
    fs::hard_link(&file, &alias)?;
    let data = vec![7; STEP as usize + 1];
    let write = || a.set_value(&key, &wide("large"), 3, &data);
    let result = write();
    assert_eq!((result, fs::metadata(&alias)?.len()), (Err(Status::REGISTRY_IO_FAILED), before.len() as u64));
    assert!(fs::read(&alias)? == before);
    fs::remove_file(alias)?;
    write().unwrap();
    drop(a);
    assert!(value(&process(&folder), r"\Vendor", "large").unwrap() == data);
    Ok(())
}

#[test]
fn missing_name_or_symlink_to_original() -> io::Result<()> {
    let folder = Folder::new("live-symlink");
    let a = process(&folder);
    let key = make(&a, r"\Vendor", 0).0;
    set(&a, r"\Vendor", "model", b"old");
    let delete = || a.delete_value(&key, &wide("model"));
    let file = folder.ledger();
    let saved = folder.0.join("saved");
    fs::rename(&file, &saved)?;
    assert_eq!(delete(), Err(Status::REGISTRY_IO_FAILED));
    std::os::unix::fs::symlink(&saved, &file)?;
    assert_eq!(delete(), Err(Status::REGISTRY_IO_FAILED));
    assert_eq!(key.value(&wide("model")).unwrap().1, b"old");
    fs::rename(saved, file)?;
    delete().unwrap();
    drop(a);
    assert_eq!(value(&process(&folder), r"\Vendor", "model"), Err(Status::OBJECT_NAME_NOT_FOUND));
    Ok(())
}

#[test]
fn flush_after_move() -> io::Result<()> {
    let folder = Folder::new("live-flush");
    let a = process(&folder);
    make(&a, r"\Vendor", 0);
    let saved = folder.0.join("saved");
    fs::rename(folder.ledger(), &saved)?;
    assert!(!a.flush());
    fs::rename(saved, folder.ledger())?;
    assert!(a.flush());
    Ok(())
}

#[test]
#[ignore = "手动量开账以后改值的时间"]
fn cost_of_writing() {
    let folder = Folder::new("live-cost");
    let a = process(&folder);
    let key = make(&a, r"\Vendor", 0).0;
    let name = wide("model");
    let start = Instant::now();
    for i in 0..10000u32 {
        a.set_value(&key, &name, 3, &i.to_le_bytes()).unwrap();
    }
    println!("改值 {} 纳秒每次", start.elapsed().as_nanos() / 10000);
    drop(a);
    assert_eq!(value(&process(&folder), r"\Vendor", "model").unwrap(), 9999u32.to_le_bytes());
}

/// ADR 0318 第 4 条：共享压短和改值都要追加。另一份进来时，就算压不成也不能写到别名下。
#[test]
fn alias_before_shared_tree() -> io::Result<()> {
    let folder = Folder::new("live-tree");
    let a = process(&folder);
    make(&a, r"\Vendor", 0);
    set(&a, r"\Vendor", "large", &vec![9; LONG as usize]);
    let log = book(&folder);
    let before = fs::read(folder.ledger())?;
    let alias = folder.0.join("alias");
    fs::hard_link(folder.ledger(), &alias)?;
    assert!(log.shorten(&plain).is_err());
    assert!(fs::read(&alias)? == before);
    fs::remove_file(alias)?;
    log.shorten(&plain)?;
    assert_eq!(log.tree()?.map(|tree| tree.end), Some(log.end()));
    assert_eq!(value(&process(&folder), r"\Vendor", "large").unwrap().len(), LONG as usize);
    Ok(())
}
