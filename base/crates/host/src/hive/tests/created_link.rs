// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 reglink.c 的 follow、itself、other_value 和 regshare.c 的 hears_same_value。
//! ADR 0318 第 4 条：让新种子的默认键和旧程序的链接重名，核对两份独立打开和重开。
use super::*;
use base_nt::registrar::REG_LINK;
use base_nt::registry::{OBJ_OPENLINK, REG_OPTION_CREATE_LINK};

fn seed() -> Registry {
    let source = plain();
    make(&source, r"\ALIAS", 0);
    set(&source, r"\ALIAS", "v", &[3]);
    let r = Registry::new("S-1-5-21-1");
    assert!(r.attach_seed(Arc::new(source.to_seed()), 77));
    r
}

fn updated(folder: &Folder) -> Registry {
    let r = seed();
    attach(&r, &folder.0, seed, || false, false, |_, _| ()).unwrap();
    r
}

fn create(r: &Registry) -> Result<(), Status> {
    make(r, r"\Dest", 0);
    set(r, r"\Dest", "v", &[9]);
    let link = make(r, r"\Alias", REG_OPTION_CREATE_LINK).0;
    let target: Vec<_> = path(r"\Dest").into_iter().flat_map(u16::to_le_bytes).collect();
    r.set_value(&link, &wide("SymbolicLinkValue"), REG_LINK, &target)
}

fn cycle(name: &str, long: bool, compact: bool) -> Result<(), Status> {
    let folder = Folder::new(name);
    {
        let old = process(&folder);
        create(&old)?;
        if long {
            set(&old, "", "pad", &vec![1; LONG as usize]);
        }
        if compact {
            drop(process(&folder));
        }
        assert_eq!(book(&folder).tree_range().unwrap().is_some(), compact);
    }
    for round in 0..3 {
        let r = updated(&folder);
        assert_eq!(value(&r, r"\Alias", "v"), Ok(vec![9]));
        let link = r.open(None, &path(r"\Alias"), OBJ_OPENLINK)?;
        assert_eq!(link.value(&wide("v")), Err(Status::OBJECT_NAME_NOT_FOUND));
        if round == 0 {
            let peer = updated(&folder);
            let held = peer.open(None, &path(r"\Dest"), 0)?;
            let event = Arc::new(base_nt::Event::default());
            let watch = OpenKey::new(held.clone(), 0);
            watch.watch(None, REG_NOTIFY_CHANGE_LAST_SET, true, event.clone())?;
            set(&r, r"\Alias", "late", &[7]);
            peer.fresh();
            assert!(event.is_set());
            assert_eq!(held.value(&wide("late")), Ok((3, vec![7])));
            make(&r, r"\Expire", REG_OPTION_VOLATILE);
        } else {
            assert_eq!(value(&r, r"\Alias", "late"), Ok(vec![7]));
            assert_eq!(value(&r, r"\Dest", "late"), Ok(vec![7]));
        }
        if round == 2 {
            r.delete(&link)?;
        }
    }
    let last = updated(&folder);
    assert_eq!(last.open(None, &path(r"\Alias"), OBJ_OPENLINK).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    assert_eq!(value(&last, r"\Dest", "late"), Ok(vec![7]));
    Ok(())
}

#[test]
fn short_tail() -> Result<(), Status> {
    cycle("alias-short", false, false)
}

#[test]
fn compact_before_upgrade() -> Result<(), Status> {
    cycle("alias-before", true, true)
}

#[test]
fn compact_after_upgrade() -> Result<(), Status> {
    cycle("alias-after", true, false)
}

// ADR 0318 第 4、6 条：重名时要先独占压短。写不完整不能继续接入。
#[test]
fn interrupted() -> Result<(), Status> {
    let folder = Folder::new("alias-interrupted");
    create(&process(&folder))?;
    let before = std::fs::read(folder.ledger()).unwrap();
    CHANGE.set(Some(Change::CutDraft));
    let r = seed();
    let result = attach(&r, &folder.0, seed, || false, false, |_, _| ());
    assert!(result.is_err() && !r.is_kept() && CHANGE.take().is_none());
    let after = std::fs::read(folder.ledger()).unwrap();
    assert_eq!(&before[HEAD as usize..], &after[HEAD as usize..]);
    assert_eq!(value(&updated(&folder), r"\Alias", "v"), Ok(vec![9]));
    Ok(())
}
