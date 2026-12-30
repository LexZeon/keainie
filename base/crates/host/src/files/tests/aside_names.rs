// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025，NtQueryDirectoryFile/c63_exact、c63_chain。列目录要交回原名。
//! 只有 unused_beside 能写出的名字才可能是删到一半留下的。

use super::*;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::MetadataExt;

#[test]
fn lookalikes_belong_to_the_user() {
    let mut mistaken = Vec::new();
    for fields in [
        "0-ab-1",
        "01-ab-1",
        "1-0ab-1",
        "1-ab-01",
        "1-ab-18446744073709551616",
        "2147483648-ab-1",
        "1-100000000000000000000000000000000-1",
        "1-AB-1",
        "+1-ab-1",
        "1-ab-+1",
    ] {
        for tail in ["", "-正文.txt"] {
            let name = format!(".keainie-{fields}{tail}.tmp");
            if is_aside(name.as_ref()) || is_aside(format!("._{name}").as_ref()) || own_name_of(name.as_ref()).is_some()
            {
                mistaken.push(name);
            }
        }
    }
    assert!(mistaken.is_empty(), "{mistaken:?}");
    for tail in ["", ".", ".."] {
        let name = format!(".keainie-1-ab-1-{tail}.tmp");
        assert!(!is_aside(name.as_ref()), "{name}");
    }
}

// Apple renameatx_np(2) 的 RENAME_EXCL。原名已有人用，旧稿留在旁边。
// 没记原名的和伴随项也不能自行认领一个空名。
#[test]
fn recovery_leaves_conflicts_and_companions_alone() -> io::Result<()> {
    let dir = empty_folder("aside-conflicts");
    let pid = std::process::id();
    let kept = [
        format!(".keainie-{pid}-ab-1-现稿.tmp"),
        format!(".keainie-{pid}-ab-2.tmp"),
        format!("._.keainie-{pid}-ab-3-空名.tmp"),
    ];
    fs::write(dir.join("现稿"), "新")?;
    for name in &kept {
        fs::write(dir.join(name), name)?;
    }
    let folder = fs::File::open(&dir)?;
    for name in &kept {
        let item = moves::temporary(name.as_ref()).ok_or(io::ErrorKind::InvalidData)?;
        assert_eq!(moves::put_back(folder.as_fd(), item), moves::Leftover::Stays);
        assert_eq!(fs::read_to_string(dir.join(name))?, *name);
    }
    assert_eq!(fs::read_to_string(dir.join("现稿"))?, "新");
    assert!(!dir.join("空名").try_exists()?);
    fs::remove_dir_all(dir)
}

#[test]
fn original_and_companion_are_distinct() {
    for fields in ["1-0-0".to_owned(), format!("{}-{:x}-{}", i32::MAX, u128::MAX, u64::MAX)] {
        for original in ["-最终-2.tmp", "._说明", "0"] {
            let name = format!(".keainie-{fields}-{original}.tmp");
            let companion = format!("._{name}");
            assert!(is_aside(name.as_ref()) && is_aside(companion.as_ref()));
            assert_eq!(own_name_of(name.as_ref()), Some(OsStr::new(original)));
            assert_eq!(own_name_of(companion.as_ref()), None);
        }
    }
}

