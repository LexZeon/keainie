// SPDX-License-Identifier: LGPL-2.1-or-later
//! reglink.c 的 through、make_through 和 regshare.c 的 hears_unvalue，ADR 0318 第 4 条。
//! 换种子时对照短账、长账和已经压短的树，再从另一份独立打开追写。
use super::*;
use base_nt::registrar::REG_LINK;
use base_nt::registry::REG_OPTION_CREATE_LINK;

fn seed(link: bool) -> Registry {
    let source = plain();
    make(&source, r"\Dest", 0);
    make(&source, r"\Dest\Deep", 0);
    set(&source, r"\Dest", "choice", &[3]);
    set(&source, r"\Dest\Deep", "keep", &[5]);
    if link {
        let key = make(&source, r"\App", REG_OPTION_CREATE_LINK).0;
        let target: Vec<_> = path(r"\Dest").into_iter().flat_map(u16::to_le_bytes).collect();
        source.set_value(&key, &wide("SymbolicLinkValue"), REG_LINK, &target).unwrap();
    } else {
        make(&source, r"\App", 0);
        make(&source, r"\App\Deep", 0);
        set(&source, r"\App\Deep", "keep", &[2]);
    }
    let r = Registry::new("S-1-5-21-1");
    assert!(r.attach_seed(Arc::new(source.to_seed()), 77));
    r
}
fn reopen(folder: &Folder, link: bool) -> Registry {
    let r = seed(link);
    attach(&r, &folder.0, || seed(link), || false, false, |_, _| ()).unwrap();
    r
}
fn cycle(name: &str, long: bool, compact: bool) -> Result<(), Status> {
    let folder = Folder::new(name);
    {
        let a = reopen(&folder, false);
        set(&a, r"\App", "choice", &[9]);
        let deep = a.open(None, &path(r"\App\Deep"), 0)?;
        a.delete_value(&deep, &wide("keep"))?;
        a.set_value(&deep, &[], 3, &[6])?;
        if long {
            set(&a, "", "pad", &vec![1; LONG as usize]);
        }
        if compact {
            drop(reopen(&folder, false));
        }
        assert_eq!(book(&folder).tree_range().unwrap().is_some(), compact);
    }
    for round in 0..3 {
        let a = reopen(&folder, true);
        assert_eq!(value(&a, r"\Dest", "choice"), Ok(vec![3]));
        assert_eq!(value(&a, r"\Dest\Deep", "keep"), Ok(vec![5]));
        assert_eq!(value(&a, r"\App\Deep", "keep"), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(value(&a, r"\App\Deep", ""), Ok(vec![6]));
        assert_eq!(value(&a, r"\App", "choice"), Ok(vec![9]));
        if round == 0 {
            let b = reopen(&folder, true);
            let dest = b.open(None, &path(r"\Dest"), 0)?;
            let event = Arc::new(base_nt::Event::default());
            let watched = OpenKey::new(dest, 0);
            watched.watch(None, REG_NOTIFY_CHANGE_LAST_SET, true, event.clone())?;
            set(&a, r"\App", "late", &[7]);
            b.fresh();
            assert_eq!(value(&b, r"\App", "late"), Ok(vec![7]));
            assert_eq!(value(&b, r"\Dest", "late"), Err(Status::OBJECT_NAME_NOT_FOUND));
            assert!(!event.is_set());
            set(&a, r"\Dest", "own", &[4]);
            b.fresh();
            assert!(event.is_set());
            make(&a, r"\Expire", REG_OPTION_VOLATILE);
        } else {
            assert_eq!(book(&folder).tree_range().unwrap().unwrap().0, 0);
            assert_eq!(value(&a, r"\App", "late"), Ok(vec![7]));
            assert_eq!(value(&a, r"\Dest", "own"), Ok(vec![4]));
            assert_eq!(value(&a, r"\App", "own"), Err(Status::OBJECT_NAME_NOT_FOUND));
        }
    }
    Ok(())
}
#[test]
fn short_tail() -> Result<(), Status> {
    cycle("link-short", false, false)
}
#[test]
fn compact_after_upgrade() -> Result<(), Status> {
    cycle("link-after", true, false)
}
#[test]
fn compact_before_upgrade() -> Result<(), Status> {
    cycle("link-before", true, true)
}
