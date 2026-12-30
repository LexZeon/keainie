// SPDX-License-Identifier: LGPL-2.1-or-later
//! DOC_INFO_1、EndDocPrinter 和目录覆盖的移开规矩。Apple mmap(2)、pread(2)。
//! 直到核对完名字和正文都不刷映射。普通写能让时间或事件变化，不能代替这道题。
use super::*;
use crate::files::Output;
use std::io::Write;

const SIZES: [(usize, usize); 6] =
    [(1, 0), (8193, 4096), (16385, 16384), (65536, 65535), (65537, 65536), (262144, 131071)];

#[test]
fn during_print() -> io::Result<()> {
    let mut wrong = [0; 2];
    for (i, when) in ["开始作业后", "写临时稿时"].into_iter().enumerate() {
        for (len, offset) in SIZES {
            for alias in [false, true] {
                let dir = tests::empty_folder("print-selected");
                let [doc, link] = ["稿.pdf", "alias"].map(|n| dir.join(n));
                let mut bytes = vec![1; len];
                fs::write(&doc, &bytes)?;
                if alias {
                    fs::hard_link(&doc, &link)?;
                }
                let file = File::options().read(true).write(true).open(if alias { &link } else { &doc })?;
                let old = Metadata::direct(&doc)?.file();
                arm(&file, len, when, offset)?;
                let accepted = if i == 0 {
                    print_while(&doc, || {
                        step(when);
                        Ok(())
                    })?
                    .is_some()
                } else {
                    Output::new(doc.clone())?
                        .save(|f| {
                            f.write_all(b"private")?;
                            step(when);
                            Ok(())
                        })
                        .is_ok()
                };
                bytes[offset] = 9;
                let mut current = vec![0; len];
                file.read_exact_at(&mut current, 0)?;
                assert_eq!(current, bytes);
                let ok = !accepted
                    && Metadata::direct(&doc)?.file() == old
                    && fs::read(&doc)? == bytes
                    && dir.read_dir()?.count() == 1 + usize::from(alias)
                    && (!alias || fs::read(&link)? == bytes);
                assert!(changed());
                if ok {
                    // 重新选址才允许用新作业覆盖。别名仍指向刚修改的原稿。
                    assert_eq!(print_while(&doc, || Ok(()))?, Some(1));
                    assert_eq!(fs::read(&doc)?, b"private");
                    assert!(!alias || fs::read(&link)? == bytes);
                    assert_eq!(dir.read_dir()?.count(), 1 + usize::from(alias));
                } else {
                    wrong[i] += 1;
                    eprintln!(
                        "{when} {len} 字节 另名={alias} 交付={accepted} 原句柄={} 正名首字节={:?}",
                        current[offset],
                        fs::read(&doc)?.first()
                    );
                }
                fs::remove_dir_all(dir)?;
            }
        }
    }
    eprintln!("打印开始后、写临时稿时各 12 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 2]);
    Ok(())
}

#[test]
fn directory_over_file() -> io::Result<()> {
    let mut wrong = [0; 4];
    for (i, when) in ["藏起来以后", "拿走以后", "动手以前", "动完手"].into_iter().enumerate() {
        for (len, offset) in SIZES {
            for across in [false, true] {
                let root = tests::empty_folder("mapped-directory");
                let [from, dst] = ["from", "dst"].map(|n| root.join(n));
                fs::create_dir(&from)?;
                fs::write(from.join("note"), "ours")?;
                let dir = if across {
                    fs::create_dir(&dst)?;
                    &dst
                } else {
                    &root
                };
                let [doc, busy, saved] = ["稿.txt", "稿 (2).txt", "稿 (3).txt"].map(|n| dir.join(n));
                fs::write(&busy, b"busy")?;
                let mut bytes = vec![1; len];
                fs::write(&doc, &bytes)?;
                let file = File::options().read(true).write(true).open(&doc)?;
                let old = Metadata::direct(&doc)?.file();
                let source = opened(&from);
                arm(&file, len, when, offset)?;
                let result = rename_to(&source, &doc, true);
                bytes[offset] = 9;
                let mut current = vec![0; len];
                file.read_exact_at(&mut current, 0)?;
                assert_eq!(current, bytes);
                let ok = result.is_ok()
                    && !from.exists()
                    && source.storage().own_name().as_ref() == Some(&doc)
                    && fs::read(doc.join("note"))? == b"ours"
                    && fs::read(&busy)? == b"busy"
                    && dir.read_dir()?.count() == 3
                    && Metadata::direct(&saved)?.file() == old
                    && fs::read(&saved)? == bytes;
                assert!(changed());
                wrong[i] += usize::from(!ok);
                drop(source);
                fs::remove_dir_all(root)?;
            }
        }
    }
    eprintln!("目录覆盖四个时点各 12 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 4]);
    Ok(())
}

// Apple pread(2)。量到上限，旧稿的创建和源目录的复位不计入交付时间。
#[test]
#[ignore = "手动量 64 KiB 旧稿的覆盖时间"]
fn cost() -> io::Result<()> {
    let dir = tests::empty_folder("early-cost");
    let [from, doc] = ["from", "doc"].map(|n| dir.join(n));
    fs::create_dir(&from)?;
    let bytes = vec![1; 65536];
    for print in [false, true] {
        let mut times = vec![];
        for _ in 0..7 {
            let mut total = Duration::ZERO;
            for _ in 0..30 {
                fs::write(&doc, &bytes)?;
                if print {
                    let start = Instant::now();
                    let end = print_while(&doc, || Ok(()))?;
                    total += start.elapsed();
                    assert_eq!(end, Some(1));
                } else {
                    let source = opened(&from);
                    let start = Instant::now();
                    let answer = rename_to(&source, &doc, true);
                    total += start.elapsed();
                    assert_eq!(answer, Ok(()));
                    drop(source);
                    fs::rename(&doc, &from)?;
                }
            }
            times.push(total.as_nanos() / 30);
        }
        times.sort_unstable();
        eprintln!("64 KiB 打印={print} 每次纳秒 {}", times[3]);
    }
    assert_eq!(dir.read_dir()?.count(), 2);
    fs::remove_dir_all(dir)
}

// DOC_INFO_1。两次选址之间改稿，先拒绝旧作业，再让见过新正文的那份交付。
// 两作业各留自己的原文。另名在覆盖后仍能读回修改。
#[test]
fn overlapping_selections() -> io::Result<()> {
    let dir = tests::empty_folder("print-overlap");
    let [doc, link] = ["稿.pdf", "alias"].map(|n| dir.join(n));
    fs::write(&doc, [1, 2, 3])?;
    fs::hard_link(&doc, &link)?;
    let file = File::options().read(true).write(true).open(&link)?;
    let first = Output::new(doc.clone())?;
    arm(&file, 3, "改稿", 1)?;
    step("改稿");
    let second = Output::new(doc.clone())?;
    let failed = first.save(|out| out.write_all(b"first"));
    assert_eq!(failed.err().map(|e| e.kind()), Some(io::ErrorKind::PermissionDenied));
    assert_eq!(fs::read(&doc)?, [1, 9, 3]);
    second.save(|out| out.write_all(b"second"))?;
    assert_eq!(fs::read(&doc)?, b"second");
    assert_eq!(fs::read(&link)?, [1, 9, 3]);
    assert_eq!(dir.read_dir()?.count(), 2);
    assert!(changed());
    fs::remove_dir_all(dir)
}
