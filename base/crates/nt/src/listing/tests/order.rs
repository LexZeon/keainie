// SPDX-License-Identifier: LGPL-2.1-or-later
//! NtQueryDirectoryFile/c63_chain 和 ADR 0306。以原来的大写副本为对照，连同名项的先后也要相同。

use super::*;

fn cached(entries: &mut [Entry]) {
    entries.sort_by_cached_key(|e| match e.name.as_slice() {
        [0x2e] => (0, Vec::new()),
        [0x2e, 0x2e] => (1, Vec::new()),
        name => (2, upper(name)),
    });
}

#[test]
fn equal_keys_keep_their_input_order() -> Result<(), Status> {
    // 大小写折合后相同的名字有不同的文件号。试原顺序、倒序和轮换，点名也可能在中间。
    let mut files: Vec<_> =
        ["b", "A", "é", "É", ".", "a", "ß", "SS", "aA", "Aa", "!", "..", "...", "a!", "B", "中", "😀"]
            .into_iter()
            .map(|name| file(name, 0))
            .collect();
    for units in [vec![], vec![0], vec![0xd800], vec![0xdc00], vec![0xd800, 65]] {
        files.push(Entry { name: units, ..file("", 0) });
    }
    for (i, e) in files.iter_mut().enumerate() {
        e.id = i as u128;
    }
    let mut cursor = Cursor::default();
    let query = ask(63, 256, true, None, false);
    for _ in 0..2 {
        files.reverse();
        for _ in 0..files.len() {
            files.rotate_left(1);
            let mut expected = files.clone();
            cached(&mut expected);
            for (i, entry) in expected.iter().enumerate() {
                let result = cursor.ask(&Ask { restart: i == 0, ..query.clone() }, |_| {
                    assert_eq!(i, 0);
                    Ok(files.clone())
                })?;
                assert_eq!(result.status, Status::SUCCESS);
                assert_eq!(&result.bytes[72..88], &entry.id.to_le_bytes());
                assert_eq!(&result.bytes[114..], entry.name.iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<_>>());
            }
        }
    }
    Ok(())
}

// 7 个互不相同的键，走遍原地换位可能遇到的环。含以大小写不同的同一字母开头的名字。
#[test]
fn every_permutation_of_seven_names() {
    let mut expected: Vec<_> = [".", "..", "!", "A", "aA", "Ab", "é"].map(|s| file(s, 0)).into();
    cached(&mut expected);
    for mut code in 0..5040 {
        let mut files = expected.clone();
        for count in (2..=files.len()).rev() {
            files.swap(count - 1, code % count);
            code /= count;
        }
        sort_entries(&mut files);
        assert_eq!(files, expected);
    }
}

#[test]
fn all_units_in_mixed_order() {
    // 逐个覆盖 UTF-16 码元，含孤立代理项。每次只排 256 个，另有大小写相同、长短不同的前缀。
    for page in 0..256 {
        let mut files = vec![file("a", 1), file("A", 2), file("aA", 3), file("A中", 4)];
        for i in 0..256 {
            let unit = page * 256 + (i * 173 % 256);
            files.push(Entry { name: vec![if i % 2 == 0 { 65 } else { 97 }, unit as u16], ..file("", i) });
        }
        let mut expected = files.clone();
        cached(&mut expected);
        for pair in expected.windows(2) {
            let (a, b) = (&pair[0].name, &pair[1].name);
            assert!(in_order(a, b));
            assert_eq!(in_order(b, a), upper(a) == upper(b));
        }
        sort_entries(&mut files);
        assert_eq!(files, expected);
    }
}

#[test]
#[ignore = "发布构建手量目录排序"]
fn time_listing_order() {
    for (label, prefix, step) in [
        ("顺序", "", 1),
        ("乱序", "", 2531),
        ("汉字", "", 2531),
        ("短名", "", 2531),
        ("长前缀", "项目文档存档".repeat(16).as_str(), 2531),
    ] {
        let files: Vec<_> = (0..4096)
            .map(|i| {
                let id = i * step % 4096;
                match label {
                    "汉字" => file(&format!("{}记录.txt", char::from_u32(0x4e00 + id as u32).unwrap()), id),
                    "短名" => file(&format!("{id:05}"), id),
                    _ => file(&format!("{prefix}{id:05}-Report.文档.Final.bin"), id),
                }
            })
            .collect();
        let mut expected = files.clone();
        cached(&mut expected);
        let mut times = [Vec::new(), Vec::new()];
        for round in 0..8 {
            for turn in 0..2 {
                let which = (turn + round) % 2;
                let mut elapsed = std::time::Duration::ZERO;
                for _ in 0..8 {
                    let mut entries = files.clone();
                    let start = std::time::Instant::now();
                    if which == 0 {
                        cached(&mut entries);
                    } else {
                        sort_entries(&mut entries);
                    }
                    elapsed += start.elapsed();
                    assert_eq!(entries, expected);
                }
                times[which].push(elapsed.as_secs_f64() * 1e6 / 8.0);
            }
        }
        for values in &mut times {
            values[1..].sort_by(f64::total_cmp);
        }
        println!("{label} 每名 {} 码元，旧 {:.2} 新 {:.2} 微秒", files[0].name.len(), times[0][4], times[1][4]);
    }
}
