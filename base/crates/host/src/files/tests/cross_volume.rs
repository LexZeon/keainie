// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple rename(2)、link(2) 的 EXDEV 和微软 [MS-ERREF] 2.3.1 的 STATUS_NOT_SAME_DEVICE。
//! 只让从源目录到目标目录的那一步失败。目录盖文件时在目标目录里挪开旧稿、原样放回，都得真的做。
use super::*;
use std::fs;
use std::path::Path;

thread_local! {
    static ACROSS: std::cell::Cell<Option<(Id, Id)>> = const { std::cell::Cell::new(None) };
}

// 在 renameatx_np、linkat 调用前，照开着的父目录认两头，不按名字猜。
pub(in crate::files) fn check(from: nolinks::Spot, to: nolinks::Spot) -> io::Result<()> {
    if let Some((src, dst)) = ACROSS.get() {
        if from.folder_now().is_some_and(|m| m.file() == src) && to.folder_now().is_some_and(|m| m.file() == dst) {
            return Err(io::Error::from_raw_os_error(libc::EXDEV));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Rename,
    Folder,
    Link,
}

impl Change {
    fn apply(self, file: &File<MacFile>, to: &Path, replace: bool) -> Result<(), Status> {
        match self {
            Self::Link => link(file, target_at(to), LinkHow { replace, ..LinkHow::default() }),
            _ => rename_to(file, to, replace),
        }
    }
}

fn exercise(src: &Path, dst: &Path, change: Change, replace: bool) -> io::Result<()> {
    let from = src.join("稿");
    let to = dst.join("doc");
    let body = |path: &Path| if change == Change::Folder { path.join("note") } else { path.to_owned() };
    if change == Change::Folder {
        fs::create_dir(&from)?;
    }
    fs::write(body(&from), "ours")?;
    let old = if replace {
        fs::write(&to, "old")?;
        Some(identity(&to)?)
    } else {
        None
    };
    let original = identity(&from)?;
    // 沿用原跨盘硬链接题的 SYNCHRONIZE。没要 DELETE 的源不一定记着打开名，按 link 的规矩找现有名字。
    let file = if change == Change::Link {
        open_place(&drives_on(src), "稿", base_nt::file::SYNCHRONIZE)
            .map_err(|status| io::Error::other(format!("打开硬链接源失败 {status:?}")))?
    } else {
        opened(&from)
    };
    let attempt = || assert_eq!(change.apply(&file, &to, replace), Err(Status::NOT_SAME_DEVICE));
    // 沿用旧题的 300 次旁观，另验准确的状态码，权限不足不算跨盘。
    if change == Change::Rename && !replace {
        let gone = while_looking(|| from.symlink_metadata().is_err(), || (0..300).for_each(|_| attempt()));
        assert_eq!(gone, 0);
    } else {
        attempt();
    }
    let source = if change == Change::Link { file.storage().some_name() } else { file.storage().own_name() };
    assert_eq!(source.as_deref(), Some(from.as_path()));
    assert_eq!(identity(&from)?, original);
    assert_eq!(fs::read(body(&from))?, b"ours");
    assert_eq!(src.read_dir()?.count(), 1);
    assert_eq!(dst.read_dir()?.count(), usize::from(replace));
    if let Some(old) = old {
        assert_eq!(identity(&to)?, old);
        assert_eq!(fs::read(&to)?, b"old");
    }
    // 原句柄没关，回到同一盘再用一次。
    let retry = src.join("retry");
    assert_eq!(change.apply(&file, &retry, false), Ok(()));
    assert_eq!(identity(&retry)?, (original.0, original.1 + u64::from(change == Change::Link)));
    assert_eq!(fs::read(body(&retry))?, b"ours");
    assert_eq!(from.try_exists()?, change == Change::Link);
    Ok(())
}

// 平时在同一临时家模拟。另给临时目录时必须真是另一卷，直接听系统答，不启用替身。
fn across(change: Change, replace: bool) -> io::Result<()> {
    let root = empty_folder(&format!("cross-{change:?}-{replace}"));
    let src = root.join("src");
    fs::create_dir(&src)?;
    let other = std::env::var_os("KEAINIE_TEST_OTHER_VOLUME");
    let dst = if let Some(other) = &other {
        let other = fs::canonicalize(other)?;
        if Metadata::direct(&other)?.dev() == Metadata::direct(&src)?.dev() {
            return Err(io::Error::other("跨盘题需要另一卷上的临时目录"));
        }
        other.join(format!("keainie-{change:?}-{replace}-{}", std::process::id()))
    } else {
        root.join("dst")
    };
    fs::create_dir(&dst)?;
    if other.is_none() {
        ACROSS.set(Some((identity(&src)?.0, identity(&dst)?.0)));
    }
    let result = exercise(&src, &dst, change, replace);
    ACROSS.set(None);
    result?;
    if replace {
        fs::remove_file(dst.join("doc"))?;
    }
    fs::remove_dir(dst)?;
    fs::remove_dir_all(root)
}

#[test]
fn rename_to_new() -> io::Result<()> {
    across(Change::Rename, false)
}

#[test]
fn rename_over_file() -> io::Result<()> {
    across(Change::Rename, true)
}

#[test]
fn folder_restores_displaced_file() -> io::Result<()> {
    across(Change::Folder, true)
}

#[test]
fn link_to_new() -> io::Result<()> {
    across(Change::Link, false)
}

#[test]
fn link_over_file() -> io::Result<()> {
    across(Change::Link, true)
}

/// 已看出设备号不同时，硬链接在检查替换条件这一步就该停，不能等建临时名才失败。
#[test]
fn link_rejects_different_device_before_replacing() -> io::Result<()> {
    let root = empty_folder("cross-device");
    let doc = root.join("doc");
    fs::write(&doc, "old")?;
    let found = Found::at(doc.clone(), true, false)?;
    let device = found.metadata.dev();
    for posix in [false, true] {
        let how = LinkHow { replace: true, posix, ..LinkHow::default() };
        let check =
            |device| found.replacement(&mut open_files(), how, true, ReplaceBy::HardLink { device }).map(|_| ());
        assert_eq!(check(device ^ 1), Err(Status::NOT_SAME_DEVICE));
        assert_eq!(check(device), Ok(()));
    }
    assert_eq!(fs::read(doc)?, b"old");
    fs::remove_dir_all(root)
}
