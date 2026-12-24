// SPDX-License-Identifier: LGPL-2.1-or-later
//! 设备 `\\.\Nsi` 从系统调用这一头走一遍：打开、列网卡、等地址变、撤、关句柄（规矩在 base_nt::adapters，
//! 真 Windows 的答案在 tools/nt-answers/q_adapters.c）。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::Status;
use std::sync::Arc;
use waits::*;

fn call(calls: &Arc<TestCalls>, name: &str, arguments: &[u64]) -> Status {
    const NUMBER: u32 = 0x63;
    let answer = calls.clone().by_number([(NUMBER, name.to_string())].into());
    let mut padded = arguments.to_vec();
    padded.resize(12, 0);
    // 安全：参数在这次调用里一直在
    Status(answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) }))
}

/// 打开 `\??\Nsi`：异步的，读写都要
fn open(calls: &Arc<TestCalls>) -> u64 {
    let name: Vec<u16> = r"\??\Nsi".encode_utf16().collect();
    let bytes = (name.len() * 2) as u64;
    let text = [bytes | bytes << 16, name.as_ptr() as u64];
    let attributes = [48, 0, text.as_ptr() as u64, 0x40, 0, 0];
    let (mut handle, mut iosb) = (0u64, [0u64; 2]);
    let at = [&raw mut handle as u64, 0xC010_0000, attributes.as_ptr() as u64, iosb.as_mut_ptr() as u64, 3, 0];
    assert_eq!(call(calls, "NtOpenFile", &at), Status::SUCCESS);
    handle
}

fn asking(module: u8, numbers: &[u32]) -> Vec<u8> {
    let mut out = vec![24, 0, 0, 0, 1, 0, 0, 0, module, 0x4A, 0x00, 0xEB];
    out.extend([0x1A, 0x9B, 0xD4, 0x11, 0x91, 0x23, 0x00, 0x50, 0x04, 0x77, 0x59, 0xBC]);
    out.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
    out
}

#[test]
fn the_network_device_answers_and_waits() {
    let calls = calls();
    let device = open(&calls);
    let control = |code: u64, iosb: &mut [u64; 2], input: &[u8], output: &mut [u8]| {
        let (from, to) =
            ([input.as_ptr() as u64, input.len() as u64], [output.as_mut_ptr() as u64, output.len() as u64]);
        let head = [device, 0, 0, 0, iosb.as_mut_ptr() as u64, JUNK | code];
        call(&calls, "NtDeviceIoControlFile", &[&head[..], &from, &to].concat())
    };
    // 有几块网卡：环回总在
    let (mut iosb, mut count) = ([0u64; 2], [0u8; 4]);
    let how_many = asking(0x11, &[1, 1, 0, 0, 0, 0, 0, 0]);
    assert_eq!(control(0x12_1000, &mut iosb, &how_many, &mut count), Status::SUCCESS);
    assert!(u32::from_le_bytes(count) >= 1 && iosb == [0, 4]);
    // 出错的 IO_STATUS_BLOCK 不动：地方不够、不认识的表、不认识的控制码
    iosb = [7; 2];
    assert_eq!(control(0x12_1000, &mut iosb, &how_many, &mut []), Status::BUFFER_TOO_SMALL);
    let unknown = asking(0x11, &[1, 1, 99, 0, 0, 0, 0, 0]);
    assert_eq!(control(0x12_1000, &mut iosb, &unknown, &mut count), Status::NOT_SUPPORTED);
    assert_eq!((control(0x12_1FFC, &mut iosb, &how_many, &mut count), iosb), (Status::NOT_SUPPORTED, [7; 2]));
    // 读写不行（Adapters/device_read_c0000000、device_write_c0000000）
    for name in ["NtReadFile", "NtWriteFile"] {
        let mut one = [0u8; 4];
        let at = [device, 0, 0, 0, iosb.as_mut_ptr() as u64, one.as_mut_ptr() as u64, 4, 0, 0];
        assert_eq!(call(&calls, name, &at), Status::INVALID_DEVICE_REQUEST, "{name}");
    }
    // 等地址变：挂着，撤了答 C0000120（Adapters/notify_*），再撤没有了；还挂着的，关句柄时收场
    let locals = asking(0, &[10]);
    let (mut first, mut second, mut other) = (Box::new([0u64; 2]), Box::new([0u64; 2]), [0u64; 2]);
    assert_eq!(control(0x12_1010, &mut first, &locals, &mut []), Status::PENDING);
    assert_eq!(control(0x12_1010, &mut second, &locals, &mut []), Status::PENDING);
    let cancel = [device, first.as_ptr() as u64, other.as_mut_ptr() as u64];
    assert_eq!(call(&calls, "NtCancelIoFileEx", &cancel), Status::SUCCESS);
    assert_eq!((first[0] as u32, second[0]), (Status::CANCELLED.0, 0));
    assert_eq!(call(&calls, "NtCancelIoFileEx", &cancel).0, 0xC000_0225);
    assert_eq!(call(&calls, "NtClose", &[device]), Status::SUCCESS);
    assert_eq!(second[0] as u32, Status::CANCELLED.0, "关了的收场");
}
