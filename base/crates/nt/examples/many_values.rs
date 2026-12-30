// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0198、0200、0318：同一把键有许多值时，填表、读、再写和删。单线程，不接盘上的账。
use base_nt::registry::{
    Key, Registry, FONTS_KEY, KEY_CACHED_INFORMATION, KEY_FULL_INFORMATION, KEY_VALUE_PARTIAL_INFORMATION,
};
use base_nt::Status;
use std::{hint::black_box, time::Instant};

fn measure(
    n: usize,
    label: &str,
    times: usize,
    mut run: impl FnMut(usize) -> Result<(), Status>,
) -> Result<(), Status> {
    let start = Instant::now();
    for i in 0..times {
        run(i)?;
    }
    println!("{n} {label} {times} {:.2}", start.elapsed().as_secs_f64() * 1e9 / times as f64);
    Ok(())
}

fn main() -> Result<(), Status> {
    println!("键 {} 字节", size_of::<Key>());
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let path = wide(FONTS_KEY);
    for n in [1, 16, 64, 512, 4096] {
        let r = Registry::new("S-1-5-21-0-0-0-1000");
        for (end, _) in FONTS_KEY.match_indices('\\').skip(3) {
            r.create(None, &wide(&FONTS_KEY[..end]), &[], 0, 0)?;
        }
        r.create_fonts_key(1);
        let key = r.open(None, &path, 0)?;
        let names: Vec<_> = (0..n).map(|i| wide(&format!("Setting{i:05}"))).collect();
        let queries: Vec<_> = (0..n).map(|i| wide(&format!("SETTING{i:05}"))).collect();
        let missing = wide("SETTING99999");
        let times = (1_000_000 / n).clamp(1024, 100_000);
        let data = 7u32.to_le_bytes();
        let batch = || names.iter().map(|name| (name.clone(), 4, data.to_vec())).collect();
        key.refresh_fonts(batch());
        let batches: Vec<_> = (0..(4096 / n)).map(|_| batch()).collect();
        let mut batches = batches.into_iter();
        measure(n, "填整把", batches.len(), |_| {
            key.refresh_fonts(batches.next().ok_or(Status::INVALID_PARAMETER)?);
            Ok(())
        })?;
        // q_regenum.h 的 full、cached：名字和数据两项都按字节报。另量改写后立即问，含最长数据缩短。
        for (label, class) in [("查全", KEY_FULL_INFORMATION), ("查缓存", KEY_CACHED_INFORMATION)] {
            measure(n, label, times, |_| {
                black_box(key.query_key(class)?);
                Ok(())
            })?;
        }
        let overwrite = |label, other: &[u8]| {
            measure(n, label, times, |i| {
                key.set_value(&names[0], 3, if i % 2 == 0 { other } else { &data })?;
                black_box(key.query_key(KEY_FULL_INFORMATION)?);
                Ok(())
            })
        };
        overwrite("等长改查", &[1; 4])?;
        overwrite("变长改查", &[1; 8])?;
        key.set_value(&names[0], 4, &data)?;
        let read = |name: &[u16]| {
            black_box(key.query_value(name, KEY_VALUE_PARTIAL_INFORMATION)?);
            Ok(())
        };
        measure(n, "首项", 100_000, |_| read(&names[0]))?;
        measure(n, "轮查", times, |i| read(&queries[i * 73 % n]))?;
        measure(n, "缺名", times, |_| match key.query_value(&missing, KEY_VALUE_PARTIAL_INFORMATION) {
            Err(Status::OBJECT_NAME_NOT_FOUND) => Ok(()),
            _ => Err(Status::INVALID_PARAMETER),
        })?;
        measure(n, "同值", times, |i| r.set_value(&key, &queries[i * 73 % n], 4, &data))?;
        measure(n, "删再写", 256, |i| {
            let name = &names[i * 73 % n];
            r.delete_value(&key, name)?;
            r.set_value(&key, name, 4, &data)
        })?;
    }
    Ok(())
}
