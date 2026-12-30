// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0200：单线程查同一把键的第 2、4 类。只量已经展开的树，包括摆答案和释放。
use base_nt::registry::{Key, Registry, KEY_CACHED_INFORMATION, KEY_FULL_INFORMATION, REG_OPTION_VOLATILE};
use base_nt::Status;
use std::{hint::black_box, time::Instant};

fn main() -> Result<(), Status> {
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let changes = std::env::args().any(|s| s == "--changes");
    if changes {
        eprintln!("Key {} 字节", size_of::<Key>());
    }
    let registry = Registry::new("S-1-5-21-0-0-0-1000");
    let (parent, _) =
        registry.create(None, &wide(r"\Registry\Machine\Software\Classes"), &[], 0, REG_OPTION_VOLATILE)?;
    let mut made = 0;
    for (children, queries) in [(0, 100_000), (8, 50_000), (256, 20_000), (4096, 4096)] {
        let names: Vec<_> = (made..children).map(|i| wide(&format!("{{00000000-0000-0000-0000-{i:012x}}}"))).collect();
        let start = Instant::now();
        for name in &names {
            registry.create(Some(&parent), name, &[], 0, REG_OPTION_VOLATILE)?;
        }
        if changes && !names.is_empty() {
            let ns = start.elapsed().as_secs_f64() * 1e9 / names.len() as f64;
            println!("{children} 建键 {} {ns:.2}", names.len());
        }
        made = children;
        for class in [KEY_FULL_INFORMATION, KEY_CACHED_INFORMATION] {
            for _ in 0..32 {
                black_box(parent.query_key(class)?);
            }
            let start = Instant::now();
            for _ in 0..queries {
                black_box(parent.query_key(class)?);
            }
            let ns = start.elapsed().as_secs_f64() * 1e9 / f64::from(queries);
            println!("{children} {class} {queries} {ns:.2}");
        }
        // 比所有常驻项短或长。量建、查、删、再查，包含删掉最长项后第一次查的开销。
        if changes {
            for (case, name, class) in [("短", wide("Z"), vec![]), ("长", wide(&"Z".repeat(50)), wide("Kind"))] {
                let count = 1024;
                let start = Instant::now();
                for _ in 0..count {
                    let (child, _) = registry.create(Some(&parent), &name, &class, 0, REG_OPTION_VOLATILE)?;
                    black_box(parent.query_key(KEY_FULL_INFORMATION)?);
                    registry.delete(&child)?;
                    black_box(parent.query_key(KEY_FULL_INFORMATION)?);
                }
                let ns = start.elapsed().as_secs_f64() * 1e9 / f64::from(count);
                println!("{children} {case} {count} {ns:.2}");
            }
        }
    }
    Ok(())
}
