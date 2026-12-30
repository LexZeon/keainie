// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 regshare.c 的 made、gone、back、rename，ADR 0318 第 4 条。
//! 旧程序新建后删掉或改走的名字，新种子才在这里给默认项。
use super::*;

fn seed() -> Registry {
    let source = plain();
    make(&source, r"\APP", 0);
    make(&source, r"\APP\Default", 0);
    set(&source, r"\APP", "Choice", &[3]);
    let r = Registry::new("S-1-5-21-1");
    assert!(r.attach_seed(Arc::new(source.to_seed()), 77));
    r
}

fn updated(folder: &Folder) -> Registry {
    let r = seed();
    attach(&r, &folder.0, seed, || false, false, |_, _| ()).unwrap();
    r
}

fn cycle(name: &str, rename: bool, large: bool, compact: bool) -> Result<(), Status> {
    let folder = Folder::new(name);
    {
        let old = process(&folder);
        let key = make(&old, r"\App", 0).0;
        old.set_value(&key, &wide("Choice"), 3, &[9])?;
        if rename {
            old.rename(&key, &wide("Final"))?;
            old.set_value(&key, &wide("late"), 3, &[4])?;
        } else {
            old.delete(&key)?;
        }
        if large {
            set(&old, "", "pad", &vec![1; LONG as usize]);
        }
        if compact {
            drop(process(&folder));
        }
        assert_eq!(book(&folder).tree_range().unwrap().is_some(), compact);
    }
    for round in 0..3 {
        let r = updated(&folder);
        assert_eq!(value(&r, r"\App", "Choice"), Ok(vec![3]));
        r.open(None, &path(r"\App\Default"), 0)?;
        if rename {
            assert_eq!(value(&r, r"\Final", "Choice"), Ok(vec![9]));
            assert_eq!(value(&r, r"\Final", "late"), Ok(vec![4]));
            assert_eq!(r.open(None, &path(r"\Final\Default"), 0).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        }
        if round == 0 {
            let peer = updated(&folder);
            let held = peer.open(None, &path(r"\App"), 0)?;
            set(&r, r"\App", "more", &[8]);
            peer.fresh();
            assert_eq!(held.value(&wide("more")), Ok((3, vec![8])));
            make(&r, r"\Expire", REG_OPTION_VOLATILE);
        } else {
            assert_eq!(value(&r, r"\App", "more"), Ok(vec![8]));
        }
    }
    Ok(())
}

#[test]
fn short_tail() -> Result<(), Status> {
    cycle("created-short", false, false, false)
}
#[test]
fn moved_source() -> Result<(), Status> {
    cycle("created-moved", true, false, false)
}
#[test]
fn compact_after_upgrade() -> Result<(), Status> {
    cycle("created-after", false, true, false)
}
#[test]
fn compact_before_upgrade() -> Result<(), Status> {
    cycle("created-before", true, true, true)?;
    cycle("created-before-delete", false, true, true)
}

// 升级后才删的是已经合并的键。下次重开不能恢复刚删掉的默认项。
#[test]
fn deleted_after_upgrade() -> Result<(), Status> {
    let folder = Folder::new("created-kept");
    {
        let old = process(&folder);
        make(&old, r"\App", 0);
        set(&old, r"\App", "choice", &[9]);
    }
    {
        let r = updated(&folder);
        assert_eq!(value(&r, r"\App", "choice"), Ok(vec![9]));
        r.delete(&r.open(None, &path(r"\App\Default"), 0)?)?;
        r.delete(&r.open(None, &path(r"\App"), 0)?)?;
    }
    assert_eq!(updated(&folder).open(None, &path(r"\App"), 0).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    Ok(())
}

#[test]
#[ignore = "手动量没有重名时的短账开门"]
fn cost() {
    let folder = Folder::new("created-cost");
    {
        let r = process(&folder);
        for i in 0..64 {
            make(&r, &format!(r"\Tmp{i}"), 0);
        }
    }
    let mut times = [0; 15];
    for t in &mut times {
        let start = Instant::now();
        for _ in 0..5 {
            drop(process(&folder));
        }
        *t = start.elapsed().as_micros() / 5;
    }
    times.sort_unstable();
    assert!(book(&folder).tree_range().unwrap().is_none());
    eprintln!("无重名短账开门 {} 微秒", times[7]);
}

// ADR 0318 第 4、6 条：本轮合并尚未落盘，不能让后续写入混入旧账。
#[test]
fn interrupted() -> Result<(), Status> {
    for (shared, large) in [(false, false), (true, false), (true, true)] {
        let folder = Folder::new("created-interrupted");
        let old = process(&folder);
        let key = make(&old, r"\App", 0).0;
        old.set_value(&key, &wide("choice"), 3, &[9])?;
        old.delete(&key)?;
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
        assert_eq!(value(&updated(&folder), r"\App", "Choice"), Ok(vec![3]));
    }
    Ok(())
}

// ADR 0318 第 4 条：旧树后另记的建键和删除，换次开机后仍要查。
#[test]
fn after_old_tree() -> Result<(), Status> {
    let folder = Folder::new("created-tree");
    {
        let old = process(&folder);
        set(&old, "", "pad", &vec![1; LONG as usize]);
    }
    {
        let old = process(&folder);
        assert!(book(&folder).tree_range().unwrap().is_some());
        let key = make(&old, r"\App", 0).0;
        old.delete(&key)?;
    }
    book(&folder).head.word(BOOT).store(0, Ordering::Relaxed);
    let r = updated(&folder);
    assert_eq!(value(&r, r"\App", "Choice"), Ok(vec![3]));
    assert_eq!(value(&r, "", "pad"), Ok(vec![1; LONG as usize]));
    Ok(())
}
