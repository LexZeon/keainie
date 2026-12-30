// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真机 dragreal、drives 和 ADR 0327。只在另起的假家里建盘，逐项比对悬停、松手和再打开的名字。
use super::super::content::Content;
use super::fixture::Result;
use super::*;
use base_nt::clipboard::convert::{from_drop, to_drop, Dropped};
use std::fs;
use std::os::unix::fs::symlink;

fn isolated(name: &str, check: fn(&Path, &Drives, &Path) -> Result) -> Result {
    fixture::run(&format!("calls::file_drop::paths::nested::{name}"), None, |root, c, links| {
        let drives = Drives::default();
        drives.give(c.to_owned(), links.to_owned());
        check(root, &drives, links)
    })
}

#[test]
fn project_last() -> Result {
    isolated("project_last", |root, drives, links| {
        let project = root.join("项目");
        let mut paths = Vec::new();
        let mut expected = Vec::new();
        for i in (0..20).rev() {
            let dir = project.join(format!("图{i}")).join("素材");
            fs::create_dir_all(&dir)?;
            let file = dir.join("一😀.png");
            fs::write(&file, [i])?;
            paths.push(file);
            expected.push(format!(r"Y:\图{i}\素材\一😀.png"));
        }
        paths.push(project.clone());
        expected.push(r"Y:\".into());
        let drag = Content::default();
        let plan = drag.plan(drives, &paths).ok_or("二十一项没拿到文件表")?;
        assert_eq!(plan.names, expected);
        let Some(Dropped::Wide(names)) = from_drop(&to_drop(&plan.names)) else { return Err("缺文件表".into()) };
        assert_eq!(names, expected.iter().map(|s| s.encode_utf16().collect::<Vec<_>>()).collect::<Vec<_>>());
        assert_eq!(fs::read_dir(links)?.count(), 0);
        let next = drag.plan(drives, &paths).ok_or("悬停重算失败")?;
        assert!(next == plan && next.commit(drives));
        assert_eq!(fs::read_link(links.join("y:"))?, project);
        assert_eq!(fs::read_dir(links)?.count(), 1);
        let again = Plan::new(drives, &paths).ok_or("重开失败")?;
        assert!(again.add.is_empty() && again.commit(drives));
        assert_eq!(again.names, expected);
        Ok(())
    })
}

#[test]
fn panel_siblings() -> Result {
    isolated("panel_siblings", |root, drives, links| {
        let project = root.join("资料");
        let child = project.join("图");
        let other = root.join("资料库");
        fs::create_dir_all(&child)?;
        fs::create_dir(&other)?;
        let files = [child.join("b"), other.join("c"), project.join("a"), child.join("b")];
        for file in &files {
            fs::write(file, [])?;
        }
        let originals = files.iter().map(|p| Original::for_panel(p)).collect::<Option<Vec<_>>>().ok_or("缺原件")?;
        let plan = Plan::for_panel(drives, &files, &originals).ok_or("没分盘")?;
        assert_eq!(plan.names, [r"Y:\图\b", r"X:\c", r"Y:\a", r"Y:\图\b"]);
        assert!(plan.commit(drives));
        assert_eq!(fs::read_dir(links)?.count(), 2);
        assert_eq!(fs::read_link(links.join("y:"))?, project);
        assert_eq!(fs::read_link(links.join("x:"))?, other);
        Ok(())
    })
}

#[test]
fn new_inner_drive() -> Result {
    isolated("new_inner_drive", |root, drives, links| {
        let project = root.join("工程");
        let inner = project.join("子目录");
        fs::create_dir_all(&inner)?;
        let files = [project, inner.join("稿")];
        fs::write(&files[1], [])?;
        let plan = Plan::new(drives, &files).ok_or("未分盘")?;
        symlink(&inner, links.join("s:"))?;
        assert!(!plan.commit(drives));
        assert_eq!(fs::read_dir(links)?.count(), 1);
        let again = Plan::new(drives, &files).ok_or("未用已有盘")?;
        assert_eq!(again.names, [r"Y:\", r"S:\稿"]);
        assert!(again.commit(drives));
        Ok(())
    })
}

// ADR 0327。选中二十个平级文件夹，不可为省盘符擅自共享上一级。
#[test]
fn no_unselected_parent() -> Result {
    isolated("no_unselected_parent", |root, drives, links| {
        let mut dirs = Vec::new();
        for i in 0..20 {
            let dir = root.join("文档").join(i.to_string());
            fs::create_dir_all(&dir)?;
            dirs.push(dir);
        }
        assert!(Plan::new(drives, &dirs).is_none());
        assert_eq!(fs::read_dir(links)?.count(), 0);
        dirs.pop();
        let possible = Plan::new(drives, &dirs).ok_or("十九个目录应当分得下")?;
        assert_eq!(possible.add.len(), 19);
        assert!(possible.add.iter().map(|(_, d)| &d.path).eq(&dirs));
        Ok(())
    })
}

// 微软 SHGetPathFromIDListW、Naming Files, Paths, and Namespaces。设备名留在盘根前面。
// 含盘符的路径长 259 和 260 个 UTF-16 单元，后一项仍能用原来的短名。
#[test]
fn shell_names() -> Result {
    isolated("shell_names", |root, drives, links| {
        let project = root.join("资料");
        let device = project.join("nul.txt");
        let short = project.join("a".repeat(253));
        let long = project.join("b".repeat(254));
        let child = device.join("插图");
        for dir in [&child, &short, &long] {
            fs::create_dir_all(dir)?;
        }
        let files = [project, short.join("😀"), long.join("😀"), device.join("稿"), child.join("图")];
        for file in &files[1..] {
            fs::write(file, [])?;
        }
        let plan = Plan::new(drives, &files).ok_or("不能合并时仍可另分盘")?;
        assert_eq!(plan.names[1].encode_utf16().count(), 259);
        assert_eq!(plan.names[2..], [r"X:\😀", r"W:\稿", r"W:\插图\图"]);
        assert!(plan.commit(drives));
        assert_eq!(fs::read_dir(links)?.count(), 3);
        Ok(())
    })
}

// 微软 DROPFILES、ADR 0340。第一次分盘和重开应交同一份名字。合盘会露出问号时，
// 只能给本来就要共享的内层另分一盘，不能改文件名，也不能把共享扩大到上一级。
#[test]
fn mac_only_prefix() -> Result {
    isolated("mac_only_prefix", |root, drives, links| {
        let project = root.join(r#"素材<一>|"选集"*"#).join("项目:一");
        let child = project.join("选哪张?");
        fs::create_dir_all(&child)?;
        let files = [child.join("图😀.png"), project.join("说明.txt"), child.join("图😀.png")];
        for file in &files {
            fs::write(file, b"picked")?;
        }
        let drag = Content::default();
        let plan = drag.plan(drives, &files).ok_or("首次拖入没分盘")?;
        assert_eq!(plan.names, [r"Y:\图😀.png", r"X:\说明.txt", r"Y:\图😀.png"]);
        let Some(Dropped::Wide(names)) = from_drop(&to_drop(&plan.names)) else { return Err("缺文件表".into()) };
        assert_eq!(names, plan.names.iter().map(|s| s.encode_utf16().collect::<Vec<_>>()).collect::<Vec<_>>());
        assert_eq!(fs::read_dir(links)?.count(), 0);
        assert!(drag.plan(drives, &files).is_some_and(|again| again == plan && again.commit(drives)));
        assert_eq!(fs::read_link(links.join("y:"))?, child);
        assert_eq!(fs::read_link(links.join("x:"))?, project);
        let again = Plan::new(drives, &files).ok_or("重开失败")?;
        assert_eq!(again.names, plan.names);
        assert!(again.add.is_empty() && again.commit(drives));
        assert_eq!(fs::read_dir(links)?.count(), 2);
        Ok(())
    })
}

// ADR 0327、0340。盘内的非法末段仍拒绝，已有盘中的坏路径也不能靠再建内盘改写。
#[test]
fn mac_prefix_limits() -> Result {
    isolated("mac_prefix_limits", |root, drives, links| {
        let first = root.join("普通");
        let parent = root.join("上级");
        let child = parent.join("候选?");
        fs::create_dir(&first)?;
        fs::create_dir_all(&child)?;
        for name in ["图?.png", "稿:二", "a|b", "a<b", "a>b", "a*b", "a\"b", "aux.txt", "尾.", "尾 ", r"a\b"] {
            let file = child.join(name);
            fs::write(&file, [])?;
            assert!(Plan::new(drives, &[first.clone(), file]).is_none(), "{name}");
        }
        for name in [r"目录\另一层", "换\n行", "制\t表"] {
            let dir = root.join(name);
            fs::create_dir(&dir)?;
            assert!(Plan::new(drives, &[first.clone(), dir]).is_none());
        }
        // 即使名字能藏在盘根前面，也不能共享整个主目录或管理目录内的文件夹。
        for name in ["home/私稿", "managed/资料?/稿"] {
            let file = root.join(name);
            fs::create_dir_all(file.parent().ok_or("没找到父目录")?)?;
            fs::write(&file, [])?;
            assert!(Plan::new(drives, &[first.clone(), file]).is_none());
        }
        assert_eq!(fs::read_dir(links)?.count(), 0);
        symlink(parent, links.join("s:"))?;
        let file = child.join("稿");
        fs::write(&file, [])?;
        assert!(Plan::new(drives, &[first, file]).is_none());
        assert_eq!(fs::read_dir(links)?.count(), 1);
        Ok(())
    })
}

// Apple link(2)。合盘也要认子目录。文件号不变，子目录被换掉，整批都不交。
#[test]
fn inner_replaced() -> Result {
    isolated("inner_replaced", |root, drives, links| {
        let project = root.join("工程");
        let child = project.join("资源");
        let old = root.join("旧");
        fs::create_dir_all(&child)?;
        let files = [child.join("图"), project];
        fs::write(&files[0], b"picked")?;
        let drag = Content::default();
        let plan = drag.plan(drives, &files).ok_or("没分盘")?;
        assert_eq!(plan.names, [r"Y:\资源\图", r"Y:\"]);
        fs::rename(&child, &old)?;
        fs::create_dir(&child)?;
        fs::hard_link(old.join("图"), &files[0])?;
        assert!(drag.plan(drives, &files).is_none());
        assert!(!plan.commit(drives));
        assert_eq!(fs::read_dir(links)?.count(), 0);
        Ok(())
    })
}

// 真机 Drives/win_removed_inside、Apple futimens(2)。撤盘后还原目录修改时间，
// 旧名不能交给程序。原件没动，重新选择可以另分盘。
#[test]
fn revoked_with_same_mtime() -> Result {
    isolated("revoked_with_same_mtime", |root, drives, links| {
        let project = root.join("工程");
        let child = project.join("图");
        let old = root.join("旧盘");
        fs::create_dir_all(&child)?;
        fs::create_dir(&old)?;
        let files = [child.join("图稿"), project.join("说明"), old.join("原件")];
        for file in &files {
            fs::write(file, b"picked")?;
        }
        let link = links.join("s:");
        symlink(&old, &link)?;
        let dir = fs::File::open(links)?;
        let before = dir.metadata()?.modified()?;
        let drag = Content::default();
        let plan = drag.plan(drives, &files).ok_or("没有预选盘符")?;
        assert_eq!(plan.names, [r"Y:\图\图稿", r"Y:\说明", r"S:\原件"]);
        fs::remove_file(link)?;
        dir.set_modified(before)?;
        assert_eq!(dir.metadata()?.modified()?, before);
        let sent = plan.commit(drives);
        assert_eq!((sent, fs::read_dir(links)?.count()), (false, 0));
        assert!(drag.plan(drives, &files).is_none());
        let fresh = Plan::new(drives, &files).ok_or("未重新分盘")?;
        assert_eq!(fresh.names[2], r"X:\原件");
        assert!(fresh.commit(drives));
        Ok(())
    })
}

// ADR 0327、0350。第二个盘里后来出现了管理目录，拒收时也不能留下第一个盘。
#[test]
fn newly_protected_share() -> Result {
    isolated("newly_protected_share", |root, drives, links| {
        let files = [root.join("第一处"), root.join("第二处")];
        for dir in &files {
            fs::create_dir(dir)?;
        }
        let originals = files.iter().map(|p| Original::for_panel(p)).collect::<Option<Vec<_>>>().ok_or("缺原件")?;
        let plan = Plan::for_panel(drives, &files, &originals).ok_or("没有预选盘符")?;
        let managed = root.join("home/.keainie");
        let data = files[1].join("数据");
        fs::create_dir(&data)?;
        symlink(data, &managed)?;
        assert_eq!((plan.commit(drives), fs::read_dir(links)?.count()), (false, 0));
        fs::remove_file(managed)?;
        assert!(plan.commit(drives));
        assert_eq!(fs::read_dir(links)?.count(), 2);
        Ok(())
    })
}

// ADR 0327、0350。只量两处目录从选名到交付，含建链接和反查，不含清理。
#[test]
#[ignore = "手量两处新共享"]
fn two_share_cost() -> Result {
    isolated("two_share_cost", |root, drives, links| {
        let files = [root.join("工程"), root.join("素材")];
        for dir in &files {
            fs::create_dir(dir)?;
        }
        let mut samples = [0; 7];
        for sample in &mut samples {
            for _ in 0..40 {
                let start = std::time::Instant::now();
                let plan = Plan::new(drives, &files).ok_or("没有预选盘符")?;
                assert!(plan.commit(drives));
                *sample += start.elapsed().as_nanos();
                for letter in ["y:", "x:"] {
                    fs::remove_file(links.join(letter))?;
                }
            }
            *sample /= 40;
        }
        samples.sort_unstable();
        println!("两处新共享（纳秒）{samples:?}");
        Ok(())
    })
}

// 真机 dragreal 的 Enter、Drop 都有文件表，drives/added_type、ADR 0327。
// 松手时第一、第二或最后一盘被抢，不能换名交付。重拖才可重排，保留之前的盘和断链。
#[test]
fn drop_write_conflict() -> Result {
    isolated("drop_write_conflict", |root, drives, links| {
        let folders = ["甲", "乙", "丙", "原盘"].map(|part| root.join(part));
        let files = folders.each_ref().map(|dir| dir.join("同名"));
        for (i, dir) in folders.iter().enumerate() {
            fs::create_dir(dir)?;
            fs::write(&files[i], [i as u8])?;
        }
        symlink(&folders[3], links.join("s:"))?;
        let gone = root.join("断链");
        let letters = ["y:", "x:", "w:", "v:"];
        for (index, letter) in b"YXW".iter().copied().enumerate() {
            let drag = Content::default();
            let plan = drag.plan(drives, &files).ok_or("悬停没拿到文件表")?;
            assert_eq!(plan.names, [r"Y:\同名", r"X:\同名", r"W:\同名", r"S:\同名"]);
            fixture::reserve_at_write(letter, &gone);
            assert!(!plan.commit(drives));
            assert_eq!(fs::read_dir(links)?.count(), index + 2);
            let taken = links.join(letters[index]);
            assert_eq!(fs::read_link(&taken)?, gone);
            for (name, dir) in letters.iter().zip(&folders).take(index) {
                assert_eq!(fs::read_link(links.join(name))?, *dir);
            }
            assert!(drag.plan(drives, &files).is_none());
            assert!(!plan.commit(drives));
            assert_eq!(fs::read_dir(links)?.count(), index + 2);

            let fresh = Content::default().plan(drives, &files).ok_or("重拖没有文件表")?;
            assert_eq!(fresh.add.len(), 3 - index);
            assert!(fresh.commit(drives));
            assert_eq!(fs::read_link(&taken)?, gone);
            assert_eq!(fs::read_dir(links)?.count(), 5);
            assert_eq!(fs::read_link(links.join("s:"))?, folders[3]);
            let assigned = letters.iter().copied().filter(|name| *name != letters[index]).chain(["s:"]);
            for (i, name) in assigned.enumerate() {
                assert_eq!(fresh.names[i], format!(r"{}\同名", name.to_ascii_uppercase()));
                let disk = links.join(name);
                assert_eq!(fs::read_link(&disk)?, folders[i]);
                assert_eq!(fs::read(disk.join("同名"))?, [i as u8]);
            }
            println!("{}: 占号，保留新盘 {index} 个，重拖 {:?}", char::from(letter), fresh.names);
            for name in letters {
                fs::remove_file(links.join(name))?;
            }
        }
        Ok(())
    })
}
