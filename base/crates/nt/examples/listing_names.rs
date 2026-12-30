// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0306、q_listdir.h。仿宿主读目录，命中就交出原名，落选才复用缓冲。只量筛选、转码和留名。
use base_nt::listing::Filter;
use std::{hint::black_box, time::Instant};

fn main() -> Result<(), String> {
    for (kind, prefix, mask) in [
        ("英文", "project-volume", "*"),
        ("中文", "项目资料归档目录", "*"),
        ("混合", "项目-volume", "*"),
        ("表情", "📷📁😀", "*"),
        ("少选", "项目-volume", "*.TXT"),
        ("落选", "项目-volume", "文件*"),
    ] {
        let names: Vec<_> = (0..4096)
            .map(|i| {
                let ext = if i % 8 == 0 { "TxT" } else { "dat" };
                format!("{prefix}-{i:04}-snapshot.{ext}")
            })
            .collect();
        let pattern: Vec<_> = mask.encode_utf16().collect();
        let filter = Filter::from_upper(&pattern);
        let expected: Vec<Vec<u16>> = names
            .iter()
            .filter(|s| match mask {
                "*" => true,
                "*.TXT" => s.ends_with(".TxT"),
                _ => false,
            })
            .map(|s| s.encode_utf16().collect())
            .collect();
        let mut times = Vec::new();
        let mut capacity = 0;
        for round in 0..32 {
            let mut kept = Vec::with_capacity(names.len());
            let mut buffer = Vec::new();
            let start = Instant::now();
            for name in &names {
                if filter.select(name.as_bytes(), &mut buffer) {
                    kept.push(std::mem::take(&mut buffer));
                }
            }
            black_box(&kept);
            let elapsed = start.elapsed().as_nanos();
            if kept != expected {
                return Err(format!("{kind} 留下的名字或次序不对"));
            }
            capacity = kept.iter().map(|v| v.capacity() * size_of::<u16>()).sum::<usize>();
            if round != 0 {
                times.push(elapsed);
            }
        }
        times.sort_unstable();
        println!("{kind} {} {capacity} {:.2}", expected.len(), times[15] as f64 / 1000.0);
    }
    Ok(())
}
