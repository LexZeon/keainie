// SPDX-License-Identifier: LGPL-2.1-or-later
//! 按句柄查文件号、stat、打开方式和卷的名字（ADR 0294，`tools/nt-answers/q_stat.h`）。真游戏乙在底座上停在这里：
//! GetFileInformationByHandle 先查第 68 类，再查卷的第 1 类，两样都没做，程序以为数据文件不存在。
//! 真 Windows（Server 2022、2025，64、32 位）：内部号、文件号、打开方式只准同步的句柄也能查，stat 要读属性的权限（C0000022）；
//! stat 的文件号、时间、分配量、文件尾和第 6、4、5 类一样，权限答 0x1F01FF；第 59 类的卷序列号低 32 位和卷的第 1 类一样、
//! 高 32 位不是 0，文件号高 8 个字节是 0；卷的第 1 类至少 24 个字节，第 5 类至少 16 个，名字放不下答 80000005。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::handles::Handle;
use base_nt::{Object, Status};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::Arc;
use waits::*;

const QUERY_FILE: u32 = 0x11;
const QUERY_VOLUME: u32 = 0x49;
const FILE_READ_ATTRIBUTES: u32 = 0x80;

/// 问一次：状态、IO_STATUS_BLOCK 的两项、放答案的 128 个字节（先填 0xa5）
fn ask(calls: &Arc<TestCalls>, number: u32, handle: Handle, class: u32, length: u32) -> (Status, [u64; 2], [u8; 128]) {
    let answer = calls.clone().by_number(
        [
            (QUERY_FILE, "NtQueryInformationFile".to_string()),
            (QUERY_VOLUME, "NtQueryVolumeInformationFile".to_string()),
        ]
        .into(),
    );
    let mut buffer = [0xa5u8; 128];
    let mut iosb = [0x5a5a_5a5a_5a5a_5a5au64; 2];
    let arguments =
        [handle as u64, &raw mut iosb as u64, buffer.as_mut_ptr() as u64, length.into(), class.into(), 0, 0, 0];
    // 安全：参数在这次调用里一直在
    let status = Status(answer(number, unsafe { Arguments::new(arguments.as_ptr()) }));
    (status, iosb, buffer)
}

fn u64_at(buffer: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(buffer[at..at + 8].try_into().unwrap())
}

fn u32_at(buffer: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(buffer[at..at + 4].try_into().unwrap())
}

#[test]
fn file_numbers_stat_and_volume_follow_windows() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("file_identity");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("stat.dat");
    std::fs::write(&path, b"01234567").unwrap();
    let calls = calls();
    let open = |path: &std::path::Path, access, mode| {
        let file = base_host::files::wrap(std::fs::File::open(path).unwrap().into(), true).unwrap().with_mode(mode);
        calls.handles.insert(Object::File(Arc::new(file)), access)
    };
    let file = open(&path, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 0x20);
    let sync_only = open(&path, SYNCHRONIZE, 0x24);
    let folder = open(&dir, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 0x20);
    let mac = std::fs::metadata(&path).unwrap();

    // 第 6 类：Mac 的 inode，只准同步的句柄也能查（/internal_sync_only）
    let (status, iosb, buffer) = ask(&calls, QUERY_FILE, sync_only, 6, 8);
    assert_eq!((status, iosb, u64_at(&buffer, 0)), (Status::SUCCESS, [0, 8], mac.ino()));
    assert_eq!(buffer[8], 0xa5, "只写 8 个字节");
    assert_eq!(ask(&calls, QUERY_FILE, file, 6, 7).0, Status::INFO_LENGTH_MISMATCH);

    // 第 16 类：打开时给的那几位（/mode_values）；第 8 类：句柄的权限
    assert_eq!(u32_at(&ask(&calls, QUERY_FILE, sync_only, 16, 4).2, 0), 0x24);
    assert_eq!(u32_at(&ask(&calls, QUERY_FILE, sync_only, 8, 4).2, 0), SYNCHRONIZE);

    // 第 68 类：要读属性的权限；文件号、文件尾、链接数、权限
    let (status, iosb, buffer) = ask(&calls, QUERY_FILE, sync_only, 68, 72);
    assert_eq!((status, iosb[0], buffer[0]), (Status::ACCESS_DENIED, 0x5a5a_5a5a_5a5a_5a5a, 0xa5));
    let (status, iosb, stat) = ask(&calls, QUERY_FILE, file, 68, 80);
    assert_eq!((status, iosb), (Status::SUCCESS, [0, 72]));
    assert_eq!(stat[72], 0xa5, "长了也只写 72 个字节");
    let (_, _, basic) = ask(&calls, QUERY_FILE, file, 4, 40);
    let (_, _, standard) = ask(&calls, QUERY_FILE, file, 5, 24);
    assert_eq!(u64_at(&stat, 0), mac.ino());
    assert_eq!(stat[8..40], basic[..32], "时间和第 4 类一样");
    assert_eq!(stat[40..56], standard[..16], "分配量、文件尾和第 5 类一样");
    assert_eq!(u64_at(&stat, 48), 8);
    assert_eq!(u32_at(&stat, 56), u32_at(&basic, 32), "属性");
    assert_eq!((u32_at(&stat, 60), u32_at(&stat, 64), u32_at(&stat, 68)), (0, 1, 0x1F_01FF), "标签、链接数、权限");

    // 第 59 类和卷的第 1 类：序列号对得上，高 32 位不是 0；文件号的低 8 个字节是 inode、高 8 个是 0
    let (status, _, id) = ask(&calls, QUERY_FILE, sync_only, 59, 24);
    assert_eq!(status, Status::SUCCESS);
    assert_eq!((u64_at(&id, 8), u64_at(&id, 16)), (mac.ino(), 0));
    let serial = u64_at(&id, 0);
    assert_ne!(serial >> 32, 0);
    let (status, iosb, volume) = ask(&calls, QUERY_VOLUME, sync_only, 1, 24);
    assert_eq!((status, iosb), (Status::SUCCESS, [0, 18]), "卷名是空的，18 个字节放得下");
    assert_eq!(u32_at(&volume, 8), serial as u32);
    assert_ne!(u64_at(&volume, 0), 0, "建卷的时间");
    assert_eq!((u32_at(&volume, 12), volume[16]), (0, 1), "卷名长度、支持对象号");
    assert_eq!(ask(&calls, QUERY_VOLUME, sync_only, 1, 23).0, Status::INFO_LENGTH_MISMATCH);
    // 文件夹在同一个卷上，序列号一样
    assert_eq!(u64_at(&ask(&calls, QUERY_FILE, folder, 59, 24).2, 0), serial);

    // 卷的第 5 类：放不下名字时只写放得下的、名字长度是写了多少（/attribute_16）
    let (status, iosb, fs) = ask(&calls, QUERY_VOLUME, sync_only, 5, 16);
    assert_eq!((status, iosb), (Status::BUFFER_OVERFLOW, [0x8000_0005, 16]));
    assert_eq!((u32_at(&fs, 4), u32_at(&fs, 8), &fs[12..16]), (255, 4, &b"N\0T\0"[..]));
    let (status, iosb, fs) = ask(&calls, QUERY_VOLUME, sync_only, 5, 64);
    assert_eq!((status, iosb, u32_at(&fs, 8), &fs[12..20]), (Status::SUCCESS, [0, 20], 8, &b"N\0T\0F\0S\0"[..]));
    assert_eq!(ask(&calls, QUERY_VOLUME, sync_only, 5, 15).0, Status::INFO_LENGTH_MISMATCH);

    std::fs::remove_dir_all(&dir).unwrap();
}
