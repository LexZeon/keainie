// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 进程的标准输入、输出、错误交给 Windows 程序时的样子。
#![cfg(target_os = "macos")]

use base_host::files::standard;
use base_nt::file::Storage;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::PathBuf;

#[test]
fn access_follows_how_the_shell_opened_it() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("standard-access.txt");
    let access = |fd: BorrowedFd| standard(fd).unwrap().map(|(_, access)| access);
    // FILE_READ_DATA 1、FILE_WRITE_DATA 2、FILE_APPEND_DATA 4（文档「File Access Rights Constants」）
    assert_eq!(access(File::create(&path).unwrap().as_fd()), Some(6));
    assert_eq!(access(File::open(&path).unwrap().as_fd()), Some(1));
    assert_eq!(access(OpenOptions::new().read(true).write(true).open(&path).unwrap().as_fd()), Some(7));
    let (reader, writer) = std::io::pipe().unwrap();
    assert_eq!((access(reader.as_fd()), access(writer.as_fd())), (Some(1), Some(2)));
    // 启动时就关着的（`程序 >&-`）。安全：只是去问这个号码开没开着
    assert_eq!(access(unsafe { BorrowedFd::borrow_raw(987_654) }), None);
}

#[test]
fn output_and_error_in_one_file_do_not_overwrite_each_other() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("standard-shared.txt");
    let mut file = File::create(&path).unwrap();
    file.write_all(b"shell ").unwrap();
    let (output, _) = standard(file.as_fd()).unwrap().unwrap();
    let (error, _) = standard(file.as_fd()).unwrap().unwrap();
    for (to, text) in [(&output, "out "), (&error, "error "), (&output, "out")] {
        to.storage().write_here(text.as_ptr() as u64, text.len() as u32).unwrap();
    }
    drop((output, error));
    file.write_all(b" shell").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "shell out error out shell");
}
