// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真机 drives 的 win_removed_inside、win_added_inside，ADR 0320、0332。
//! 照管理器 share.rs 的顺序先撤盘再撤登记，先建登记再建盘。两次盘符链接写的字完全相同。
use super::*;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

fn share(root: &Path, folder: &str) -> io::Result<()> {
    symlink(root.join(folder), root.join(".keainie-shares/S"))?;
    symlink("../../.keainie-shares/S", root.join("prefix/dosdevices/s:"))
}

fn unshare(root: &Path) -> io::Result<()> {
    fs::remove_file(root.join("prefix/dosdevices/s:"))?;
    fs::remove_file(root.join(".keainie-shares/S"))
}

fn prepare(root: &Path) -> io::Result<Drives> {
    for dir in ["prefix/dosdevices", "prefix/drive_c", ".keainie-shares", "原处", "新处"] {
        fs::create_dir_all(root.join(dir))?;
    }
    fs::write(root.join("原处/稿.pdf"), b"%PDF-old")?;
    fs::write(root.join("新处/稿.pdf"), b"%PDF-new")?;
    share(root, "原处")?;
    let drives = Drives::default();
    drives.give(root.join("prefix/drive_c"), root.join("prefix/dosdevices"));
    assert_eq!(drives.windows_path(&root.join("原处/稿.pdf")).as_deref(), Some(r"S:\稿.pdf"));
    Ok(drives)
}

#[test]
fn reuse_letter() -> io::Result<()> {
    for observed in [false, true] {
        let root = empty_folder("reuse-letter");
        let drives = prepare(&root)?;
        let path = dos(r"S:\稿.pdf");
        unshare(&root)?;
        if observed {
            assert!(!drives.has(b'S'));
        }
        share(&root, "新处")?;
        let sent = workspace::checked(&drives, &path, workspace::Action::Document);
        let new = root.join("新处/稿.pdf");
        let old = root.join("原处/稿.pdf");
        let opened = find(&drives, &path).ok().map(|found| found.path);
        let result = (
            sent.is_some_and(|item| item.path == new),
            opened.as_ref() == Some(&new),
            drives.windows_path(&old).is_some(),
            drives.windows_path(&new),
        );
        fs::remove_dir_all(root)?;
        assert_eq!(result, (true, true, false, Some(r"S:\稿.pdf".into())), "中间查盘 {observed}");
    }
    Ok(())
}

// ADR 0344。新处没有要回收的那一份。即便没有配置假废纸篓，也要验旧名找不到。
#[test]
fn old_file_stays() -> io::Result<()> {
    let root = empty_folder("reuse-trash");
    let drives = prepare(&root)?;
    let name = "仅原处有.txt";
    let old = root.join("原处").join(name);
    fs::write(&old, b"old")?;
    unshare(&root)?;
    share(&root, "新处")?;
    let file = dos(r"S:\仅原处有.txt");
    let moved = trash::recycle(&drives, &file).is_some();
    let result = (moved, old.is_file(), find_itself(&drives, &file).is_ok());
    fs::remove_dir_all(root)?;
    assert_eq!(result, (false, true, false));
    Ok(())
}

#[test]
fn record_removed() -> io::Result<()> {
    let root = empty_folder("reuse-record");
    let drives = prepare(&root)?;
    // Apple unlink(2)。只撤了第二段登记时，dosdevices 的时间和文件号都没变。
    let record = root.join(".keainie-shares/S");
    fs::remove_file(&record)?;
    let missing = drives.has(b'S');
    symlink(root.join("新处"), &record)?;
    drives.refresh_drives();
    let result =
        (missing, drives.windows_path(&root.join("原处/稿.pdf")), drives.windows_path(&root.join("新处/稿.pdf")));
    fs::remove_dir_all(root)?;
    assert_eq!(result, (false, None, Some(r"S:\稿.pdf".into())));
    Ok(())
}

// ADR 0320。只把原处换成指向另一个目录的链接，登记没变。另加一个盘让盘符表重读。
#[test]
fn same_record_redirected() -> io::Result<()> {
    let root = empty_folder("reuse-redirect");
    let drives = prepare(&root)?;
    let original = root.join("原处");
    fs::rename(&original, root.join("移开"))?;
    symlink(root.join("新处"), &original)?;
    symlink(root.join("prefix/drive_c"), root.join("prefix/dosdevices/t:"))?;
    drives.refresh_drives();
    let file = dos(r"S:\稿.pdf");
    let redirected = find(&drives, &file).is_ok();
    let outside = drives.windows_path(&root.join("新处/稿.pdf"));
    fs::remove_file(&original)?;
    fs::rename(root.join("移开"), &original)?;
    drives.refresh_drives();
    let restored = find(&drives, &file).is_ok();
    fs::remove_dir_all(root)?;
    assert_eq!((redirected, outside, restored), (false, None, true));
    Ok(())
}

