// SPDX-License-Identifier: LGPL-2.1-or-later
//! B141。按真机 Window/watch_create、watch_write、watch_delete、watch_rename 的次序核对通知。
//! 从 Mac 已经交出一批名字起，量到写完 FILE_NOTIFY_INFORMATION 为止。每轮用新名单。
use base_nt::{
    notify::{Happened, Now, Watcher, FILE_NAME, LAST_WRITE},
    Status,
};
use std::time::{Duration, Instant};

fn main() -> Result<(), &'static str> {
    for width in [1, 128] {
        for action in ["新建", "写入", "续写", "删除", "改名", "交错", "分批"] {
            if width == 1 && action == "交错" {
                continue;
            }
            let mut listed = Vec::new();
            let mut batch = Vec::new();
            let mut expected = Vec::new();
            for i in 0..1024 {
                // Window/watch_write。续写时让同一批 128 个文件各改八回，写入时间每回都不同。
                let (id, pass) = if action == "续写" { (i % 128 + 1, i / 128) } else { (i + 1, 0) };
                let time = 12 + i128::from(pass);
                let name: Vec<_> = format!("项目-文件-{id:04}.txt").encode_utf16().collect();
                let now =
                    Now { id, size: 7, written: time, accessed: 9, created: 9, changed: time, mode: 0o644, links: 1 };
                if action != "新建" && pass == 0 {
                    listed.push((name.clone(), id, false));
                }
                let one = Happened { name, file: Some(id), now: Some(now), ..Happened::default() };
                match action {
                    "新建" => batch.push(Happened { created: true, ..one }),
                    "写入" | "续写" => batch.push(Happened { written: true, ..one }),
                    "删除" => batch.push(Happened { removed: true, now: None, ..one }),
                    _ => {
                        let name = format!("项目-备份-{id:04}.txt").encode_utf16().collect();
                        batch.push(Happened { renamed: true, now: None, ..one });
                        batch.push(Happened {
                            name,
                            file: Some(id),
                            now: Some(now),
                            renamed: true,
                            ..Happened::default()
                        });
                    }
                }
            }
            let step = if matches!(action, "改名" | "交错" | "分批") { 2 * width } else { width };
            for group in batch.chunks(step) {
                let mut bytes = Vec::new();
                for (i, one) in group.iter().enumerate() {
                    let kind: u32 = match action {
                        "新建" => 1,
                        "写入" | "续写" => 3,
                        "删除" => 2,
                        _ => 4 + (i % 2) as u32,
                    };
                    let len = one.name.len() as u32 * 2;
                    let next = if i + 1 == group.len() { 0 } else { (12 + len).next_multiple_of(4) };
                    bytes.extend([next, kind, len].into_iter().flat_map(u32::to_le_bytes));
                    bytes.extend(one.name.iter().flat_map(|unit| unit.to_le_bytes()));
                    if next != 0 {
                        bytes.resize(bytes.len().next_multiple_of(4), 0);
                    }
                }
                expected.push(bytes);
            }
            // WD/two_folders_renaming 和 Window/watch_rename。旧名先到，新名倒序到。
            // 一种同批交，另一种分两批查，两者交给程序的字节都要和两头相邻的一样。
            if matches!(action, "交错" | "分批") {
                for group in batch.chunks_mut(step) {
                    let mut reordered: Vec<_> =
                        group.iter().step_by(2).chain(group.iter().rev().step_by(2)).cloned().collect();
                    if action == "分批" {
                        for one in &mut reordered[..width] {
                            one.around = true;
                        }
                    }
                    group.swap_with_slice(&mut reordered);
                }
            }
            let mut elapsed = Duration::ZERO;
            const ROUNDS: usize = 32;
            for _ in 0..ROUNDS {
                let mut watch = Watcher::new(FILE_NAME | LAST_WRITE, false, 10, 65536);
                watch.has(listed.clone());
                let mut output = Vec::with_capacity(expected.len());
                let start = Instant::now();
                for group in batch.chunks(step) {
                    let group = if action == "分批" {
                        watch.saw(&group[..width]);
                        if watch.is_ready() || !watch.has_doubts() {
                            return Err("旧名没等新名");
                        }
                        &group[width..]
                    } else {
                        group
                    };
                    watch.saw(group);
                    if watch.has_doubts() {
                        return Err("还有没配完的名字");
                    }
                    output.push(watch.take(65536).ok_or("漏通知")?);
                }
                elapsed += start.elapsed();
                for (got, want) in output.iter().zip(&expected) {
                    if got.status != Status::SUCCESS || got.bytes != *want {
                        return Err("通知不符");
                    }
                }
            }
            println!("{width} {action} {:.1} ns", elapsed.as_secs_f64() * 1e9 / (ROUNDS * 1024) as f64);
        }
    }
    Ok(())
}
