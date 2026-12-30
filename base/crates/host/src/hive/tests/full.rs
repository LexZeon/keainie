// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318、0393，Apple write(2) 的 ENOSPC。盘满时答写不进去的不能留下半个，答成功的一个都不能少，
//! 别的进程、重开以后看到的和当时答的一样；腾出地方以后接着能写。
use super::*;
use crate::small_disk::SmallDisk;
use std::collections::BTreeMap;

type Told = BTreeMap<String, Vec<u8>>;

/// 满着的盘上偶尔连账本都接不上（修账要落盘，那一步答没有地方），程序这时开不了；账本身不能因此少一笔
fn open_on(folder: &Folder) -> Option<Arc<Registry>> {
    let registry = Arc::new(plain());
    match attach(&registry, &folder.0, plain, || true, false, |_, _| ()) {
        Ok(_) => Some(registry),
        Err(error) => {
            assert_eq!(error.kind(), io::ErrorKind::StorageFull);
            None
        }
    }
}

/// 看到的和答过成功的那些一个不多、一个不少
fn check(r: &Registry, told: &Told) {
    let key = r.open(None, &path(r"\Vendor"), 0).unwrap();
    for (name, data) in told {
        assert!(key.value(&wide(name)).is_ok_and(|(_, there)| there == *data), "{name}");
    }
    assert_eq!((0..).take_while(|&i| key.enumerate_value(i, 0).is_ok()).count(), told.len());
}

/// 答没写进去的回数
fn write(r: &Registry, told: &mut Told, values: impl Iterator<Item = (String, Vec<u8>)>) -> usize {
    let key = r.open(None, &path(r"\Vendor"), 0).unwrap();
    let mut refused = 0;
    for (name, data) in values {
        match r.set_value(&key, &wide(&name), 3, &data) {
            Ok(()) => drop(told.insert(name, data)),
            Err(_) => refused += 1,
        }
    }
    refused
}

#[test]
#[ignore = "要建一个小映像、挂上写满，手动跑"]
fn full_disk() {
    let disk = SmallDisk::new("hive");
    let folder = Folder(disk.root().join("home"));
    std::fs::create_dir_all(&folder.0).unwrap();
    let r = process(&folder);
    make(&r, r"\Vendor", 0);
    let mut told = Told::new();
    let small = |i: u8| (format!("小{}", i % 8), vec![i; 40]);
    let large = |i: u8| (format!("大{}", i % 40), vec![i; 9000]);
    assert_eq!(write(&r, &mut told, (0..8).map(small)), 0);
    disk.fill();
    // 先用完占好的地方，再一直要
    let mut refused = write(&r, &mut told, (0..60).flat_map(|i| [large(i), small(i)]));
    assert!(refused > 0);
    check(&r, &told);
    drop(r);
    let mut shut = 0;
    // 还满着就重开、当成换了一次开机、再写
    for turn in 0..4 {
        let Some(r) = open_on(&folder) else {
            shut += 1;
            continue;
        };
        check(&r, &told);
        refused += write(&r, &mut told, (0..20).flat_map(|i| [large(i + turn), small(i + turn)]));
        let _ = r.flush();
        if let Some(other) = open_on(&folder) {
            check(&other, &told);
        }
        drop(r);
        book(&folder).head.word(BOOT).store(0, Ordering::Release);
    }
    disk.empty();
    let r = process(&folder);
    check(&r, &told);
    assert_eq!(write(&r, &mut told, (0..60).map(large)), 0);
    drop(r);
    check(&process(&folder), &told);
    eprintln!("留下 {} 个值，答写不进去 {refused} 回，满着时接不上 {shut} 回", told.len());
}
