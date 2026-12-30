// SPDX-License-Identifier: LGPL-2.1-or-later
//! regshare.c 的 back、back_new，ADR 0318：同名重建后，独占换账和共享接树都不能接回旧键。
use super::*;

const APP: &str = r"\App";

fn seed(version: u8) -> Registry {
    let source = plain();
    make(&source, APP, 0);
    set(&source, APP, "old", &[1]);
    if version == 2 {
        set(&source, APP, "extra", &[2]);
        make(&source, r"\App\Extra", 0);
    }
    let registry = Registry::new("S-1-5-21-1");
    assert!(registry.attach_seed(Arc::new(source.to_seed()), 77));
    registry
}

fn start(folder: &Folder, version: u8) -> Registry {
    let registry = seed(version);
    attach(&registry, &folder.0, || seed(version), || false, false, |_, _| ()).unwrap();
    registry
}

fn reopen(name: &str, shared: bool, split: bool) -> Result<(), Status> {
    let folder = Folder::new(name);
    let mut a = start(&folder, 1);
    let held = a.open(None, &path(APP), 0)?;
    a.delete(&held)?;
    if split {
        make(&a, r"\Temp", REG_OPTION_VOLATILE);
        drop(a);
        a = start(&folder, 1);
        assert!(book(&folder).tree_range().unwrap().is_some());
    }
    let (new, created) = make(&a, APP, 0);
    assert!(created);
    assert_eq!(held.value(&wide("old")), Err(Status::KEY_DELETED));
    a.set_value(&new, &wide("mine"), 3, &vec![5; LONG as usize])?;
    let writer = shared.then_some(a);
    let joined = start(&folder, 1);
    let (at, end) = book(&folder).tree_range().unwrap().unwrap();
    assert_eq!(at != 0, shared);
    assert!(end > LONG);
    assert_eq!(value(&joined, APP, "mine"), Ok(vec![5; LONG as usize]));
    drop((writer, joined));
    let b = start(&folder, 2);
    assert_eq!(value(&b, APP, "mine"), Ok(vec![5; LONG as usize]));
    assert_eq!(value(&b, APP, "old"), Err(Status::OBJECT_NAME_NOT_FOUND));
    assert_eq!(value(&b, APP, "extra"), Err(Status::OBJECT_NAME_NOT_FOUND));
    assert!(matches!(b.open(None, &path(r"\App\Extra"), 0), Err(Status::OBJECT_NAME_NOT_FOUND)));
    Ok(())
}

#[test]
fn alone() -> Result<(), Status> {
    reopen("replaced-alone", false, false)
}
#[test]
fn shared() -> Result<(), Status> {
    reopen("replaced-shared", true, false)
}
#[test]
fn alone_after_delete_tree() -> Result<(), Status> {
    reopen("replaced-alone-split", false, true)
}
#[test]
fn shared_after_delete_tree() -> Result<(), Status> {
    reopen("replaced-shared-split", true, true)
}

// ADR 0318 第 1 条：追加失败，原来的键仍随种子更新。
#[test]
fn failed_removal_keeps_seed() -> Result<(), Status> {
    for rename in [false, true] {
        let folder = Folder::new("replaced-short");
        let a = start(&folder, 1);
        let held = a.open(None, &path(APP), 0)?;
        SHORT_WRITE.set(true);
        let result = if rename { a.rename(&held, &wide("Other")) } else { a.delete(&held) };
        assert_eq!(result, Err(Status::REGISTRY_IO_FAILED));
        assert!(!SHORT_WRITE.get());
        a.set_value(&held, &wide("mine"), 3, &vec![5; LONG as usize])?;
        let tree = a.tree(&seed(1), true);
        let next = seed(2);
        next.lay_tree(Arc::new(tree), 0);
        assert_eq!(value(&next, APP, "extra"), Ok(vec![2]));
    }
    Ok(())
}
