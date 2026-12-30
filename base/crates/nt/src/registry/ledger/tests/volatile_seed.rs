// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 regshare.c 的 passing、passing_stay、passing_pass，ADR 0318 第 4、5 条。
//! 用新种子读上轮临时数据。活着时只看临时键，全部退出后只看新版的常驻项。
use super::*;

const TEMP: &str = r"\Session";
const LEAF: &str = r"\Session\Child";
fn updated() -> Registry {
    seeded(&[(r"\SESSION", "choice"), (r"\SESSION", "new"), (r"\SESSION\Default", "child")])
}
fn replay(book: &Book) -> Registry {
    let r = updated();
    r.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    r
}
fn load(bytes: Vec<u8>) -> Registry {
    let r = updated();
    r.lay_tree(Arc::new(bytes), 0);
    r
}
fn write(r: &Registry, at: &str) -> Result<Arc<Key>, Status> {
    let key = make(r, at, REG_OPTION_VOLATILE)?.0;
    r.set_value(&key, &wide("choice"), 3, &[9])?;
    r.set_value(&key, &[], 3, &[7])?;
    Ok(key)
}
fn previous(book: &Book) -> Result<Registry, Status> {
    let r = process(book);
    write(&r, TEMP)?;
    write(&r, LEAF)?;
    Ok(r)
}
fn check(previous: &Registry, mut r: Registry) -> Result<(), Status> {
    for _ in 0..3 {
        assert_eq!(open(&r, TEMP)?.value(&wide("new")), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(vendor(&r, true), vendor(previous, true));
        assert_eq!(make(&r, r"\Session\Stay", 0).err(), Some(Status::CHILD_MUST_BE_VOLATILE));
        let expired = r.tree(&updated(), false);
        assert!(!tree::has_volatile(&expired));
        assert_eq!(vendor(&load(expired), true), vendor(&updated(), true));
        r = load(r.tree(&updated(), true));
    }
    Ok(())
}
#[test]
fn entries() -> Result<(), Status> {
    let book = Book::default();
    let a = previous(&book)?;
    check(&a, replay(&book))
}
#[test]
fn shared() -> Result<(), Status> {
    let a = previous(&Book::default())?;
    check(&a, load(a.tree(&plain(), true)))
}
#[test]
fn unopened() -> Result<(), Status> {
    let a = previous(&Book::default())?;
    let r = load(a.tree(&plain(), true));
    assert_eq!(vendor(&load(r.tree(&updated(), false)), true), vendor(&updated(), true));
    Ok(())
}
#[test]
fn rename_into_new_default() -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    let temp = write(&a, r"\OtherName")?;
    a.rename(&temp, &wide("Session"))?;
    a.set_value(&temp, &[], 3, &[8])?;
    check(&a, replay(&book))
}
#[test]
fn rename_away_and_delete() -> Result<(), Status> {
    for rename in [true, false] {
        let book = Book::default();
        let a = process(&book);
        let temp = write(&a, TEMP)?;
        if rename {
            a.rename(&temp, &wide("Away"))?;
            a.set_value(&temp, &[], 3, &[4])?;
        } else {
            a.delete(&temp)?;
        }
        let r = replay(&book);
        assert_eq!(open(&r, TEMP)?.value(&wide("choice")), Ok((1, vec![1, 2, 3])));
        if rename {
            assert_eq!(open(&r, r"\Away")?.value(&[]), Ok((3, vec![4])));
        }
        assert_eq!(vendor(&load(r.tree(&updated(), false)), true), vendor(&updated(), true));
    }
    Ok(())
}
// RegCreateKeyExW：给已有常驻键传 VOLATILE 仍然只是打开。不能改公开入口。
#[test]
fn live_open() -> Result<(), Status> {
    let r = updated();
    let (key, how) = make(&r, TEMP, REG_OPTION_VOLATILE)?;
    assert_eq!(how, REG_OPENED_EXISTING_KEY);
    r.set_value(&key, &[], 3, &[7])?;
    assert_eq!(open(&load(r.tree(&updated(), false)), TEMP)?.value(&[]), Ok((3, vec![7])));
    Ok(())
}
#[test]
#[ignore = "手动量旧账 128 把临时键撞新默认键，回放并独占压短"]
fn cost() -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    let paths: Vec<_> = (0..128).map(|i| format!(r"\Session{i}")).collect();
    let fields: Vec<_> = paths.iter().map(|p| (p.as_str(), "choice")).collect();
    for p in &paths {
        write(&a, p)?;
    }
    let seed = seeded(&fields);
    let bytes = book.0.lock().unwrap();
    let mut times = [0; 15];
    let mut len = 0;
    for time in &mut times {
        let r = seeded(&fields);
        let start = std::time::Instant::now();
        assert_eq!(r.follow_all(&bytes), bytes.len());
        let tree = r.tree(&seed, false);
        *time = start.elapsed().as_micros();
        len = tree.len();
    }
    times.sort_unstable();
    eprintln!("回放和压短 {} 微秒，树 {len} 字节", times[7]);
    Ok(())
}

// ADR 0318：曾在缺席的路径下记过删除。临时键到期、改名或删除都不能吞掉那一笔。
#[test]
fn earlier_deletions() -> Result<(), Status> {
    for from_tree in [false, true] {
        let book = Book::default();
        let first = replay(&book);
        first.delete_value(&open(&first, TEMP)?, &wide("choice"))?;
        first.delete(&open(&first, r"\Session\Default")?)?;
        let second = process(&book);
        write(&second, TEMP)?;
        let mut r = if from_tree { load(second.tree(&plain(), true)) } else { replay(&book) };
        for _ in 0..2 {
            assert_eq!(open(&r, TEMP)?.value(&[]), Ok((3, vec![7])));
            let after = load(r.tree(&updated(), false));
            let check = |r: &Registry| -> Result<(), Status> {
                let key = open(r, TEMP)?;
                assert_eq!(key.value(&wide("new")), Ok((1, vec![1, 2, 3])));
                assert_eq!(key.value(&wide("choice")), Err(Status::OBJECT_NAME_NOT_FOUND));
                assert_eq!(open(r, r"\Session\Default").err(), Some(Status::OBJECT_NAME_NOT_FOUND));
                Ok(())
            };
            check(&after)?;
            let bytes = r.tree(&updated(), true);
            r.delete(&open(&r, TEMP)?)?;
            check(&r)?;
            r = load(bytes);
        }
    }
    Ok(())
}

#[test]
fn rename_between_two_defaults() -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    let key = write(&a, TEMP)?;
    for name in ["SESSION", "Before", "After", "Session"] {
        a.rename(&key, &wide(name))?;
        a.set_value(&key, &[], 3, &[(name.len()) as u8])?;
    }
    let seed = || seeded(&[(TEMP, "one"), (r"\Before", "two"), (r"\After", "three")]);
    let r = seed();
    r.attach(Box::new(Reader(book, AtomicUsize::new(0))));
    assert_eq!(open(&r, TEMP)?.value(&[]), Ok((3, vec![7])));
    let next = seed();
    next.lay_tree(Arc::new(r.tree(&seed(), false)), 0);
    assert_eq!(vendor(&next, true), vendor(&seed(), true));
    Ok(())
}
