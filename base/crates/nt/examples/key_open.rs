// SPDX-License-Identifier: LGPL-2.1-or-later
//! 据 NtOpenKey/other_case、missing 和 ADR 0262，量已展开的注册表按路径打开、释放。只测单线程。
use base_nt::registry::{Registry, REG_OPTION_VOLATILE};
use base_nt::Status;
use std::{hint::black_box, sync::Arc, time::Instant};

fn main() -> Result<(), Status> {
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let registry = Registry::new("S-1-5-21-0-0-0-1000");
    let root = r"\Registry\Machine\Software";
    let software = registry.open(None, &wide(root), 0)?;
    let make =
        |parent, name: &str| registry.create(Some(parent), &wide(name), &[], 0, REG_OPTION_VOLATILE).map(|pair| pair.0);
    let classes = make(&software, "Classes")?;
    let ids = make(&classes, "CLSID")?;
    let id = |i: u32| format!("{{00000000-0000-0000-0000-{i:012x}}}");
    for i in 0..4096 {
        make(&ids, &id(i))?;
    }
    let selected = registry.open(Some(&ids), &wide(&id(2047)), 0)?;
    let leaf = make(&selected, "InprocServer32")?;
    let other = make(&software, "设置ßΣ")?;
    let long = "a".repeat(128);
    let large = make(&software, &long)?;
    let path = format!(r"{root}\Classes\CLSID\{}\InprocServer32", id(2047));
    for (label, from, name, expected) in [
        ("relative", Some(&software), wide("cLASSES"), Some(&classes)),
        ("missing", Some(&software), wide("Unknown"), None),
        ("unicode", Some(&software), wide("设置ßσ"), Some(&other)),
        ("long", Some(&software), wide(&long), Some(&large)),
        ("absolute", None, wide(&path), Some(&leaf)),
        ("early_miss", None, wide(&path.replace("Classes", "Missing")), None),
    ] {
        let open = || registry.open(from, black_box(&name), 0);
        match (open(), expected) {
            (Ok(key), Some(want)) if Arc::ptr_eq(&key, want) => {}
            (Err(Status::OBJECT_NAME_NOT_FOUND), None) => {}
            _ => return Err(Status::UNSUCCESSFUL),
        }
        for _ in 0..128 {
            drop(black_box(open()));
        }
        let times = 100_000;
        let start = Instant::now();
        for _ in 0..times {
            drop(black_box(open()));
        }
        let ns = start.elapsed().as_secs_f64() * 1e9 / f64::from(times);
        println!("{label} {times} {ns:.2}");
    }
    Ok(())
}
