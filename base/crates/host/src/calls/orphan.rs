// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 NtCreateFile/create_again、full_open_missing、open_if_keeps、
//! overwrite_if_existing、supersede 和 NtWriteFile/current_position。
//! NtOpenFile/missing_leaves，RC/opened_while_deleted、opened_while_replaced 共享读写。
//! 让 Mac 在查完共享时删掉或覆盖文件，重找后按那时的名字决定做什么。
use super::objects::tests::{Alone, TestHost};
use super::{Arguments, Calls};
use base_nt::Status;
use std::{fs, io};

#[test]
fn retry_uses_the_current_name() -> io::Result<()> {
    let root = crate::temp_dir().join(format!("keainie-retry-{}", std::process::id()));
    fs::create_dir(&root)?;
    let doc = root.join("doc");
    let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
    calls.drives.set(b'D', root.clone());
    let text: Vec<u16> = r"\??\D:\doc".encode_utf16().collect();
    let bytes = 2 * text.len() as u64;
    let string = [bytes | bytes << 16, text.as_ptr() as u64];
    let attributes = [48, 0, string.as_ptr() as u64, 0x40, 0, 0];
    // 第一次是建新文件，或只开已有文件。重试才遇到另一份，或发现已经没有。
    for (existed, disposition, missing, replaced) in [
        (false, Some(2), Ok(2), Err(Status::OBJECT_NAME_COLLISION)),
        (false, Some(3), Ok(2), Ok(1)),
        (false, Some(5), Ok(2), Ok(3)),
        (false, Some(0), Ok(2), Ok(0)),
        (true, Some(1), Err(Status::OBJECT_NAME_NOT_FOUND), Ok(1)),
        (true, Some(3), Ok(2), Ok(1)),
        (true, None, Err(Status::OBJECT_NAME_NOT_FOUND), Ok(1)),
    ] {
        for (replace, expected) in [(false, missing), (true, replaced)] {
            if existed {
                fs::write(&doc, "initial")?;
            }
            let (mut handle, mut iosb) = (u64::MAX, [u64::MAX; 2]);
            crate::files::remove_during_open(doc.clone(), replace);
            let out = &raw mut handle as u64;
            let name = attributes.as_ptr() as u64;
            let block = iosb.as_mut_ptr() as u64;
            let status = match disposition {
                Some(how) => calls
                    .create_file_secured(&Arguments::over(&[out, 0x12019f, name, block, 0, 0x80, 0, how, 0x60, 0, 0])),
                None => calls.open_file(&Arguments::over(&[out, 0x12019f, name, block, 3, 0x60])),
            };
            eprintln!("已有={existed} 处置={disposition:?} 换稿={replace} 答 {:08X} info={}", status.0, iosb[1]);
            match expected {
                Err(error) => {
                    assert_eq!(status, error);
                    assert_eq!((handle, iosb), (u64::MAX, [u64::MAX; 2]));
                    if replace {
                        assert_eq!(fs::read(&doc)?, b"other");
                    } else {
                        assert!(!doc.try_exists()?);
                    }
                }
                Ok(info) => {
                    assert_eq!((status, iosb), (Status::SUCCESS, [0, info]));
                    assert_eq!(fs::read_to_string(&doc)?, if info == 1 { "other" } else { "" });
                    let write = [handle, 0, 0, 0, iosb.as_mut_ptr() as u64, b"OK".as_ptr() as u64, 2, 0, 0];
                    assert_eq!(calls.write_file(&Arguments::over(&write)), Status::SUCCESS);
                    assert_eq!(iosb, [0, 2]);
                    assert_eq!(calls.close(&Arguments::over(&[handle])), Status::SUCCESS);
                    assert_eq!(fs::read_to_string(&doc)?, if info == 1 { "OKher" } else { "OK" });
                }
            }
            if doc.try_exists()? {
                fs::remove_file(&doc)?;
            }
        }
    }
    fs::remove_dir(root)
}
