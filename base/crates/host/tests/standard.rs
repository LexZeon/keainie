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
    // 和 CreateFile 要 GENERIC_READ、GENERIC_WRITE 拿到的一样（文档「File Security and Access Rights」的 FILE_GENERIC_READ、
    // FILE_GENERIC_WRITE），写端多一样读属性，管道的读端多一样改属性（真机的 twenty/stdaccess.c）；管道没有追加那一位（4）
    let (read, write) = (0x12_0089, 0x12_0196);
    assert_eq!(access(File::create(&path).unwrap().as_fd()), Some(write));
    assert_eq!(access(File::open(&path).unwrap().as_fd()), Some(read));
    assert_eq!(access(OpenOptions::new().read(true).write(true).open(&path).unwrap().as_fd()), Some(read | write));
    let (reader, writer) = std::io::pipe().unwrap();
    assert_eq!((access(reader.as_fd()), access(writer.as_fd())), (Some(read | 0x100), Some(write & !4)));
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

/// 接着 Mac 的管道时（`甲 | 程序`）：PeekNamedPipe 只问有多少的答得出，对面关了也看得到；要看内容的 Mac 给不了
#[test]
fn a_mac_pipe_tells_how_much_is_waiting() {
    let (reader, mut writer) = std::io::pipe().unwrap();
    let (input, _) = standard(reader.as_fd()).unwrap().unwrap();
    let see = || input.storage().peek(0, 0).map(|seen| (seen.available, seen.other_end_closed));
    assert_eq!(see(), Ok((0, false)));
    writer.write_all(b"hello").unwrap();
    assert_eq!(see(), Ok((5, false)));
    assert_eq!(input.storage().standard().unwrap().end_of_file, 5);
    let mut into = [0u8; 8];
    assert!(input.storage().peek(into.as_mut_ptr() as u64, 8).is_err());
    let got = input.storage().read_here(into.as_mut_ptr() as u64, 8);
    assert_eq!((got, &into[..5]), (Ok(5), &b"hello"[..]));
    drop(writer);
    assert_eq!(see(), Ok((0, true)));
    // 普通文件不是管道
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("standard-peek.txt");
    let (file, _) = standard(File::create(&path).unwrap().as_fd()).unwrap().unwrap();
    assert!(file.storage().peek(0, 0).is_err());
}
