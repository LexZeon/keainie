// SPDX-License-Identifier: LGPL-2.1-or-later
//! regshare.c 的 hears_unvalue 和 ADR 0318 第 4 条。中间一版恰好没给已删的两个值。
//! 让开门的另一份在这版压短，换回带默认项的版本时仍然没有，旁边的值照常更新。
use super::*;

const KEY: &str = r"\Vendor";

fn start(folder: &Folder, version: u8) -> Registry {
    let seed = || {
        let source = plain();
        let key = make(&source, KEY, 0).0;
        key.set_value(&wide("other"), 3, &[version]).unwrap();
        if version != 2 {
            for name in ["", "Choice"] {
                key.set_value(&wide(name), 3, &[version]).unwrap();
            }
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
    let before = book(&folder).tree_range().unwrap();
    assert_eq!(before.is_some(), previous_tree);
    let data = vec![7; LONG as usize];
    set(&middle, KEY, "mine", &data);
    let held = shared.then_some(middle);
    let joined = start(&folder, 2);
    let after = book(&folder).tree_range().unwrap().unwrap();
    assert_ne!(before, Some(after));
    assert_eq!(after.0 != 0, shared);
    assert_eq!(value(&joined, KEY, "other"), Ok(vec![2]));
    drop((held, joined));
    let last = start(&folder, 3);
    assert_eq!(value(&last, KEY, "mine"), Ok(data));
    assert_eq!(value(&last, KEY, "other"), Ok(vec![3]));
    for name in ["", "choice"] {
        assert_eq!(value(&last, KEY, name), Err(Status::OBJECT_NAME_NOT_FOUND));
    }
    Ok(())
}

#[test]
fn alone_from_entries() -> Result<(), Status> {
    across("unset-alone-entries", false, false)
}

#[test]
fn shared_from_entries() -> Result<(), Status> {
    across("unset-shared-entries", true, false)
}

#[test]
fn alone_from_tree() -> Result<(), Status> {
    across("unset-alone-tree", false, true)
}

#[test]
fn shared_from_tree() -> Result<(), Status> {
    across("unset-shared-tree", true, true)
}
