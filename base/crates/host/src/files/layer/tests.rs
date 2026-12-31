// SPDX-License-Identifier: LGPL-2.1-or-later
use super::super::*;
use std::fs;

/// `C:` 盘里真的 system32、运行时的文件夹
fn laid(name: &str) -> (std::path::PathBuf, Drives) {
    let root = std::env::temp_dir().join(format!("keainie-layer-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let root = {
        fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    };
    let (own, ours) = (root.join("c/windows/system32"), root.join("ours"));
    fs::create_dir_all(own.join("drivers")).unwrap();
    fs::create_dir_all(ours.join("Shell/v1")).unwrap();
    for file in ["kernel32.dll", "msvcp140.dll", "Shell/v1/a.ps1"] {
        fs::write(ours.join(file), builtin(file)).unwrap();
        fs::set_permissions(ours.join(file), std::os::unix::fs::PermissionsExt::from_mode(0o444)).unwrap();
    }
    let drives = Drives::default();
    drives.set(b'C', root.join("c"));
    drives.lay(b'C', r"windows\system32", own, ours);
    (root, drives)
}

fn builtin(text: &str) -> Vec<u8> {
    let mut all = vec![0; 0x40];
    all.extend(b"Wine builtin DLL\0");
    all.resize(0x60, 0);
    all.extend(text.as_bytes());
    all
}

fn path(name: &str) -> base_nt::dos::FilePath {
    let parts = format!(r"windows\system32\{name}")
        .split('\\')
        .filter(|p| !p.is_empty())
        .map(|p| p.encode_utf16().collect())
        .collect();
    base_nt::dos::FilePath { drive: b'C', parts, must_be_folder: false }
}

fn how(access: u32) -> base_nt::file::Open {
    base_nt::file::create_options(access, 7, 0x20, 0).unwrap().open
}

fn see(drives: &Drives, root: &std::path::Path, name: &str) -> Result<(String, bool), Status> {
    let found = find(drives, &path(name))?;
    Ok((found.path.strip_prefix(root).unwrap().to_str().unwrap().to_owned(), found.read_only))
}

const READ: u32 = 0x12_0089;
const WRITE: u32 = 0x12_0116;
const DELETE: u32 = 0x11_0080;

#[test]
fn the_runtime_is_seen_and_new_names_are_the_programs() {
    let (root, drives) = laid("seen");
    assert_eq!(see(&drives, &root, "kernel32.dll"), Ok(("ours/kernel32.dll".into(), true)));
    assert_eq!(see(&drives, &root, r"Shell\v1\a.ps1"), Ok(("ours/Shell/v1/a.ps1".into(), true)));
    assert_eq!(see(&drives, &root, "drivers"), Ok(("c/windows/system32/drivers".into(), false)));
    for (name, folder) in [("new.ocx", "c/windows/system32"), (r"drivers\new.sys", "c/windows/system32/drivers")] {
        let Place::Missing { folder: at, read_only, .. } = locate(&drives, &path(name)).unwrap() else {
            panic!("{name}")
        };
        assert_eq!((at.strip_prefix(&root).unwrap().to_str().unwrap(), read_only), (folder, false));
    }
    // 走进了运行时的文件夹才没有的，不许放
    assert!(matches!(locate(&drives, &path(r"Shell\v1\new")), Ok(Place::Missing { read_only: true, .. })));
    fs::write(root.join("c/windows/system32/new.ocx"), "x").unwrap();
    assert_eq!(see(&drives, &root, "new.ocx"), Ok(("c/windows/system32/new.ocx".into(), false)));
    // 文件夹自己是程序的，能写
    assert_eq!(see(&drives, &root, ""), Ok(("c/windows/system32".into(), false)));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn system_files_stay_and_the_others_give_way() {
    let (root, drives) = laid("cover");
    let own = root.join("c/windows/system32");
    // 系统文件：Wine 环境里旧的那份不看，要写的答只读的那份
    fs::write(own.join("kernel32.dll"), builtin("old")).unwrap();
    fs::write(own.join("msvcp140.dll"), builtin("old")).unwrap();
    assert_eq!(see(&drives, &root, "kernel32.dll"), Ok(("ours/kernel32.dll".into(), true)));
    assert_eq!(see(&drives, &root, "msvcp140.dll"), Ok(("ours/msvcp140.dll".into(), true)));
    let to_write = path("kernel32.dll");
    let place = locate_to_open(&drives, &to_write, how(WRITE), false).unwrap();
    assert!(matches!(place, Place::Found(found) if found.read_only));
    let target = locate_target(&drives, &to_write).unwrap();
    assert!(matches!(target, Place::Found(found) if found.read_only));
    // 只读不抄
    let given = path("msvcp140.dll");
    assert!(matches!(locate_to_open(&drives, &given, how(READ), false), Ok(Place::Found(found)) if found.read_only));
    // 要写的先抄一份，以后看见的都是它；运行时的没动
    let Ok(Place::Found(found)) = locate_to_open(&drives, &given, how(WRITE), false) else { panic!() };
    assert_eq!((found.path.clone(), found.read_only), (own.join("msvcp140.dll"), false));
    assert_eq!(fs::read(&found.path).unwrap(), builtin("msvcp140.dll"));
    assert_eq!(see(&drives, &root, "msvcp140.dll"), Ok(("c/windows/system32/msvcp140.dll".into(), false)));
    fs::write(&found.path, "mine").unwrap();
    assert!(matches!(locate_to_open(&drives, &given, how(DELETE), false), Ok(Place::Found(found)) if !found.read_only));
    assert_eq!(fs::read(own.join("msvcp140.dll")).unwrap(), b"mine");
    assert_eq!(fs::read(root.join("ours/msvcp140.dll")).unwrap(), builtin("msvcp140.dll"));
    // 删掉自己的，运行时的又看得见；在这个名字上建新的、改名成它的，当它不在
    fs::remove_file(own.join("msvcp140.dll")).unwrap();
    assert_eq!(see(&drives, &root, "msvcp140.dll"), Ok(("ours/msvcp140.dll".into(), true)));
    fs::write(own.join("msvcp140.dll"), builtin("old")).unwrap();
    let place =
        locate_to_make(&drives, (&given).into(), how(WRITE), false, base_nt::file::Disposition::Create).unwrap();
    assert!(matches!(&place, Place::Missing { folder, read_only: false, .. } if *folder == own), "{:?}", own);
    assert!(!own.join("msvcp140.dll").exists());
    assert!(matches!(locate_target(&drives, &given), Ok(Place::Missing { read_only: false, .. })));
    let left: Vec<_> = fs::read_dir(&own)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .filter(|n| n.to_str().unwrap().contains("tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn both_are_listed_once() {
    let (root, drives) = laid("listed");
    let own = root.join("c/windows/system32");
    for (name, text) in
        [("KERNEL32.DLL", builtin("old")), ("msvcp140.dll", b"mine".to_vec()), ("new.ocx", b"x".to_vec())]
    {
        fs::write(own.join(name), text).unwrap();
    }
    let found = find(&drives, &path("")).unwrap();
    assert_eq!(found.hung.len(), 1);
    let mut entries = Vec::new();
    for name in ["drivers", "KERNEL32.DLL", "msvcp140.dll", "new.ocx"] {
        entries.extend(hung_entry(&name.encode_utf16().collect::<Vec<_>>(), &own.join(name)));
    }
    super::list(&found.hung[0].1, &own, &Filter::from_upper(&[u16::from(b'*')]), &mut entries);
    let mut all: Vec<_> = entries.iter().map(|e| (String::from_utf16(&e.name).unwrap(), e.end_of_file)).collect();
    all.sort();
    let size = |name: &str| builtin(name).len() as u64;
    let want =
        [("Shell", 0), ("drivers", 0), ("kernel32.dll", size("kernel32.dll")), ("msvcp140.dll", 4), ("new.ocx", 1)];
    assert_eq!(all, want.map(|(n, s)| (n.to_owned(), s)));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn only_the_first_systems_folders_keep_their_names() {
    let (root, drives) = laid("names");
    let narrow = root.join("c/windows/syswow64");
    fs::create_dir_all(narrow.join("drivers")).unwrap();
    drives.lay(b'C', r"windows\syswow64", narrow, root.join("ours"));
    let held = |under: &str| {
        let parts = under.split('\\').map(|p| p.encode_utf16().collect()).collect();
        let found = find(&drives, &base_nt::dos::FilePath { drive: b'C', parts, must_be_folder: false }).unwrap();
        drives.holds_a_mount(found.metadata.file())
    };
    assert_eq!([held(r"windows\system32\drivers"), held(r"windows\syswow64\drivers")], [true, false]);
    fs::remove_dir_all(root).unwrap();
}

/// 没有的问多了，名字记成一张表：答的和一个个去问的一样，后来放进去的也看得见
#[test]
fn many_misses_answer_the_same() {
    let (root, drives) = laid("misses");
    for round in 0..40 {
        for name in ["none.dll", r"none\x.dll", r"drivers\none.sys"] {
            assert!(see(&drives, &root, name).is_err(), "{round} {name}");
        }
        assert!(see(&drives, &root, "KERNEL32.DLL").unwrap().1, "{round}");
        assert!(see(&drives, &root, r"shell\v1\A.ps1").unwrap().1, "{round}");
    }
    fs::write(root.join("c/windows/system32/none.dll"), "x").unwrap();
    assert!(!see(&drives, &root, "NONE.dll").unwrap().1);
    assert!(drives.table().layers[0].names.get().is_some());
    fs::remove_dir_all(root).unwrap();
}
