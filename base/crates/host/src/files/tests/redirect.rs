// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 Linkroot/whole_delete_file_link、below_delete_mid、Swap/open 和
//! NtCreateFile/overwrite_empties。Apple rename(2)：只换链接，原文件和原目录都在。
use super::*;
use base_nt::file::{Open, Want, DELETE};
use std::os::unix::fs::symlink;
use std::{cell::Cell, fs, path::PathBuf};

thread_local! {
    static SWITCH: Cell<Option<(PathBuf, PathBuf)>> = const { Cell::new(None) };
}

/// 只在本线程查完共享后做一次改名。
pub(in crate::files) fn switch() -> io::Result<()> {
    if let Some((from, to)) = SWITCH.take() {
        fs::rename(from, to)?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Route {
    Leaf,
    Absolute,
    Chain,
    Middle,
    Both,
}

impl Route {
    fn setup(self, root: &std::path::Path) -> io::Result<base_nt::dos::FilePath> {
        for dir in ["old", "new"] {
            fs::create_dir(root.join(dir))?;
            symlink("doc", root.join(dir).join("leaf"))?;
        }
        let (name, old, new) = match self {
            Self::Leaf => ("via", "old/doc".into(), "new/doc".into()),
            Self::Absolute => ("via", root.join("old/doc"), root.join("new/doc")),
            Self::Chain => {
                symlink("via", root.join("first"))?;
                ("first", "old/doc".into(), "new/doc".into())
            }
            Self::Middle => ("via/doc", "old".into(), "new".into()),
            Self::Both => ("via/leaf", "old".into(), "new".into()),
        };
        symlink(old, root.join("via"))?;
        symlink(new, root.join("next"))?;
        Ok(base_nt::dos::FilePath {
            drive: b'C',
            parts: name.split('/').map(matching).collect(),
            must_be_folder: false,
        })
    }
}

fn how(delete: bool) -> Open {
    Open {
        access: FILE_WRITE_DATA | if delete { DELETE } else { 0 },
        keeps_position: true,
        want: Want::File,
        share: 0,
        mode: 0x20,
    }
}

fn attempt(drives: &Drives, asked: Asked, open: Open, empty: bool, remove: bool) -> Result<bool, Status> {
    if !empty {
        return open_once(drives, asked, open, false, remove).map(|f| f.is_some());
    }
    let found = find_to_open(drives, asked, open, false)?;
    let name = OpenName { drives, asked, itself: false };
    open_existing_with(&found, open, empty, remove, Some(PLAIN), Some(name)).map(|f| f.is_some())
}

fn run(alias: bool) -> io::Result<()> {
    let mut wrong = Vec::new();
    let mut count = 0;
    for route in [Route::Leaf, Route::Absolute, Route::Chain, Route::Middle, Route::Both] {
        for relative in [false, true] {
            for fenced in [false, true] {
                for (empty, delete, remove) in
                    [(true, false, false), (true, true, false), (true, true, true), (false, true, true)]
                {
                    if alias && !remove {
                        continue;
                    }
                    count += 1;
                    let root = empty_folder("redirect");
                    let path = route.setup(&root)?;
                    let old = root.join("old/doc");
                    let new = root.join("new/doc");
                    fs::write(&old, "old")?;
                    if alias {
                        fs::hard_link(&old, &new)?;
                    } else {
                        fs::write(&new, "new")?;
                    }
                    let id = identity(&old)?;
                    let drives = Drives::default();
                    if fenced {
                        drives.give(root.clone(), root.join("none"));
                    } else {
                        drives.set(b'C', root.clone());
                    }
                    let below = Below {
                        root: Arc::new(wrap(fs::File::open(&root)?.into(), true)?),
                        parts: path.parts.clone(),
                        must_be_folder: false,
                    };
                    let asked = if relative { Asked::from(&below) } else { Asked::from(&path) };
                    let once = || attempt(&drives, asked, how(delete), empty, remove);
                    SWITCH.set(Some((root.join("next"), root.join("via"))));
                    let answer = once();
                    assert!(SWITCH.take().is_none());
                    let kept = fs::read_to_string(&old).ok();
                    if answer != Ok(false) || kept.as_deref() != Some("old") || identity(&old).ok() != Some(id) {
                        wrong.push((route, relative, fenced, empty, delete, remove, answer, kept));
                    } else {
                        assert!(!shares().contains_key(&id.0));
                        assert_eq!(fs::read_to_string(&new)?, if alias { "old" } else { "new" });
                        assert_eq!(once(), Ok(true));
                        assert_eq!(new.try_exists()?, !remove);
                        if !remove {
                            assert!(fs::read(&new)?.is_empty());
                        }
                        assert_eq!(fs::read_to_string(&old)?, if alias && empty { "" } else { "old" });
                    }
                    drop(below);
                    fs::remove_dir_all(root)?;
                }
            }
        }
    }
    eprintln!("链接换向 硬链接={alias} 共 {count} 组，错 {} 组，首错 {:?}", wrong.len(), wrong.first());
    assert!(wrong.is_empty());
    Ok(())
}

#[test]
fn other_file() -> io::Result<()> {
    run(false)
}

#[test]
fn other_name() -> io::Result<()> {
    run(true)
}

#[test]
#[ignore = "手动量经链接和直达的覆盖开销"]
fn cost() -> io::Result<()> {
    let root = empty_folder("redirect-cost");
    let drives = Drives::default();
    drives.give(root.clone(), root.join("none"));
    let via = Route::Middle.setup(&root)?;
    fs::write(root.join("old/doc"), "")?;
    let direct =
        base_nt::dos::FilePath { drive: b'C', parts: vec![matching("old"), matching("doc")], must_be_folder: false };
    let below = Below {
        root: Arc::new(wrap(fs::File::open(&root)?.into(), true)?),
        parts: via.parts.clone(),
        must_be_folder: false,
    };
    for (label, asked) in
        [("直达", Asked::from(&direct)), ("整路径经链接", Asked::from(&via)), ("按句柄经链接", Asked::from(&below))]
    {
        let mut times = Vec::new();
        for _ in 0..7 {
            let start = std::time::Instant::now();
            for _ in 0..300 {
                assert_eq!(attempt(&drives, asked, how(false), true, false), Ok(true));
            }
            times.push(start.elapsed().as_nanos() / 300);
        }
        times.sort_unstable();
        eprintln!("{label} 覆盖每次纳秒 {} {times:?}", times[3]);
    }
    drop(below);
    fs::remove_dir_all(root)
}

/// ADR 0254。两个文件名连父目录号都相同，按新名只删那一项。
#[test]
fn beside() -> io::Result<()> {
    for fenced in [true, false] {
        let root = empty_folder("redirect-beside");
        let drives = Drives::default();
        if fenced {
            drives.give(root.clone(), root.join("none"));
        } else {
            drives.set(b'C', root.clone());
        }
        let path = Route::Leaf.setup(&root)?;
        let doc = root.join("old/doc");
        let other = root.join("old/other");
        fs::write(&doc, "draft")?;
        fs::hard_link(&doc, &other)?;
        symlink("old/other", root.join("replacement"))?;
        SWITCH.set(Some((root.join("replacement"), root.join("via"))));
        let once = || open_once(&drives, Asked::from(&path), how(true), false, true).map(|f| f.is_some());
        assert_eq!(once(), Ok(false));
        assert!(SWITCH.take().is_none());
        assert_eq!(identity(&doc)?, identity(&other)?);
        assert_eq!(once(), Ok(true));
        assert_eq!(fs::read(&doc)?, b"draft");
        assert!(!other.try_exists()?);
        fs::remove_dir_all(root)?;
    }
    Ok(())
}

/// Linkroot/below_delete_read_only_link、whole_delete_broken_link。换向后从查名重来，
/// 新的目标没有通过原来的检查，关时删和覆盖都不能交出句柄。
#[test]
fn protected_or_gone() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    for gone in [true, false] {
        for remove in [true, false] {
            let root = empty_folder("redirect-gone");
            let drives = Drives::default();
            drives.give(root.clone(), root.join("none"));
            let path = Route::Chain.setup(&root)?;
            let doc = root.join("old/doc");
            let new = root.join("new/doc");
            fs::write(&doc, "draft")?;
            if !gone {
                fs::write(&new, "protected")?;
                fs::set_permissions(&new, fs::Permissions::from_mode(0o444))?;
            }
            SWITCH.set(Some((root.join("next"), root.join("via"))));
            let once = || attempt(&drives, Asked::from(&path), how(remove), !remove, remove);
            assert_eq!(once(), Ok(false));
            assert!(SWITCH.take().is_none());
            let expected = if gone {
                Status::OBJECT_NAME_NOT_FOUND
            } else if remove {
                Status::CANNOT_DELETE
            } else {
                Status::ACCESS_DENIED
            };
            assert_eq!(once(), Err(expected));
            assert_eq!(fs::read(&doc)?, b"draft");
            if gone {
                assert!(!new.try_exists()?);
            } else {
                assert_eq!(fs::read(&new)?, b"protected");
            }
            fs::remove_dir_all(root)?;
        }
    }
    Ok(())
}

/// Swap/open。根目录句柄跟着原目录，里面的链接没有换向，允许一次成功。
#[test]
fn moved_root() -> io::Result<()> {
    for route in [Route::Leaf, Route::Middle, Route::Both] {
        for remove in [true, false] {
            let root = empty_folder("redirect-root");
            let drives = Drives::default();
            drives.give(root.clone(), root.join("none"));
            let dir = root.join("dir");
            fs::create_dir(&dir)?;
            let path = route.setup(&dir)?;
            fs::write(dir.join("old/doc"), "draft")?;
            let below = Below {
                root: Arc::new(wrap(fs::File::open(&dir)?.into(), true)?),
                parts: path.parts,
                must_be_folder: false,
            };
            SWITCH.set(Some((dir, root.join("moved"))));
            let asked = Asked::from(&below);
            assert_eq!(attempt(&drives, asked, how(remove), !remove, remove), Ok(true));
            assert!(SWITCH.take().is_none());
            let doc = root.join("moved/old/doc");
            assert_eq!(doc.try_exists()?, !remove);
            if !remove {
                assert!(fs::read(doc)?.is_empty());
            }
            drop(below);
            fs::remove_dir_all(root)?;
        }
    }
    Ok(())
}
