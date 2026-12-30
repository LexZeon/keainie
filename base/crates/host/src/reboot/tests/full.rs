// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0321 第 3 条。写满的 APFS 小盘上改名也答没有地方（实测，Apple rename(2) 的 ENOSPC）。
//! 哪一步满了都不能少文件；做不成的留到腾出地方再开门时接着做，不能当成做不成的那种放过去。
use super::*;
use crate::small_disk::SmallDisk;

const LIST: &str = r"\??\C:\old||\??\C:\temp|!\??\C:\app|\??\C:\dir\x|\??\C:\new|\??\C:\last|||";
const BEFORE: &[(&str, &str)] =
    &[("old", "待删"), ("temp", "新版"), ("app", "旧版"), ("dir/x", "搬走"), ("last", "后续")];

fn contents(folder: &Folder) -> Vec<String> {
    let mut all: Vec<_> = tree(&folder.c()).into_values().filter(|text| text != "/").collect();
    all.sort();
    all
}

fn fill_at(disk: &SmallDisk, at: Option<At>) -> io::Result<usize> {
    let home = disk.root().join("home");
    std::fs::create_dir_all(home.join("drive_c"))?;
    let folder = Folder(home);
    let drives = folder.drives();
    put(&folder.c(), BEFORE);
    folder.register(&drives, LIST)?;
    if at.is_none() {
        disk.fill();
    }
    let open = |full: bool| {
        folder.reopen(|registry, _| {
            settle_until(registry, &drives, &folder.0, true, &mut |now| {
                if full && Some(now) == at {
                    disk.fill();
                }
                Ok(())
            })
        })
    };
    let mut failed = 0;
    // 满着连开两回
    for _ in 0..2 {
        failed += usize::from(open(true).is_err());
        let left = contents(&folder);
        for text in ["新版", "搬走"] {
            assert!(left.iter().any(|there| there == text), "{at:?} 少了 {text}：{left:?}");
        }
    }
    disk.empty();
    open(false)?;
    let after = expected(&[("app", "新版"), ("dir", "/"), ("new", "搬走")]);
    assert_eq!(tree(&folder.c()), after, "{at:?}");
    folder.check_finished()?;
    Ok(failed)
}

#[test]
#[ignore = "要建一个小映像、挂上写满，手动跑"]
fn full_disk() -> io::Result<()> {
    let disk = SmallDisk::new("reboot");
    let stops = [
        None,
        Some(At::Copied),
        Some(At::Taken),
        Some(At::Noted(0)),
        Some(At::Moved(0)),
        Some(At::Noted(1)),
        Some(At::Moved(1)),
        Some(At::Noted(2)),
        Some(At::Moved(2)),
        Some(At::Noted(3)),
        Some(At::Moved(3)),
        Some(At::Finished),
    ];
    for at in stops {
        eprintln!("{at:?} 满着没做完 {} 回", fill_at(&disk, at)?);
    }
    Ok(())
}
