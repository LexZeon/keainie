// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0262、0318 第 4 条，regshare.c 的 child_writes：程序改过的值要留到下一次。
//! 用三份种子模拟换运行时。第二份里一项正好和程序写的一样，另一项始终没动过。
use super::*;

const KEY: &str = r"\Vendor";

fn seeded(default: u8) -> Registry {
    let source = plain();
    let key = make(&source, KEY, 0).0;
    for name in ["choice", "system"] {
        key.set_value(&wide(name), 3, &[default]).unwrap();
    }
    let registry = Registry::new("S-1-5-21-1");
    assert!(registry.attach_seed(Arc::new(source.to_seed()), 77));
    registry
}

fn start(folder: &Folder, default: u8) -> Registry {
    let registry = seeded(default);
    attach(&registry, &folder.0, || seeded(default), || false, false, |_, _| ()).unwrap();
    registry
}

fn across_seeds(name: &str, shared: bool, previous_tree: bool) {
    let folder = Folder::new(name);
    {
        let first = start(&folder, 1);
        set(&first, KEY, "CHOICE", &[2]);
        if previous_tree {
            make(&first, r"\Temp", REG_OPTION_VOLATILE);
        }
    }
    if previous_tree {
        let original = start(&folder, 1);
        assert_eq!(value(&original, KEY, "choice"), Ok(vec![2]));
        assert!(book(&folder).tree_range().unwrap().is_some());
    }
    let middle = start(&folder, 2);
    let before = book(&folder).tree_range().unwrap();
    // 展开这把键，不能只测整段照抄。第二次打开时一定要压短。
    set(&middle, KEY, "other", &vec![8; LONG as usize]);
    let held = shared.then_some(middle);
    let joined = start(&folder, 2);
    let after = book(&folder).tree_range().unwrap().unwrap();
    assert_ne!(before, Some(after));
    assert_eq!(after.0 != 0, shared);
    assert_eq!(value(&joined, KEY, "choice"), Ok(vec![2]));
    drop((held, joined));
    let last = start(&folder, 3);
    assert_eq!(value(&last, KEY, "other"), Ok(vec![8; LONG as usize]));
    assert_eq!(value(&last, KEY, "system"), Ok(vec![3]));
    assert_eq!(value(&last, KEY, "choice"), Ok(vec![2]));
}

#[test]
fn alone_from_entries() {
    across_seeds("alone-entries", false, false);
}

#[test]
fn alone_from_tree() {
    across_seeds("alone-tree", false, true);
}

#[test]
fn shared_from_entries() {
    across_seeds("shared-entries", true, false);
}

#[test]
fn shared_from_tree() {
    across_seeds("shared-tree-seed", true, true);
}
