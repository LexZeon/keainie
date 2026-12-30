// SPDX-License-Identifier: LGPL-2.1-or-later
//! 依据 ADR 0306 和 FsRtlIsNameInExpression。先比目录项字节不能漏掉原先转完 UTF-16 会留下的名字。

use super::*;

fn check(mask: &[u16], bytes: &[u8]) {
    let filter = Filter::from_upper(mask);
    let name = wide(&String::from_utf8_lossy(bytes).replace(':', "\u{f022}"));
    let mut buffer = vec![0xffff; 7];
    let kept = filter.select(bytes, &mut buffer);
    assert_eq!(kept, filter.matches(&name), "条件 {mask:?}，名字 {bytes:?}");
    if kept {
        assert_eq!(buffer, name);
    }
}

#[test]
fn both_ends_agree_with_converting_first() {
    // 首尾是 ASCII，中间也可能不成字。替换字符、补充平面、大写后变成 ASCII 的字都走原来的规则。
    for pattern in [
        "*", "A", "A*", "*B", "A*B", "AB*AB", "A>B", "A?B", "A<B", "A\"B", "A**B", "A*�B", "A�B", "A😀B", "A文B",
        "AßB", "ASB", "AIB", "S*", "*I", "*.*", "<", "*.TXT", "A.<", "<.TXT", ".*", "*.",
    ] {
        let mask = wide(pattern);
        for byte in 0..=255 {
            for name in [&[byte][..], &[b'a', byte], &[byte, b'b'], &[b'a', byte, b'b']] {
                check(&mask, name);
            }
        }
        for name in ["", ".", "..", "ab", "aba", "a😀b", "A文B", "aßb", "aſb", "aıb", "ſ.ı", "表.tXt"] {
            check(&mask, name.as_bytes());
        }
        for name in [b"a\xf0\x9fb".as_slice(), b"a\xe1\x80b", b"a\xed\xa0\x80b", b"\xff.txt"] {
            check(&mask, name);
        }
    }
}

#[test]
fn rejected_names_do_not_need_utf16() {
    let mut buffer = vec![42];
    for (pattern, name) in
        [("REPORT.文档", "recent.文档"), ("*.TXT", "中文.bin"), ("A*Z", "a"), ("项目*B", "项目a"), ("<", "文.稿")]
    {
        let mask = wide(pattern);
        assert!(!Filter::from_upper(&mask).select(name.as_bytes(), &mut buffer));
        assert_eq!(buffer, [42], "{pattern} {name}");
    }
}

/// q_listdir.h 的 c63_next_short、replace_restart 和 miss。和交回全部再筛相比，
/// 预筛时换条件、续页和短答重试都应逐字节相同，续查不能重读目录。
#[test]
fn filtered_pages_agree_with_reading_everything() {
    let (mut full, mut selected) = (Cursor::default(), Cursor::default());
    for (index, query) in [
        ask(63, 126, true, Some("b*"), false),
        ask(63, 124, true, Some("a*"), false),
        ask(63, 126, true, None, false),
        ask(63, 126, true, None, false),
        ask(12, 4096, false, None, true),
        ask(12, 4096, false, Some("*1*T*"), true),
        ask(12, 4096, false, Some("Z*"), true),
    ]
    .iter()
    .enumerate()
    {
        let expected = full.ask(query, |_| Ok(folder()));
        let result = selected.ask_filtered(query, |filter| {
            assert!(index == 0 || query.restart);
            Ok(folder().into_iter().filter(|e| filter.matches(&e.name)).collect())
        });
        assert_eq!(result, expected, "{query:?}");
    }
}

#[test]
fn restart_uses_the_remembered_pattern() -> Result<(), Status> {
    // 第四十一批 /replace_restart。重来不带条件时仍用上次的，有条件时重拆。
    let mut cursor = Cursor::default();
    for (pattern, expected) in [(Some("a*"), "a.txt"), (None, "a.txt"), (Some("*.bin"), "文.BIN"), (None, "文.BIN")] {
        let got = cursor.ask(&ask(12, 4096, false, pattern, true), |filter| {
            let mut buffer = Vec::new();
            Ok(["文.BIN", "a.txt", "b.txt"]
                .into_iter()
                .filter(|name| filter.select(name.as_bytes(), &mut buffer))
                .map(|name| file(name, 0))
                .collect())
        })?;
        assert_eq!(got.information as usize, 12 + wide(expected).len() * 2);
        assert_eq!(name_at(&got.bytes, 0, 8, 12), expected);
    }
    Ok(())
}

