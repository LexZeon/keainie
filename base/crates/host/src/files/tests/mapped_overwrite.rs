// SPDX-License-Identifier: LGPL-2.1-or-later
//! 还映射着的文件不能盖写（mapresize.c 的 1_1 到 3_5）：清空了，映射着的那一头数据就没了，再碰会崩。
use super::*;
use crate::pages::MacSource;
use base_nt::file::{Open, Want};
use base_nt::section::Source;
use std::fs;

#[test]
fn a_mapped_file_is_not_emptied() -> io::Result<()> {
    let root = empty_folder("mapped-overwrite");
    let (doc, other) = (root.join("doc"), root.join("other"));
    fs::write(&doc, "original")?;
    fs::hard_link(&doc, &other)?;
    let how = Open { access: FILE_WRITE_DATA, keeps_position: true, want: Want::File, share: 7, mode: 0x20 };
    // 盖写从另一个硬链接进来，也是同一个文件
    let overwrite = || {
        let found = Found::at(other.clone(), true, true)?;
        Ok::<_, io::Error>(open_existing_with(&found, how, true, false, Some(PLAIN), None).map(|file| file.is_some()))
    };
    let file = wrap(fs::File::options().read(true).write(true).open(&doc)?.into(), true)?;
    let source = MacSource::file(file.storage()).unwrap();
    assert_eq!(overwrite()?, Err(Status::USER_MAPPED_FILE));
    assert_eq!(fs::read(&doc)?, b"original");
    drop(source);
    // 别的进程映射着的一样
    let process = another_process().ok_or_else(|| io::Error::other("没有共享表"))?;
    let id = file.storage().id().unwrap();
    assert!(process.record_add(id, crate::shared::Kind::Section));
    assert_eq!(overwrite()?, Err(Status::USER_MAPPED_FILE));
    assert_eq!(fs::read(&doc)?, b"original");
    process.record_remove(id, crate::shared::Kind::Section);
    assert_eq!(overwrite()?, Ok(true));
    assert!(fs::read(&doc)?.is_empty());
    fs::remove_dir_all(root)
}
