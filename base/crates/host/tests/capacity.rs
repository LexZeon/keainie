// SPDX-License-Identifier: LGPL-2.1-or-later
//! 查卷的容量（`NtQueryVolumeInformationFile` 第 3、7 类，Codex T-281 的 `tools/nt-answers/q_capacity.h`，ADR 0250）。
//! 照题目的样子问：放答案的 48 个字节先填 0xa5，IO_STATUS_BLOCK 先填 0x5a，看写了多少、后面动没动、几个数的关系。
//! 真 Windows（Server 2022、2025，64、32 位四份一字不差）：第 3 类 24 个字节、第 7 类 32 个，长一点也只写这么多，
//! Information 就是写的长度；短一个字节 C0000004、什么都不动；句柄关了 C0000008，关了又短还是先说长度；
//! 只有同步权限的句柄、文件夹都能查。文档「FILE_FS_SIZE_INFORMATION」「FILE_FS_FULL_SIZE_INFORMATION」。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::handles::Handle;
use base_nt::{Object, Status};
use std::path::PathBuf;
use std::sync::Arc;
use waits::*;

const NUMBER: u32 = 0x61;

/// 问一次：状态、IO_STATUS_BLOCK 的两项、放答案的 48 个字节
fn ask(calls: &Arc<TestCalls>, handle: Handle, class: u32, length: u32) -> (Status, [u64; 2], [u8; 48]) {
    let answer = calls.clone().by_number([(NUMBER, "NtQueryVolumeInformationFile".to_string())].into());
    let mut buffer = [0xa5u8; 48];
    let mut iosb = [0x5a5a_5a5a_5a5a_5a5au64; 2];
    let arguments =
        [handle as u64, &raw mut iosb as u64, buffer.as_mut_ptr() as u64, length.into(), class.into(), 0, 0, 0];
    // 安全：参数在这次调用里一直在
    let status = Status(answer(NUMBER, unsafe { Arguments::new(arguments.as_ptr()) }));
    (status, iosb, buffer)
}

fn u64_at(buffer: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(buffer[at..at + 8].try_into().unwrap())
}

fn u32_at(buffer: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(buffer[at..at + 4].try_into().unwrap())
}

/// Mac 上这个文件所在的盘：块大小、总块数（`man statfs`）
fn mac_disk(path: &std::path::Path) -> (u64, u64) {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    // 安全：path 以 0 结尾，stat 是自己的内存
    unsafe {
        let mut stat: libc::statfs = std::mem::zeroed();
        assert_eq!(libc::statfs(path.as_ptr(), &mut stat), 0);
        (u64::from(stat.f_bsize), stat.f_blocks)
    }
}

#[test]
fn capacity_of_the_disk_a_file_is_on() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("capacity");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cap281.dat");
    std::fs::write(&path, b"").unwrap();
    let calls = calls();
    let open = |path: &std::path::Path, access| {
        let file = base_host::files::wrap(std::fs::File::open(path).unwrap().into(), true).unwrap();
        calls.handles.insert(Object::File(Arc::new(file)), access)
    };
    // 只有同步权限（/cap3_sync）
    let file = open(&path, SYNCHRONIZE);
    let folder = open(&dir, 1 | SYNCHRONIZE);
    let (block, blocks) = mac_disk(&path);

    for handle in [file, folder] {
        for (class, need, long) in [(3u32, 24usize, 40u32), (7, 32, 40)] {
            for length in [need as u32, long] {
                let (status, iosb, buffer) = ask(&calls, handle, class, length);
                assert_eq!((status, iosb), (Status::SUCCESS, [0, need as u64]), "第 {class} 类给 {length}");
                assert!(buffer[need..].iter().all(|&b| b == 0xa5), "第 {class} 类后面的不动");
                let total = u64_at(&buffer, 0);
                let caller = u64_at(&buffer, 8);
                let actual = if class == 7 { u64_at(&buffer, 16) } else { caller };
                let (sectors, bytes) = (u32_at(&buffer, need - 8), u32_at(&buffer, need - 4));
                assert!(sectors != 0 && bytes != 0);
                let cluster = u64::from(sectors) * u64::from(bytes);
                // 一个簇就是 Mac 盘上的一块，总数和 Mac 说的一样多
                assert_eq!((cluster, total), (block, blocks), "第 {class} 类");
                assert!(total > 0 && caller <= actual && actual <= total, "第 {class} 类 {total} {caller} {actual}");
            }
            // 短一个字节：C0000004，都不动（/cap3_short）
            let (status, iosb, buffer) = ask(&calls, handle, class, need as u32 - 1);
            assert_eq!((status, iosb[0]), (Status::INFO_LENGTH_MISMATCH, 0x5a5a_5a5a_5a5a_5a5a));
            assert!(buffer.iter().all(|&b| b == 0xa5));
        }
    }

    // 句柄关了：C0000008；关了又短，先说长度（/cap3_closed、/cap3_closed_short）
    assert_eq!(calls.handles.close(file), Status::SUCCESS);
    for (class, need) in [(3u32, 24u32), (7, 32)] {
        assert_eq!(ask(&calls, file, class, need).0, Status::INVALID_HANDLE);
        assert_eq!(ask(&calls, file, class, need - 1).0, Status::INFO_LENGTH_MISMATCH);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