// 用自己的进程号和早于本进程的时间，模拟进程号已重用。只列一次也不能把用户文件改名。
#[test]
fn listing_keeps_lookalikes_and_recovers_only_ours() -> io::Result<()> {
    let dir = empty_folder("aside-names");
    let pid = std::process::id();
    let user = [
        format!(".keainie-0{pid}-ab-1-甲.txt.tmp"),
        format!(".keainie-{pid}-0ab-2-乙.txt.tmp"),
        format!(".keainie-{pid}-ab-03-丙.txt.tmp"),
        format!(".keainie-{pid}-ab-18446744073709551616-丁.txt.tmp"),
    ];
    for name in &user {
        fs::write(dir.join(name), name)?;
    }
    let old = dir.join(format!(".keainie-{pid}-ab-4-旧稿.txt.tmp"));
    fs::write(&old, "原件")?;
    let number = old.metadata()?.ino();
    let busy = moves::unused_beside(&dir.join("未完.txt"), true)?;
    fs::write(&busy, "进行中")?;
    let folder = wrap(fs::File::open(&dir)?.into(), false)?;
    let names = |pattern: &str| -> io::Result<Vec<String>> {
        let mask = matching(pattern);
        let entries =
            folder.storage().entries(&Filter::from_upper(&mask)).map_err(|s| io::Error::other(format!("{s:?}")))?;
        let mut names: Vec<_> = entries.iter().map(|e| String::from_utf16_lossy(&e.name)).collect();
        names.sort();
        Ok(names)
    };
    let mut expected = user.to_vec();
    expected.sort();
    assert_eq!(names("*.TMP")?, expected);
    assert_eq!(names("*.TXT")?, ["旧稿.txt"]);
    assert_eq!(names("*.TMP")?, expected);
    for name in user {
        assert_eq!(fs::read_to_string(dir.join(&name))?, name);
    }
    assert_eq!(fs::read_to_string(busy)?, "进行中");
    let restored = dir.join("旧稿.txt");
    assert_eq!(restored.metadata()?.ino(), number);
    assert_eq!(fs::read_to_string(restored)?, "原件");
    assert!(!old.try_exists()?);
    drop(folder);
    fs::remove_dir_all(dir)
}

// Server 2025 的 Swap/a_thread/list、Swap/a_process/list。目录换位后仍按打开的那一份列。
// 用同一线程定下换位时刻，临时名在两边都存在，正文和文件号不同。
thread_local! {
    pub(in crate::files) static SWAP: std::cell::Cell<Option<std::path::PathBuf>> = const { std::cell::Cell::new(None) };
}

pub(in crate::files) fn swap(root: &std::path::Path) -> io::Result<()> {
    fs::rename(root.join("目录"), root.join("移走"))?;
    fs::rename(root.join("邻居"), root.join("目录"))
}

#[derive(Debug, PartialEq)]
enum Item {
    Draft,
    Holding,
    Link,
}

fn moved_folder(item: Item) -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let root = empty_folder(&format!("list-moved-{item:?}"));
    let [here, other, away] = ["目录", "邻居", "移走"].map(|name| root.join(name));
    fs::create_dir(&here)?;
    fs::create_dir(&other)?;
    let name = if item == Item::Link {
        "入口.tmp".to_string()
    } else {
        format!(".keainie-{}-ab-1-原稿.txt.tmp", std::process::id())
    };
    let at = here.join(&name);
    let neighbor = other.join(&name);
    match item {
        Item::Draft => {
            fs::write(&at, "原件")?;
            fs::write(&neighbor, "邻件")?;
        }
        Item::Holding => {
            symlink(moves::held_link("缺件"), &at)?;
            symlink(moves::held_link("邻件"), &neighbor)?;
        }
        Item::Link => {
            symlink("缺件", &at)?;
            symlink(moves::held_link("邻件"), &neighbor)?;
        }
    }
    let own = at.symlink_metadata()?.ino();
    let beside = neighbor.symlink_metadata()?.ino();
    let folder = wrap(fs::File::open(&here)?.into(), false)?;
    SWAP.set(Some(root.clone()));
    let entries = folder
        .storage()
        .entries(&Filter::from_upper(&matching("*.TMP")))
        .map_err(|s| io::Error::other(format!("{s:?}")))?;
    drop(folder);
    let seen: Vec<_> = entries.into_iter().map(|e| (String::from_utf16_lossy(&e.name), e.id)).collect();
    let kept = here.join(&name);
    let intact = kept.symlink_metadata().is_ok_and(|m| m.ino() == beside);
    let restored = away.join("原稿.txt");
    let recovered = restored.symlink_metadata().is_ok_and(|m| m.ino() == own);
    let left = away.join(&name).symlink_metadata().is_ok();
    assert!(intact, "{item:?} 邻居原名消失，邻居改成原稿={:?}", fs::read_to_string(here.join("原稿.txt")).ok());
    assert!(!here.join("原稿.txt").try_exists()?);
    if item == Item::Draft {
        assert_eq!(fs::read_to_string(kept)?, "邻件");
        assert_eq!(fs::read_to_string(restored)?, "原件");
    } else {
        assert_eq!(fs::read_link(kept)?.as_os_str(), OsStr::new(&moves::held_link("邻件")));
    }
    assert_eq!(recovered, item == Item::Draft);
    assert_eq!(left, item == Item::Link);
    if item == Item::Link {
        assert_eq!(seen, [(name, u128::from(own))]);
    } else {
        assert!(seen.is_empty(), "{seen:?}");
    }
    fs::remove_dir_all(root)
}

