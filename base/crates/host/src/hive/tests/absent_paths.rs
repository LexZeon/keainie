// SPDX-License-Identifier: LGPL-2.1-or-later
//! regshare.c 的 hears_unvalue、gone、tree 和 ADR 0318 第 4 条。
//! 在第二版缺整个分支时压短，既不能补出空键，也不能让第三版又读到删掉的项。
use super::*;

const KEY: &str = r"\Vendor\Settings";
const LEAF: &str = r"\Vendor\Settings\Leaf";

fn start(folder: &Folder, version: u8) -> Registry {
    let seed = || {
        let source = plain();
        if version != 2 {
            make(&source, r"\Vendor", 0);
            let key = make(&source, KEY, 0).0;
            for name in ["", "Choice", "other"] {
                key.set_value(&wide(name), 3, &[version]).unwrap();
            }
            make(&source, LEAF, 0);
        }
        let registry = Registry::new("S-1-5-21-1");
        assert!(registry.attach_seed(Arc::new(source.to_seed()), 77));
        registry
    };
    let registry = seed();
    attach(&registry, &folder.0, seed, || false, false, |_, _| ()).unwrap();
    registry
}

fn across(name: &str, shared: bool, previous_tree: bool) -> Result<(), Status> {
    let folder = Folder::new(name);
    {
        let first = start(&folder, 1);
        let key = first.open(None, &path(KEY), 0)?;
        first.delete_value(&key, &[])?;
        first.delete_value(&key, &wide("CHOICE"))?;
        first.delete(&first.open(None, &path(LEAF), 0)?)?;
        if previous_tree {
            make(&first, r"\Temp", REG_OPTION_VOLATILE);
        }
    }
    if previous_tree {
        let first = start(&folder, 1);
        assert_eq!(value(&first, KEY, ""), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert!(book(&folder).tree_range().unwrap().is_some());
    }
    let middle = start(&folder, 2);
    let missing = |r: &Registry| {
        assert_eq!(r.open(None, &path(r"\Vendor"), 0).map(|_| ()), Err(Status::OBJECT_NAME_NOT_FOUND));
    };
    missing(&middle);
    let before = book(&folder).tree_range().unwrap();
    assert_eq!(before.is_some(), previous_tree);
    let data = vec![7; LONG as usize];
    set(&middle, "", "mine", &data);
    let held = shared.then_some(middle);
    let joined = start(&folder, 2);
    let after = book(&folder).tree_range().unwrap().unwrap();
    assert_ne!(before, Some(after));
    assert_eq!(after.0 != 0, shared);
    missing(&joined);
    drop((held, joined));
    let last = start(&folder, 3);
    assert_eq!(value(&last, "", "mine"), Ok(data));
    assert_eq!(value(&last, KEY, "other"), Ok(vec![3]));
    for name in ["", "choice"] {
        assert_eq!(value(&last, KEY, name), Err(Status::OBJECT_NAME_NOT_FOUND));
    }
    assert_eq!(last.open(None, &path(LEAF), 0).map(|_| ()), Err(Status::OBJECT_NAME_NOT_FOUND));
    Ok(())
}

#[test]
fn alone_from_entries() -> Result<(), Status> {
    across("absent-alone-entries", false, false)
}

#[test]
fn shared_from_entries() -> Result<(), Status> {
    across("absent-shared-entries", true, false)
}

#[test]
fn alone_from_tree() -> Result<(), Status> {
    across("absent-alone-tree", false, true)
}

#[test]
fn shared_from_tree() -> Result<(), Status> {
    across("absent-shared-tree", true, true)
}