/// 只量转码和筛选，不含读目录、取属性、排序和分批回填。与 tools/base-bench/find.c 用同一批普通名。
#[test]
#[ignore = "发布构建手量目录项转码和筛选"]
fn time_raw_names() {
    use std::hint::black_box;
    use std::time::Instant;

    let names: Vec<_> = (0..4096)
        .map(|id| {
            let suffix = match id % 16 {
                0 => "",
                1 => ".文档.Final.Txt",
                _ => ".文档.Final.bin",
            };
            format!("{id:05}-Report{suffix}")
        })
        .collect();
    for mask in ["00257-Report.文档.Final.Txt", "*.txt", "000*", "<", "*", "项目*"] {
        let pattern = upper(&wide(mask));
        let filter = Filter::from_upper(&pattern);
        let mut times = [Vec::new(), Vec::new()];
        let mut counts = [0; 2];
        for round in 0..8 {
            for turn in 0..2 {
                let which = (turn + round) % 2;
                let mut buffer = Vec::new();
                let start = Instant::now();
                let mut count = 0;
                for _ in 0..16 {
                    for name in &names {
                        let bytes = black_box(name.as_bytes());
                        let keep = if which == 0 {
                            buffer.clear();
                            buffer.extend(String::from_utf8_lossy(bytes).encode_utf16());
                            filter.matches(&buffer)
                        } else {
                            filter.select(bytes, &mut buffer)
                        };
                        if keep {
                            black_box(&buffer);
                            count += 1;
                        }
                    }
                }
                times[which].push(start.elapsed().as_secs_f64() * 1e6 / 16.0);
                counts[which] = count;
            }
            assert_eq!(counts[0], counts[1]);
        }
        for values in &mut times {
            values[1..].sort_by(f64::total_cmp);
        }
        println!("{mask} 留 {}，转完再筛 {:.2} 先筛 {:.2} 微秒", counts[0] / 16, times[0][4], times[1][4]);
    }
}

/// q_listdir.h 的第 12 类要交出原名。按宿主的做法，落选后复用，命中后连缓冲一起交走。
#[test]
fn retained_names_keep_all_units_without_doubling() {
    let filter = Filter::from_upper(&[STAR]);
    for sample in ["a", "é", "汉", "😀", "a汉😀", "e\u{301}", "\u{7f}\u{80}\u{7ff}\u{800}\u{ffff}\u{10000}\u{10ffff}"]
    {
        for n in [1, 7, 8, 9, 31, 32, 33, 127, 255] {
            let name = sample.repeat(n);
            let mut buffer = Vec::new();
            assert!(filter.select(name.as_bytes(), &mut buffer));
            assert_eq!(buffer, wide(&name));
            assert!(
                buffer.capacity() <= buffer.len().max(4),
                "{sample} × {n}，长 {}，容量 {}",
                buffer.len(),
                buffer.capacity()
            );
        }
    }
    let mut buffer = Vec::new();
    let mask = wide("项目*");
    let keep = Filter::from_upper(&mask);
    assert!(!keep.select("文件夹里的另一份长名字😀".as_bytes(), &mut buffer));
    let capacity = buffer.capacity();
    assert!(keep.select("项目A".as_bytes(), &mut buffer));
    assert_eq!(buffer, wide("项目A"));
    assert_eq!(buffer.capacity(), capacity);
    for name in [b"\xff\x80a".as_slice(), b"a\xf0\x90\x80", b"\xe0\x80\x80.txt"] {
        let mut buffer = Vec::new();
        assert!(filter.select(name, &mut buffer));
        assert_eq!(buffer, wide(&String::from_utf8_lossy(name)));
    }
}

/// FsRtlIsNameInExpression：两颗星之间的词必须整个出现。反复试相邻位置时，
/// 不能每次把同一批非 ASCII 字重新换一遍大写。对照原来的逐行匹配。
#[test]
#[ignore = "发布构建手量重复字搜词"]
fn time_repeated_letters() {
    use std::hint::black_box;
    use std::time::Instant;

    for letter in ["a", "文", "é"] {
        let name = wide(&letter.repeat(255));
        for len in [4, 32, 96] {
            let mask = upper(&wide(&format!("*{}B*", letter.repeat(len))));
            let keep = Filter::from_upper(&mask);
            assert!(!whole(&mask, &name));
            assert!(!keep.matches(&name));
            let mut times = [[0; 7]; 2];
            for round in 0..8 {
                for turn in 0..2 {
                    let which = (round + turn) % 2;
                    let start = Instant::now();
                    for _ in 0..100 {
                        let name = black_box(&name);
                        black_box(if which == 0 { whole(&mask, name) } else { keep.matches(name) });
                    }
                    if round != 0 {
                        times[which][round - 1] = start.elapsed().as_nanos() / 100;
                    }
                }
            }
            for row in &mut times {
                row.sort_unstable();
            }
            println!("{letter} {len} 逐行 {} 搜词 {} 纳秒", times[0][3], times[1][3]);
        }
    }
}
