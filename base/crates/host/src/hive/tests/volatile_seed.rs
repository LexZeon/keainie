// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 regshare.c 的 passing，ADR 0318 第 4、5 条。
//! 旧进程退出后，新运行时的默认键碰上上轮易失键。独占压短应丢掉整把临时键。
use super::*;

fn updated(folder: &Folder) -> Registry {
    let seed = || {
        let source = plain();
        make(&source, r"\SESSION", 0).0.set_value(&wide("choice"), 3, &[3]).unwrap();
        make(&source, r"\SESSION\Default", 0);
        let r = Registry::new("S-1-5-21-1");
        assert!(r.attach_seed(Arc::new(source.to_seed()), 77));
        r
    };
    let r = seed();
    attach(&r, &folder.0, seed, || false, false, |_, _| ()).unwrap();
    r
}

fn reopen(name: &str, shared: bool, rename: bool) -> Result<(), Status> {
    let folder = Folder::new(name);
    {
        let old = process(&folder);
        let key = make(&old, if rename { r"\Tmp" } else { r"\Session" }, REG_OPTION_VOLATILE).0;
        if rename {
            old.rename(&key, &wide("Session"))?;
        }
        old.set_value(&key, &wide("choice"), 3, &[9])?;
        old.set_value(&key, &[], 3, &[7])?;
        make(&old, r"\Session\Child", REG_OPTION_VOLATILE);
        set(&old, "", "kept", &vec![5; LONG as usize]);
        if shared {
            let peer = process(&folder);
            assert_eq!(value(&peer, r"\Session", "choice"), Ok(vec![9]));
        }
        assert_eq!(book(&folder).tree_range().unwrap().is_some(), shared);
        old.set_value(&key, &wide("Late"), 3, &[8])?;
    }
    for _ in 0..2 {
        let r = updated(&folder);
        assert_eq!(book(&folder).tree_range().unwrap().unwrap().0, 0);
        assert_eq!(value(&r, "", "kept"), Ok(vec![5; LONG as usize]));
        assert_eq!(value(&r, r"\Session", "choice"), Ok(vec![3]));
        for name in ["", "Late"] {
            assert_eq!(value(&r, r"\Session", name), Err(Status::OBJECT_NAME_NOT_FOUND));
        }
        r.open(None, &path(r"\SESSION\Default"), 0)?;
        assert_eq!(r.open(None, &path(r"\Session\Child"), 0).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    }
    Ok(())
}

#[test]
fn entries() -> Result<(), Status> {
    reopen("volatile-seed-entries", false, false)
}
#[test]
fn shared_tree_and_tail() -> Result<(), Status> {
    reopen("volatile-seed-shared", true, false)
}
#[test]
fn rename() -> Result<(), Status> {
    reopen("volatile-seed-rename", false, true)
}
