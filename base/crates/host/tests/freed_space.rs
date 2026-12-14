// SPDX-License-Identifier: LGPL-2.1-or-later
//! 放掉的内存留在底座手里（ADR 0219）：程序放掉一块，Mac 那边接着要内存（Rust 的分配器、dyld 这些都不指定地址），
//! 程序再要刚放掉的那个地址，照样要得到（真 Windows 上地址空间只有这个进程自己在用，NtMapViewOfSection/address 那道题就是这么问的）。
#![cfg(target_os = "macos")]

use base_host::pages::MacPages;
use base_nt::space::{Space, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE};

const SIZE: u64 = 0x10_0000;
const GRANULARITY: u64 = 0x1_0000;
const ROUNDS: usize = 200;

/// Mac 这边要一块不指定地址的
fn mac_takes(size: u64) -> u64 {
    let flags = libc::MAP_PRIVATE | libc::MAP_ANON;
    // 安全：不指定地址，系统挑一块空着的
    let at = unsafe { libc::mmap(std::ptr::null_mut(), size as usize, libc::PROT_NONE, flags, -1, 0) };
    assert_ne!(at, libc::MAP_FAILED);
    at as u64
}

fn mac_gives(at: u64, size: u64) {
    // 安全：还的是 mac_takes 要来的
    assert_eq!(unsafe { libc::munmap(at as *mut _, size as usize) }, 0);
}

#[test]
fn a_freed_address_can_be_asked_for_again() {
    let space = Space::new(MacPages::without_low());
    let mut lost = vec![];
    for round in 0..ROUNDS {
        let q = space.allocate(0, 0, SIZE, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
        space.free(q, 0, MEM_RELEASE).unwrap();
        let mac = mac_takes(SIZE);
        match space.allocate(q + GRANULARITY, 0, GRANULARITY, MEM_RESERVE, PAGE_READWRITE) {
            Ok(again) => {
                assert_eq!(again.start, q + GRANULARITY);
                space.free(again.start, 0, MEM_RELEASE).unwrap();
            }
            Err(status) => lost.push(format!("第 {round} 轮：{:#x}", status.0)),
        }
        mac_gives(mac, SIZE);
    }
    assert!(lost.is_empty(), "{ROUNDS} 轮里 {} 轮要不回刚放掉的地址：{:?}", lost.len(), &lost[..lost.len().min(3)]);
}

/// 留着的地方要再用起来：放掉、再要（不指定地址）来回很多次，占着的地址不能一直涨
#[test]
fn kept_addresses_are_reused() {
    let space = Space::new(MacPages::without_low());
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..ROUNDS {
        let q = space.allocate(0, 0, SIZE, MEM_RESERVE, PAGE_READWRITE).unwrap().start;
        seen.insert(q);
        // Mac 这边也在要，留着的地方要是不再用，每轮都会换一个新地址
        let mac = mac_takes(SIZE);
        space.free(q, 0, MEM_RELEASE).unwrap();
        mac_gives(mac, SIZE);
    }
    assert!(seen.len() <= 2, "来回 {ROUNDS} 次用了 {} 个不同的地址", seen.len());
}
