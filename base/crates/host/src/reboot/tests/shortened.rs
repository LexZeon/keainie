// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 reboot.c 的删除和准盖掉，ADR 0321 第 3 条。文件已经换完，进度本再截短任意长（Apple ftruncate(2)）。
//! 接手时认不出做到哪，就不能从更早的一件重做：那些名字上可能是用户后来存的稿。
use super::*;
use std::fs;

fn after(list: &str, cut: At) -> io::Result<()> {
    let folder = Folder::new("shortened");
    let (c, drives) = (folder.c(), folder.drives());
    put(&c, &[("temp", "新版"), ("doc", "旧版"), ("last", "后续")]);
    folder.register(&drives, list)?;
    folder.interrupt(&drives, cut)?;
    // 做过的那几件，名字上都换成用户后来存的
    let later = [("temp", "后来的甲"), ("doc", "后来的乙")];
    let path = folder.0.join(BOOK);
    let whole = fs::read(&path)?;
    let mut wrong = Vec::new();
    for len in 0..whole.len() {
        put(&c, &later);
        put(&c, &[("last", "后续")]);
        fs::write(&path, &whole[..len])?;
        folder.resume(&drives, false)?;
        let mut left = tree(&c);
        left.remove("last"); // 还没做的这一件，做了、留着都行
        if left != expected(&later) {
            wrong.push(len);
        }
        for name in [BOOK, "reboot.broken"] {
            let _ = fs::remove_file(folder.0.join(name));
        }
        // 每回都从同一张盘符表接
        fs::write(folder.0.join(DRIVES), marks(&drives))?;
    }
    eprintln!("{cut:?} 截到 {} 种长度，动了用户后来的稿 {} 种：{wrong:?}", whole.len(), wrong.len());
    assert!(wrong.is_empty());
    Ok(())
}

fn marks(drives: &Drives) -> Vec<u8> {
    [MARK, &Root::find(drives, b'C').unwrap().line(b'C')].concat()
}

#[test]
fn after_deletes() -> io::Result<()> {
    let list = r"\??\C:\doc||\??\C:\temp||\??\C:\last|||";
    after(list, At::Moved(0))?;
    after(list, At::Moved(1))
}

#[test]
fn after_a_replacement() -> io::Result<()> {
    let list = r"\??\C:\doc||\??\C:\temp|\??\C:\doc|\??\C:\last|||";
    after(list, At::Moved(1))?;
    after(list, At::Noted(2))
}