// ADR 0320。新登记的目录在刷新以前被移开，留下的链接恰好指回旧稿。不能因文件号和上次相同就认它。
#[test]
fn new_record_points_back() -> io::Result<()> {
    let root = empty_folder("reuse-back");
    let drives = prepare(&root)?;
    unshare(&root)?;
    share(&root, "新处")?;
    let new = root.join("新处");
    fs::rename(&new, root.join("移开"))?;
    symlink(root.join("原处"), &new)?;
    drives.refresh_drives();
    let file = dos(r"S:\稿.pdf");
    let result = (find(&drives, &file).is_ok(), drives.windows_path(&root.join("原处/稿.pdf")));
    fs::remove_dir_all(root)?;
    assert_eq!(result, (false, None));
    Ok(())
}

// ADR 0320、0332。先没接上，盘符和登记都没再改，后来才看得到目录。原句柄不能沿用卷名。
#[test]
fn reconnect() -> io::Result<()> {
    let root = empty_folder("reuse-reconnect");
    let drives = prepare(&root)?;
    let old = opened(&root.join("原处/稿.pdf"));
    let label = |file: &File<MacFile>| drives.volume_label(file.storage());
    assert_eq!(label(&old).as_deref(), Some("原处"));
    unshare(&root)?;
    share(&root, "新处")?;
    let new = root.join("新处");
    fs::rename(&new, root.join("移开"))?;
    let missing = drives.has(b'S');
    fs::rename(root.join("移开"), &new)?;
    let back = drives.has(b'S');
    let new = opened(&new.join("稿.pdf"));
    let result = (missing, back, label(&old), label(&new));
    fs::remove_dir_all(root)?;
    assert_eq!(result, (false, true, None, Some("新处".into())));
    Ok(())
}

// ADR 0320。仅量强制刷新时两处目录没有变的代价，普通按名访问另有一秒的间隔。
#[test]
#[ignore = "手量盘符刷新"]
fn refresh_cost() -> io::Result<()> {
    let root = empty_folder("reuse-cost");
    let drives = prepare(&root)?;
    for fixed in [true, false] {
        if !fixed {
            unshare(&root)?;
            symlink(root.join("原处"), root.join("prefix/dosdevices/s:"))?;
        }
        assert!(drives.has(b'S'));
        let mut ns = [0; 9];
        for sample in &mut ns {
            let start = std::time::Instant::now();
            for _ in 0..1000 {
                drives.refresh_drives();
            }
            *sample = start.elapsed().as_nanos() / 1000;
        }
        ns.sort_unstable();
        println!("固定共享 {fixed} 每次刷新（纳秒）{ns:?}");
    }
    fs::remove_dir_all(root)
}

// ADR 0320。只从 Mac 路径问程序里的名字，也要能看到盘符换了。直接把上次查盘时间拨到一秒前。
#[test]
fn reverse_name_expires() -> io::Result<()> {
    let root = empty_folder("reuse-reverse");
    let drives = prepare(&root)?;
    unshare(&root)?;
    share(&root, "新处")?;
    if let Some(given) = &mut drives.table().given {
        given.looked = given.looked.checked_sub(OFTEN).ok_or_else(|| io::Error::other("时钟不足一秒"))?;
    }
    let old = drives.windows_path(&root.join("原处/稿.pdf"));
    let new = drives.windows_path(&root.join("新处/稿.pdf"));
    fs::remove_dir_all(root)?;
    assert_eq!((old, new), (None, Some(r"S:\稿.pdf".into())));
    Ok(())
}

// ADR 0320。原目录挪走、留链接，仍认得它。再把原地址上的另一份目录正式给 S 盘，不能仍用挪走的旧稿。
#[test]
fn moved_then_reassigned() -> io::Result<()> {
    let root = empty_folder("reuse-moved");
    let drives = prepare(&root)?;
    let original = root.join("原处");
    let away = root.join("移开");
    fs::rename(&original, &away)?;
    symlink(&away, &original)?;
    symlink(root.join("prefix/drive_c"), root.join("prefix/dosdevices/t:"))?;
    let file = dos(r"S:\稿.pdf");
    drives.refresh_drives();
    let locate = || find(&drives, &file).ok().map(|item| item.path);
    assert_eq!(locate(), Some(away.join("稿.pdf")));
    unshare(&root)?;
    fs::remove_file(&original)?;
    fs::rename(root.join("新处"), &original)?;
    share(&root, "原处")?;
    drives.refresh_drives();
    let result = (locate() == Some(original.join("稿.pdf")), drives.windows_path(&away.join("稿.pdf")));
    fs::remove_dir_all(root)?;
    assert_eq!(result, (true, None));
    Ok(())
}

// Apple realpath(3)、ADR 0332。环境外层可以有别名，环境内的登记目录本身不能换成链接。
#[test]
fn environment_alias() -> io::Result<()> {
    let root = empty_folder("reuse-alias");
    let env = root.join("环境");
    let alias = root.join("别名");
    fs::create_dir(&env)?;
    symlink(&env, &alias)?;
    let drives = prepare(&env)?;
    drives.give(alias.join("prefix/drive_c"), alias.join("prefix/dosdevices"));
    let file = dos(r"S:\稿.pdf");
    let visible = find(&drives, &file).is_ok();
    let records = env.join(".keainie-shares");
    let other = root.join("另一处");
    fs::rename(&records, &other)?;
    symlink(other, records)?;
    drives.refresh_drives();
    let wrong = find(&drives, &file).is_ok();
    fs::remove_dir_all(root)?;
    assert_eq!((visible, wrong), (true, false));
    Ok(())
}
