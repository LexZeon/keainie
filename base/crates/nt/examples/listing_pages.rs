// SPDX-License-Identifier: LGPL-2.1-or-later
//! q_listdir.h：先取一条完成筛选和排序，再量续查直至结束、释放游标。目录在内存里。
use base_nt::listing::{fixed_size, Ask, Cursor, Entry};
use base_nt::Status;
use std::{hint::black_box, time::Instant};

fn main() -> Result<(), String> {
    let entries: Vec<_> = (0..=8192)
        .map(|i| Entry {
            name: format!("项目-{i:04}-snapshot.txt").encode_utf16().collect(),
            times: [1, 2, 3, 4],
            end_of_file: 8,
            allocation: 4096,
            attributes: 0x20,
            tag: 0,
            id: i,
        })
        .collect();
    for (class, single) in [(12, false), (63, false), (63, true)] {
        let ask = Ask { class, length: 4096, single, mask: None, restart: false };
        let size = fixed_size(class).map_err(|s| format!("{s:?}"))? + entries[0].name.len() * 2;
        let step = size.next_multiple_of(8);
        let batch = if single { 1 } else { 1 + (ask.length as usize - size) / step };
        let mut times = Vec::new();
        for round in 0..12 {
            let mut cursor = Cursor::default();
            let first = Ask { single: true, ..ask.clone() };
            let head = cursor.ask(&first, |_| Ok(entries.clone())).map_err(|s| format!("{s:?}"))?;
            if head.status != Status::SUCCESS || head.bytes.len() != size {
                return Err("首项不符".into());
            }
            let mut left = entries.len() - 1;
            let start = Instant::now();
            while left != 0 {
                let page = cursor.ask(&ask, |_| Err(Status::NO_SUCH_FILE)).map_err(|s| format!("{s:?}"))?;
                let count = left.min(batch);
                let want = (count - 1) * step + size;
                if page.status != Status::SUCCESS || page.information != want as u64 || page.bytes.len() != want {
                    return Err("续查状态或长度不符".into());
                }
                black_box(page);
                left -= count;
            }
            let end = cursor.ask(&ask, |_| Err(Status::NO_SUCH_FILE)).map_err(|s| format!("{s:?}"))?;
            if end.status != Status::NO_MORE_FILES || end.information != 0 {
                return Err("结束状态不符".into());
            }
            drop(cursor);
            if round != 0 {
                times.push(start.elapsed().as_nanos());
            }
        }
        times.sort_unstable();
        println!("{class} {batch} {:.2}", times[5] as f64 / (entries.len() - 1) as f64);
    }
    boundary()
}

/// q_listdir.h 的 c63_chain。单量读到四分之三和大目录只余 4096 项的那一页，查看回收大数组时的停顿。
fn boundary() -> Result<(), String> {
    // 第 12 类，12 字节头和 16 字节名字，补齐到 32 字节，每页 128 项。
    let ask = Ask { class: 12, length: 4096, single: false, mask: None, restart: false };
    for (total, left) in [(8192, 2048), (65536, 16384), (65536, 4096)] {
        let entries: Vec<_> = (0..total)
            .map(|id| Entry {
                name: format!("{id:08}").encode_utf16().collect(),
                times: [0; 4],
                end_of_file: 0,
                allocation: 0,
                attributes: 0,
                tag: 0,
                id,
            })
            .collect();
        let mut times = Vec::new();
        for round in 0..12 {
            let mut cursor = Cursor::default();
            let mut input = Some(entries.clone());
            for _ in 1..(total - left) / 128 {
                cursor.ask(&ask, |_| input.take().ok_or(Status::NO_SUCH_FILE)).map_err(|s| format!("{s:?}"))?;
            }
            let start = Instant::now();
            let page = cursor.ask(&ask, |_| Err(Status::NO_SUCH_FILE)).map_err(|s| format!("{s:?}"))?;
            let elapsed = start.elapsed().as_nanos();
            let last: Vec<_> = format!("{:08}", total - left - 1).encode_utf16().flat_map(u16::to_le_bytes).collect();
            if page.status != Status::SUCCESS || page.information != 4092 || !page.bytes.ends_with(&last) {
                return Err("临界页末项不符".into());
            }
            if round != 0 {
                times.push(elapsed);
            }
        }
        times.sort_unstable();
        println!("临界页 {total} {left} {}", times[5]);
    }
    Ok(())
}
