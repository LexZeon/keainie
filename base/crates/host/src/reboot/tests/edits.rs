// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 reboot.c 的删、改名、准盖掉，ADR 0321 第 3、4 条。
//! 在临时盘记好进度后改稿。一次直接做，一次重开账本接手，后续删除都要照办。
use super::*;
use std::fs;

const REPLACE: &str = r"\??\C:\temp|!\??\C:\app|\??\C:\last|||";
const DELETE_ONE: &str = r"\??\C:\temp||\??\C:\last|||";

#[derive(Debug, Clone, Copy)]
enum Edit {
    Rewrite,
    Alias,
    Short,
    Replace,
    Create,
    Remove,
}

/// 只在第一笔记好后改一次。用改完当时的整盘作对照，只扣掉后面要删的 last。
fn after_note(
    folder: &Folder,
    list: &str,
    resume: bool,
    mut edit: impl FnMut() -> io::Result<()>,
) -> io::Result<BTreeMap<String, String>> {
    let drives = folder.drives();
    folder.register(&drives, list)?;
    let mut before = BTreeMap::new();
    let mut change = || -> io::Result<()> {
        edit()?;
        before = tree(&folder.c());
        assert!(before.remove("last").is_some());
        Ok(())
    };
    if resume {
        folder.interrupt(&drives, At::Noted(0))?;
        change()?;
        assert!(folder.resume(&drives, false)?);
    } else {
        assert!(folder.reopen(|registry, _| {
            settle_until(registry, &drives, &folder.0, true, &mut |at| {
                if at == At::Noted(0) {
                    change()?;
                }
                Ok(())
            })
        })?);
    }
    folder.check_finished()?;
    Ok(before)
}

fn changed(list: &str, name: &str, edits: &[Edit]) -> io::Result<()> {
    let mut wrong = 0;
    for edit in edits {
        for resume in [false, true] {
            let folder = Folder::new("late-edit");
            let c = folder.c();
            put(&c, &[("temp", "新版"), ("last", "后续")]);
            if !matches!(edit, Edit::Create) {
                put(&c, &[("app", "旧版")]);
            }
            let path = c.join(name);
            let alias = c.join("另一名");
            if matches!(edit, Edit::Alias) {
                fs::hard_link(&path, &alias)?;
            }
            let before = after_note(&folder, list, resume, || {
                match edit {
                    Edit::Rewrite | Edit::Alias => {
                        // Apple pwrite(2)、futimens(2)：原地等长改写，恢复修改时间。
                        let via = if matches!(edit, Edit::Alias) { &alias } else { &path };
                        let f = File::options().write(true).open(via)?;
                        let time = f.metadata()?.modified()?;
                        f.write_all_at("用户".as_bytes(), 0)?;
                        f.set_modified(time)?;
                    }
                    Edit::Short => File::options().write(true).open(&path)?.set_len(0)?,
                    Edit::Replace => {
                        fs::rename(&path, c.join("留底"))?;
                        fs::write(&path, "用户")?;
                    }
                    Edit::Create => fs::write(&path, "用户")?,
                    Edit::Remove => fs::remove_file(&path)?,
                }
                Ok(())
            })?;
            let after = tree(&c);
            if before != after {
                wrong += 1;
                eprintln!("{name} {edit:?} 接手={resume} 应留 {before:?} 实得 {after:?}");
            }
        }
    }
    eprintln!("{name} 共 {} 组，错 {wrong} 组", edits.len() * 2);
    assert_eq!(wrong, 0);
    Ok(())
}

const WRITES: &[Edit] = &[Edit::Rewrite, Edit::Alias, Edit::Short];

#[test]
fn delete_edited() -> io::Result<()> {
    changed(DELETE_ONE, "temp", WRITES)
}

#[test]
fn move_edited() -> io::Result<()> {
    changed(REPLACE, "temp", WRITES)
}

#[test]
fn cover_edited() -> io::Result<()> {
    changed(REPLACE, "app", WRITES)
}

#[test]
fn cover_changed_name() -> io::Result<()> {
    changed(REPLACE, "app", &[Edit::Replace, Edit::Create, Edit::Remove])
}

/// 以前的版本记两端的样子时不带正文。它记到一半没了，这一版接手：没人动过的照删，改过的留着
#[test]
fn noted_by_an_earlier_version() -> io::Result<()> {
    for edited in [false, true] {
        let folder = Folder::new("earlier-note");
        let (c, drives) = (folder.c(), folder.drives());
        put(&c, &[("temp", "新版"), ("last", "后续")]);
        folder.register(&drives, DELETE_ONE)?;
        first_version(&folder, &drives)?;
        folder.interrupt(&drives, At::Noted(0))?;
        let path = folder.0.join(BOOK);
        let bytes = fs::read(&path)?;
        let book = reboot::read(&bytes).unwrap();
        let found = files::find_itself(&drives, no_links(&parse(&wide(r"\??\C:\temp")).unwrap())).unwrap();
        let stat = revision(&found, None).unwrap().stat;
        let mut note = book.last.unwrap();
        assert_ne!(note.revision.replace(stat), Some(stat));
        File::options().write(true).open(&path)?.write_all_at(&reboot::note(note), (book.end - book.step) as u64)?;
        if edited {
            fs::write(c.join("temp"), "用户")?;
        }
        assert!(folder.resume(&drives, false)?);
        let left = if edited { expected(&[("temp", "用户")]) } else { expected(&[]) };
        assert_eq!(tree(&c), left, "改过={edited}");
    }
    Ok(())
}