#[test]
fn listing_restores_in_the_open_folder() -> io::Result<()> {
    moved_folder(Item::Draft)
}

#[test]
fn listing_clears_only_its_own_temporary_link() -> io::Result<()> {
    moved_folder(Item::Holding)
}

#[test]
fn listing_keeps_a_link_despite_a_neighbor_holding_the_same_name() -> io::Result<()> {
    moved_folder(Item::Link)
}

// Server 2025，NtQueryDirectoryFile/c63_exact、Linkroot/itself_empty_attributes、file_link_empty_attributes。
// 占位开头后面接的是用户自己写的相对路径。即使能走到同一文件，也要列链接本身，不能收走。
#[test]
fn holding_prefix_listing_keeps_user_links() -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let dir = empty_folder("holding-list");
    fs::create_dir(dir.join("d"))?;
    fs::write(dir.join("稿"), "正文")?;
    let mut expected = Vec::new();
    let mut links = Vec::new();
    for (i, (tail, attr)) in
        [("", 0x410), ("d/", 0x410), ("./稿", 0x400), ("d/../稿", 0x400), ("d//缺", 0x400)].into_iter().enumerate()
    {
        let name = format!("入口{i}.lnk");
        let at = dir.join(&name);
        let text = moves::held_link(tail);
        symlink(&text, &at)?;
        expected.push((name, u128::from(at.symlink_metadata()?.ino()), attr));
        links.push((at, text));
    }
    let folder = wrap(fs::File::open(&dir)?.into(), false)?;
    let entries = folder
        .storage()
        .entries(&Filter::from_upper(&matching("*.LNK")))
        .map_err(|s| io::Error::other(format!("{s:?}")))?;
    drop(folder);
    let mut seen: Vec<_> =
        entries.into_iter().map(|e| (String::from_utf16_lossy(&e.name), e.id, e.attributes & 0x410)).collect();
    seen.sort();
    let kept =
        links.iter().filter(|(at, text)| fs::read_link(at).is_ok_and(|p| p.as_os_str() == text.as_str())).count();
    let body = fs::read_to_string(dir.join("稿"))?;
    fs::remove_dir_all(dir)?;
    assert_eq!((seen, kept, body), (expected, links.len(), "正文".into()));
    Ok(())
}

// Server 2025，Linkroot/followed_open、whole_last_attributes。跟过去或只问链接，不能改变原件。
#[test]
fn holding_prefix_lookup_preserves_both_names() -> io::Result<()> {
    let (root, drives) = given("holding-find");
    let mut answers = Vec::new();
    for (name, follow) in [("one", true), ("two", false)] {
        let path = dos(&format!(r"D:\{name}"));
        let at = root.join("game").join(name);
        let target = root.join("game/in/a.txt");
        std::os::unix::fs::symlink(moves::held_link("in//a.txt"), &at)?;
        let link = at.symlink_metadata()?.ino();
        let wanted = if follow { target.metadata()?.ino() } else { link };
        let found = if follow { find(&drives, &path) } else { find_itself(&drives, &path) };
        let right = found.is_ok_and(|f| f.symlink != follow && f.metadata.ino() == wanted);
        answers.push((right, at.symlink_metadata().is_ok_and(|m| m.ino() == link)));
        assert_eq!(fs::read(&target)?, b"inside");
    }
    fs::remove_dir_all(root)?;
    assert_eq!(answers, [(true, true); 2]);
    Ok(())
}
