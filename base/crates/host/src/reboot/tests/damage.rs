// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0321 第 3、4 条。进度本和盘符表截到任意长、坏任意一处（固定种子），接手时不崩、不动用户后来存的稿。
//! 坏了的进度本留在旁边；坏了的盘符表对不上盘根，剩下的不做。
use super::*;
use std::fs;

/// 平常各喂这么多。2026-12-30 各喂过 1500 份
const ROUNDS: usize = 100;

/// xorshift64*
fn dice(state: &mut u64, below: usize) -> usize {
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    (state.wrapping_mul(0x2545_f491_4f6c_dd1d) % below as u64) as usize
}

fn hurt(bytes: &mut Vec<u8>, seed: &mut u64) -> String {
    let at = dice(seed, bytes.len());
    let to = (at + 1 + dice(seed, 80)).min(bytes.len());
    match dice(seed, 5) {
        0 => {
            bytes[at..to].fill(0);
            format!("{at} 到 {to} 变成零")
        }
        1 => {
            bytes[at..to].iter_mut().for_each(|byte| *byte = dice(seed, 256) as u8);
            format!("{at} 到 {to} 乱写")
        }
        2 => {
            bytes.truncate(at);
            format!("截到 {at}")
        }
        _ => {
            let bit = dice(seed, 8);
            bytes[at] ^= 1 << bit;
            format!("{at} 第 {bit} 位")
        }
    }
}

fn damaged(list: &str, cut: At, name: &str, old: bool, seed: u64) -> io::Result<()> {
    let folder = Folder::new("damaged");
    let (c, drives) = (folder.c(), folder.drives());
    put(&c, &[("temp", "新版"), ("doc", "旧版"), ("last", "后续")]);
    folder.register(&drives, list)?;
    if old {
        first_version(&folder, &drives)?;
    }
    folder.interrupt(&drives, cut)?;
    let later = [("temp", "后来的甲"), ("doc", "后来的乙")];
    let (book, table) = (fs::read(folder.0.join(BOOK))?, fs::read(folder.0.join(DRIVES))?);
    let (mut seed, mut wrong) = (seed, Vec::new());
    for _ in 0..ROUNDS {
        put(&c, &later);
        put(&c, &[("last", "后续")]);
        fs::write(folder.0.join(BOOK), &book)?;
        fs::write(folder.0.join(DRIVES), &table)?;
        let mut bytes = if name == BOOK { book.clone() } else { table.clone() };
        let what = hurt(&mut bytes, &mut seed);
        // 最后一格整个变成零的，和还没写到那里一模一样，认不出。写进度是先落盘再动手，断电断不成这样
        if name == BOOK && reboot::read(&bytes).is_some() {
            continue;
        }
        fs::write(folder.0.join(name), &bytes)?;
        folder.resume(&drives, false)?;
        let mut left = tree(&c);
        left.remove("last");
        let aside = fs::read_dir(&folder.0)?.filter_map(Result::ok).map(|one| one.file_name().into_string().unwrap());
        let aside: Vec<_> = aside.filter(|one| one.starts_with("reboot.")).collect();
        if left != expected(&later) || (name == BOOK && !aside.contains(&"reboot.broken".to_owned())) {
            wrong.push(format!("{what}：{left:?} {aside:?}"));
        }
        for one in aside {
            fs::remove_file(folder.0.join(one))?;
        }
    }
    assert!(wrong.is_empty(), "{cut:?} {name} 旧版={old}：{} 份不对：{:#?}", wrong.len(), &wrong[..wrong.len().min(6)]);
    Ok(())
}

const DELETES: &str = r"\??\C:\doc||\??\C:\temp||\??\C:\last|||";
const REPLACEMENT: &str = r"\??\C:\doc||\??\C:\temp|\??\C:\doc|\??\C:\last|||";

#[test]
fn a_damaged_book() -> io::Result<()> {
    damaged(DELETES, At::Moved(1), BOOK, false, 0x4b4e_0011)?;
    damaged(REPLACEMENT, At::Moved(1), BOOK, false, 0x4b4e_0012)?;
    damaged(REPLACEMENT, At::Noted(2), BOOK, false, 0x4b4e_0013)
}

#[test]
fn a_damaged_book_of_the_first_version() -> io::Result<()> {
    damaged(DELETES, At::Moved(1), BOOK, true, 0x4b4e_0014)
}

#[test]
fn a_damaged_table() -> io::Result<()> {
    damaged(DELETES, At::Moved(1), DRIVES, false, 0x4b4e_0015)?;
    damaged(REPLACEMENT, At::Noted(2), DRIVES, false, 0x4b4e_0016)
}
