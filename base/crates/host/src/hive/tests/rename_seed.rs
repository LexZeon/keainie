// SPDX-License-Identifier: LGPL-2.1-or-later
//! regshare.c 的 rename、rename_old、rename_new，ADR 0318 第 4 条。
//! 同一笔改名，分别在换种子前后压短，核对实盘重开、另开一份追写和旧名重用。
use super::*;

fn seed() -> Registry {
    let source = plain();
    make(&source, r"\NEW", 0);
    make(&source, r"\NEW\Default", 0);
    set(&source, r"\NEW", "Choice", &[3]);
    let r = Registry::new("S-1-5-21-1");
    assert!(r.attach_seed(Arc::new(source.to_seed()), 77));
    r
}
fn updated(folder: &Folder) -> Registry {
    let r = seed();
    attach(&r, &folder.0, seed, || false, false, |_, _| ()).unwrap();
    r
}

fn reopen(name: &str, compact_before: bool, large: bool) -> Result<(), Status> {
    let folder = Folder::new(name);
    {
        let old = process(&folder);
        let key = make(&old, r"\Tmp", 0).0;
        old.set_value(&key, &wide("choice"), 3, &[9])?;
        make(&old, r"\Tmp\Child", 0);
        set(&old, r"\Tmp\Child", "", &[6]);
        old.rename(&key, &wide("New"))?;
        old.set_value(&key, &wide("late"), 3, &[4])?;
        if large {
            set(&old, "", "pad", &vec![5; LONG as usize]);
        }
        if compact_before {
            drop(process(&folder));
        }
        assert_eq!(book(&folder).tree_range().unwrap().is_some(), compact_before);
    }
    for round in 0..3 {
        let r = updated(&folder);
        assert_eq!(value(&r, r"\New", "choice"), Ok(vec![9]));
        assert_eq!(value(&r, r"\New", "Late"), Ok(vec![4]));
        assert_eq!(value(&r, r"\New\Child", ""), Ok(vec![6]));
        r.open(None, &path(r"\New\Default"), 0)?;
        if round == 0 {
            assert_eq!(r.open(None, &path(r"\Tmp"), 0).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
            assert!(book(&folder).tree_range().unwrap().is_some());
            let peer = updated(&folder);
            let held = peer.open(None, &path(r"\New"), 0)?;
            assert!(make(&r, r"\Tmp", 0).1);
            set(&r, r"\Tmp", "choice", &[7]);
            set(&r, r"\New", "more", &[8]);
            peer.fresh();
            assert_eq!(held.value(&wide("more")), Ok((3, vec![8])));
            make(&r, r"\Expire", REG_OPTION_VOLATILE);
        } else {
            assert_eq!(book(&folder).tree_range().unwrap().unwrap().0, 0);
            assert_eq!(value(&r, r"\New", "more"), Ok(vec![8]));
            assert_eq!(value(&r, r"\Tmp", "choice"), Ok(vec![7]));
        }
    }
    Ok(())
}

#[test]
fn short_tail() -> Result<(), Status> {
    reopen("rename-short", false, false)
}
#[test]
fn compact_after_upgrade() -> Result<(), Status> {
    reopen("rename-after", false, true)
}
#[test]
fn compact_before_upgrade() -> Result<(), Status> {
    reopen("rename-before", true, true)
}

// regshare.c 的 gone、rename：升级后程序看到的是合并好的键。
// 后续再删、再改名，不能被当成上一轮借过的中间名。
#[test]
fn delete_after_upgrade() -> Result<(), Status> {
    let folder = Folder::new("rename-delete");
    {
        let r = process(&folder);
        let key = make(&r, r"\Tmp", 0).0;
        r.rename(&key, &wide("New"))?;
    }
    {
        let r = updated(&folder);
        r.delete(&r.open(None, &path(r"\New\Default"), 0)?)?;
        r.delete(&r.open(None, &path(r"\New"), 0)?)?;
    }
    let r = updated(&folder);
    assert_eq!(r.open(None, &path(r"\New"), 0).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    Ok(())
}

#[test]
fn move_again_after_upgrade() -> Result<(), Status> {
    let folder = Folder::new("rename-again");
    {
        let r = process(&folder);
        let key = make(&r, r"\Tmp", 0).0;
        r.rename(&key, &wide("New"))?;
    }
    {
        let r = updated(&folder);
        let key = r.open(None, &path(r"\New"), 0)?;
        r.rename(&key, &wide("Final"))?;
    }
    let r = updated(&folder);
    assert_eq!(value(&r, r"\Final", "Choice"), Ok(vec![3]));
    assert_eq!(r.open(None, &path(r"\New"), 0).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    Ok(())
}

// ADR 0318 第 1、4、6 条：换账没成功不能接着写，保留原账给下次独占开门。
fn interrupted(shared: bool, large: bool) -> Result<(), Status> {
    let folder = Folder::new("rename-interrupted");
    let old = process(&folder);
    let key = make(&old, r"\Tmp", 0).0;
    old.set_value(&key, &wide("choice"), 3, &[9])?;
    old.rename(&key, &wide("New"))?;
    if large {
        set(&old, "", "pad", &vec![1; LONG as usize]);
    }
    let held = shared.then_some(old);
    let before = std::fs::read(folder.ledger()).unwrap();
    if !shared {
        CHANGE.set(Some(Change::CutDraft));
    }
    let r = seed();
    let mut began = false;
    let result = attach(&r, &folder.0, seed, || false, false, |_, _| began = true);
    assert!(result.is_err());
    assert!(!began && !r.is_kept() && CHANGE.take().is_none());
    let after = std::fs::read(folder.ledger()).unwrap();
    assert_eq!(book(&folder).tree_range().unwrap(), None);
    assert_eq!(&before[HEAD as usize..], &after[HEAD as usize..]);
    drop(held);
    assert_eq!(value(&updated(&folder), r"\New", "Choice"), Ok(vec![9]));
    Ok(())
}
#[test]
fn truncated_draft() -> Result<(), Status> {
    interrupted(false, false)
}
#[test]
fn mixed_seeds() -> Result<(), Status> {
    interrupted(true, false)?;
    interrupted(true, true)
}

#[test]
fn unrelated_rename_does_not_compact() -> Result<(), Status> {
    let folder = Folder::new("rename-ordinary");
    {
        let r = process(&folder);
        let key = make(&r, r"\Tmp", 0).0;
        r.rename(&key, &wide("Other"))?;
    }
    let r = updated(&folder);
    r.open(None, &path(r"\Other"), 0)?;
    assert_eq!(book(&folder).tree_range().unwrap(), None);
    Ok(())
}
