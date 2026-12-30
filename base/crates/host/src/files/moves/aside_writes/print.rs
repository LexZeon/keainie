// SPDX-License-Identifier: LGPL-2.1-or-later
//! DOC_INFO_1、EndDocPrinter、Apple pwrite(2)、rename(2)。虚拟作业从选址到结束，
//! 只在本线程指定的一步写旧稿。共享检查后还来得及停，覆盖后只能从旧描述符留副本。
use super::*;
use crate::print::tests::print_while;

pub(super) fn check(when: &'static str, edit: Edit, other: Other, moved: bool) -> io::Result<bool> {
    let root = tests::empty_folder(&format!("print-writes-{when}"));
    let [dst, neighbor, away, alias] = ["dst", "other", "moved", "alias"].map(|n| root.join(n));
    fs::create_dir(&dst)?;
    fs::create_dir(&neighbor)?;
    let doc = dst.join("稿.pdf");
    fs::write(neighbor.join("稿.pdf"), "neighbor")?;
    fs::write(&doc, "old")?;
    fs::write(dst.join("稿 (2).pdf"), "busy")?;
    let name = if matches!(other, Other::None) {
        &doc
    } else {
        fs::hard_link(&doc, &alias)?;
        &alias
    };
    let old = Metadata::direct(&doc)?.file();
    let file = File::options().read(true).write(true).open(name)?;
    let end = print_while(&doc, || {
        if moved {
            parent_tests::MOVE.set(Some(dst.clone()));
        }
        NEXT.set(Some(Writer {
            when,
            file,
            edit,
            alias: matches!(other, Other::Removed).then(|| alias.clone()),
            block: None,
        }));
        Ok(())
    })?;
    RESULT.take().ok_or(io::ErrorKind::InvalidData)??;
    let written = match edit {
        Edit::Read => "old",
        Edit::Rewrite | Edit::RestoreTime => "new",
        Edit::Append => "old+",
        Edit::Shorten => "o",
    };
    let changed = !matches!(edit, Edit::Read);
    let refuse = (when == "查完共享" || when == "读过首块") && (changed || matches!(other, Other::Removed));
    let stays = matches!(other, Other::Stays);
    let copy = !refuse && changed && !stays;
    let (dir, untouched) = if moved { (&away, &dst) } else { (&dst, &neighbor) };
    let target = dir.join("稿.pdf");
    let saved = dir.join("稿 (3).pdf");
    let body = fs::read_to_string(&saved).ok();
    let current = fs::read_to_string(&target)?;
    let ok = end == (!refuse).then_some(1)
        && current == if refuse { written } else { "private" }
        && (Metadata::direct(&target)?.file() == old) == refuse
        && fs::read(dir.join("稿 (2).pdf"))? == b"busy"
        && body.as_deref() == copy.then_some(written)
        && (!copy || Metadata::direct(&saved)?.file() != old)
        && fs::read_to_string(&alias).ok().as_deref() == stays.then_some(written)
        && dir.read_dir()?.count() == 2 + usize::from(copy)
        && fs::read(untouched.join("稿.pdf"))? == b"neighbor"
        && untouched.read_dir()?.count() == 1;
    if !ok {
        eprintln!("{when} {edit:?} 另名={other:?} 换目录={moved} 结束={end:?} 正名={current} 副本={body:?}");
    }
    fs::remove_dir_all(root)?;
    Ok(ok)
}

fn cases(when: &'static str) -> io::Result<()> {
    let mut wrong = 0;
    let mut count = 0;
    for edit in [Edit::Read, Edit::Rewrite, Edit::RestoreTime, Edit::Append, Edit::Shorten] {
        for other in [Other::None, Other::Stays, Other::Removed] {
            for moved in [false, true] {
                if moved && when == "查完共享" {
                    continue;
                }
                count += 1;
                wrong += usize::from(!check(when, edit, other, moved)?);
            }
        }
    }
    eprintln!("打印{when} 共 {count} 组，错 {wrong} 组");
    assert_eq!(wrong, 0);
    Ok(())
}

#[test]
fn after_sharing() -> io::Result<()> {
    cases("查完共享")
}

#[test]
fn before_rename() -> io::Result<()> {
    cases("覆盖前")
}

#[test]
fn after_rename() -> io::Result<()> {
    cases("覆盖后")
}

#[test]
#[ignore = "手动量虚拟作业从选址到覆盖的时间"]
fn cost() -> io::Result<()> {
    let root = tests::empty_folder("print-cost");
    let doc = root.join("out.pdf");
    fs::write(&doc, "old")?;
    let mut times = vec![];
    for _ in 0..7 {
        let start = Instant::now();
        for _ in 0..60 {
            assert_eq!(print_while(&doc, || Ok(()))?, Some(1));
        }
        times.push(start.elapsed().as_nanos() / 60);
    }
    times.sort_unstable();
    eprintln!("虚拟打印覆盖 每次纳秒 {times:?}");
    fs::remove_dir_all(root)
}

// Apple openat(2)、clonefile(2)。只有写权限仍可覆盖，只有读权限不能覆盖。
// 另一个硬链接保留旧稿的权限和内容。不能为克隆副本给旧稿加权限。
#[test]
fn output_permissions() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let root = tests::empty_folder("print-permissions");
    for mode in [0o200, 0o400, 0o600] {
        let doc = root.join("out");
        let alias = root.join("alias");
        fs::write(&doc, "old")?;
        fs::hard_link(&doc, &alias)?;
        fs::set_permissions(&alias, fs::Permissions::from_mode(mode))?;
        let end = print_while(&doc, || Ok(()))?;
        assert_eq!(end, (mode != 0o400).then_some(1));
        assert_eq!(alias.metadata()?.permissions().mode() & 0o777, mode);
        fs::set_permissions(&alias, fs::Permissions::from_mode(0o600))?;
        assert_eq!(fs::read(&alias)?, b"old");
        assert_eq!(fs::read_to_string(&doc)?, if mode == 0o400 { "old" } else { "private" });
        fs::remove_file(doc)?;
        fs::remove_file(alias)?;
        assert_eq!(root.read_dir()?.count(), 0);
    }
    fs::remove_dir(root)
}

// Apple rename(2)、DOC_INFO_1。上一次的旧稿被改，结束失败后应能重新选中它。
// 撤销后也不应残留隐藏稿。
#[test]
fn retry_after_edit() -> io::Result<()> {
    let root = tests::empty_folder("print-retry");
    let doc = root.join("out.pdf");
    fs::write(&doc, "old")?;
    for _ in 0..3 {
        let file = File::options().write(true).open(&doc)?;
        NEXT.set(Some(Writer { when: "查完共享", file, edit: Edit::RestoreTime, alias: None, block: None }));
        assert_eq!(print_while(&doc, || Ok(()))?, None);
        RESULT.take().ok_or(io::ErrorKind::InvalidData)??;
        assert_eq!(fs::read(&doc)?, b"new");
        assert_eq!(root.read_dir()?.count(), 1);
        assert_eq!(print_while(&doc, || Ok(()))?, Some(1));
        assert_eq!(fs::read(&doc)?, b"private");
        assert_eq!(root.read_dir()?.count(), 1);
        fs::write(&doc, "old")?;
    }
    fs::remove_dir_all(root)
}