#[test]
#[ignore = "单独量一批正常覆盖和删除"]
fn cost_of_changes() -> io::Result<()> {
    let mut times = vec![];
    for _ in 0..7 {
        let folder = Folder::new("edit-cost");
        let (registry, drives, c) = (registry(), folder.drives(), folder.c());
        let mut list = String::new();
        for n in 0..32 {
            for name in ["temp", "app", "last"] {
                fs::write(c.join(format!("{name}{n}")), name)?;
            }
            list.push_str(&format!(r"\??\C:\temp{n}|!\??\C:\app{n}|\??\C:\last{n}||"));
        }
        list.push('|');
        ask(&registry, &folder, &drives, &list);
        let start = std::time::Instant::now();
        assert!(settle_until(&registry, &drives, &folder.0, true, &mut |_| Ok(()))?);
        times.push(start.elapsed().as_micros());
        assert_eq!(tree(&c).len(), 32);
        for n in 0..32 {
            assert_eq!(fs::read(c.join(format!("app{n}")))?, b"temp");
        }
    }
    times.sort_unstable();
    eprintln!("覆盖和删除各 32 件中位 {} 微秒，{times:?}", times[3]);
    Ok(())
}

/// Apple link(2)、rename(2)：同一卷另一个目录里预先摆好同名硬链接。
/// 只搬目录，文件本身的号、长度和时间都没动。原来空的目标目录也不能借用。
#[test]
fn same_file_in_another_directory() -> io::Result<()> {
    for (name, list) in [
        (Some("temp"), r"\??\C:\dir\temp||\??\C:\last|||"),
        (Some("app"), r"\??\C:\temp|!\??\C:\dir\app|\??\C:\last|||"),
        (None, r"\??\C:\temp|\??\C:\dir\app|\??\C:\last|||"),
    ] {
        for resume in [false, true] {
            let folder = Folder::new("late-directory");
            let c = folder.c();
            put(&c, &[("temp", "新版"), ("last", "后续")]);
            let (dir, other) = (c.join("dir"), c.join("other"));
            fs::create_dir(&dir)?;
            fs::create_dir(&other)?;
            if let Some(name) = name {
                fs::write(dir.join(name), "原稿")?;
                fs::hard_link(dir.join(name), other.join(name))?;
            }
            let before = after_note(&folder, list, resume, || {
                fs::rename(&dir, c.join("saved"))?;
                fs::rename(&other, &dir)?;
                Ok(())
            })?;
            assert_eq!(tree(&c), before, "{name:?} 接手={resume}");
        }
    }
    Ok(())
}

/// ADR 0321 第 3 条：接手两次仍按第一回的稿判断。已经跳过的那一件不回头做，
/// 同一目录添文件不妨碍后一件，之后重新登记的覆盖可以做。
#[test]
fn repeated_resume_and_new_registration() -> io::Result<()> {
    let folder = Folder::new("repeat-edit");
    let (c, drives) = (folder.c(), folder.drives());
    put(&c, &[("temp", "新版"), ("app", "旧版"), ("last", "后续")]);
    folder.register(&drives, REPLACE)?;
    folder.interrupt(&drives, At::Noted(0))?;
    fs::write(c.join("app"), "用户")?;
    folder.interrupt(&drives, At::Noted(1))?;
    assert_eq!(tree(&c), expected(&[("app", "用户"), ("temp", "新版"), ("last", "后续")]));
    fs::write(c.join("旁边"), "无关")?;
    assert!(folder.resume(&drives, false)?);
    assert_eq!(tree(&c), expected(&[("app", "用户"), ("temp", "新版"), ("旁边", "无关")]));
    folder.check_finished()?;
    folder.register(&drives, REPLACE)?;
    assert!(folder.resume(&drives, true)?);
    assert_eq!(tree(&c), expected(&[("app", "新版"), ("旁边", "无关")]));
    folder.check_finished()
}

/// ADR 0321 旧进度没有两端状态。仍按源件身份接手，下一件开始记新格式。
#[test]
fn legacy_then_current() -> io::Result<()> {
    let folder = Folder::new("legacy-edits");
    let (c, drives) = (folder.c(), folder.drives());
    put(&c, &[("temp", "新版"), ("app", "旧版"), ("last", "后续")]);
    folder.register(&drives, REPLACE)?;
    let path = folder.0.join(BOOK);
    let mut data = first_version(&folder, &drives)?;
    let source = files::Metadata::direct(&c.join("temp"))?;
    let old = Note { at: 0, who: Some(who(&source)), revision: None };
    data.extend(reboot::note(old));
    fs::write(&path, &data)?;
    folder.interrupt(&drives, At::Noted(1))?;
    let mixed = fs::read(&path)?;
    assert!(mixed.starts_with(&data));
    assert!(reboot::read(&mixed).and_then(|book| book.last?.revision).is_some());
    fs::write(c.join("last"), "新稿")?;
    assert!(!folder.resume(&drives, false)?);
    assert_eq!(tree(&c), expected(&[("app", "新版"), ("last", "新稿")]));
    folder.check_finished()
}
