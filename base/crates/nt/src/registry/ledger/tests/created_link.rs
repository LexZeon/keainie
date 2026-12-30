// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 reglink.c 的 follow、itself、on_plain、unset，ADR 0318 第 4 条。
//! 旧程序新建了链接。新版种子才在同一处给普通键或另一条链接。
use super::*;

const LINK: &str = r"\Alias";

fn updated() -> Registry {
    seeded(&[(r"\ALIAS", "default"), (r"\ALIAS\Child", "extra")])
}

fn point(r: &Registry, name: &str, to: &str) -> Result<Arc<Key>, Status> {
    let key = make(r, name, REG_OPTION_CREATE_LINK)?.0;
    r.set_value(&key, &wide(view::LINK_VALUE), REG_LINK, &bytes(&wide(&format!("{HOME}{to}"))))?;
    Ok(key)
}

fn replay(book: &Book) -> Registry {
    let r = updated();
    let bytes = book.0.lock().unwrap();
    assert_eq!(r.follow_all(&bytes), bytes.len());
    r
}

fn load(tree: Vec<u8>) -> Registry {
    let r = updated();
    r.lay_tree(Arc::new(tree), 0);
    r
}

fn check(mut r: Registry, name: &str) -> Result<(), Status> {
    for keep in [true, false, true] {
        assert!(Arc::ptr_eq(&open(&r, name)?, &open(&r, r"\One")?));
        let link = r.open(None, &wide(&format!("{HOME}{name}")), OBJ_OPENLINK)?;
        assert!(lock(&link).children.is_empty());
        assert_eq!(link.value(&wide("default")), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(r.set_value(&link, &[], 3, &[8]), Err(Status::ACCESS_DENIED));
        assert_eq!(make(&r, name, REG_OPTION_CREATE_LINK).err(), Some(Status::OBJECT_NAME_COLLISION));
        assert!(Arc::ptr_eq(&open(&r, &format!(r"{name}\Deep"))?, &open(&r, r"\One\Deep")?));
        r = load(r.tree(&updated(), keep));
    }
    Ok(())
}

#[test]
fn entries() -> Result<(), Status> {
    let book = Book::default();
    point(&process(&book), LINK, r"\One")?;
    check(replay(&book), LINK)
}

#[test]
fn compacted() -> Result<(), Status> {
    let r = process(&Book::default());
    point(&r, LINK, r"\One")?;
    let bytes = r.tree(&plain(), true);
    // 未展开再压一次，和直接展开都要保留链接。
    check(load(load(bytes.clone()).tree(&updated(), false)), LINK)?;
    check(load(bytes), LINK)
}

#[test]
fn left_name() -> Result<(), Status> {
    for moved in [false, true] {
        let book = Book::default();
        let r = process(&book);
        let link = point(&r, LINK, r"\One")?;
        if moved {
            r.rename(&link, &wide("Final"))?;
        } else {
            r.delete(&link)?;
        }
        let after = replay(&book);
        assert_eq!(vendor(&after, true), vendor(&load(r.tree(&plain(), true)), true));
        if moved {
            check(after, r"\Final")?;
        }
    }
    Ok(())
}

#[test]
fn moved_to_alias() -> Result<(), Status> {
    let book = Book::default();
    let r = process(&book);
    let link = point(&r, r"\Tmp", r"\One")?;
    r.rename(&link, &wide("Alias"))?;
    let after = replay(&book);
    assert_eq!(open(&after, r"\Tmp").err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    check(after, LINK)
}

#[test]
fn no_target() -> Result<(), Status> {
    let fresh = || {
        let source = plain();
        point(&source, LINK, r"\Two").unwrap();
        let r = Registry::new(USER);
        assert!(r.attach_seed(Arc::new(source.to_seed()), 77));
        r
    };
    let book = Book::default();
    let old = process(&book);
    let key = make(&old, LINK, REG_OPTION_CREATE_LINK)?.0;
    for _ in 0..2 {
        let entries = fresh();
        entries.follow_all(&book.0.lock().unwrap());
        let compact = fresh();
        compact.lay_tree(Arc::new(old.tree(&plain(), true)), 0);
        for r in [entries, compact] {
            assert_eq!(open(&r, LINK).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
            let k = r.open(None, &wide(&format!("{HOME}{LINK}")), OBJ_OPENLINK)?;
            assert!(lock(&k).link);
        }
        old.set_value(&key, &wide(view::LINK_VALUE), REG_LINK, &bytes(&wide(HOME)))?;
        old.delete_value(&key, &wide(view::LINK_VALUE))?;
    }
    Ok(())
}

#[test]
fn nested() -> Result<(), Status> {
    let book = Book::default();
    let r = process(&book);
    make(&r, LINK, 0)?;
    point(&r, r"\Alias\Child", r"\One")?;
    check(replay(&book), r"\Alias\Child")
}

#[test]
#[ignore = "手动量自建链接的开账与压短"]
fn cost() -> Result<(), Status> {
    let book = Book::default();
    let writer = process(&book);
    let paths: Vec<_> = (0..64).map(|i| format!(r"\Alias{i}")).collect();
    for path in &paths {
        point(&writer, path, r"\One")?;
    }
    let all: Vec<_> = paths.iter().map(|path| (path.as_str(), "default")).collect();
    let entries = book.0.lock().unwrap();
    for added in [&[][..], &all] {
        let base = seeded(added);
        let mut times = [0; 15];
        for t in &mut times {
            let r = seeded(added);
            let start = std::time::Instant::now();
            assert_eq!(r.follow_all(&entries), entries.len());
            let tree = r.tree(&base, false);
            *t = start.elapsed().as_micros();
            assert!(!tree.is_empty());
        }
        times.sort_unstable();
        eprintln!("{} 处重名，回放和压短 {} 微秒", added.len(), times[7]);
    }
    Ok(())
}

// ADR 0318 第 4 条：第一版删过默认值，第二版整条路径暂缺，程序建成链接。
// 第三版默认键回来时，第一版的删除不能让链接退回普通键。
#[test]
fn prior_unset() -> Result<(), Status> {
    let book = Book::default();
    let first = updated();
    first.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    first.delete_value(&open(&first, LINK)?, &wide("default"))?;
    let second = process(&book);
    point(&second, LINK, r"\One")?;
    check(load(second.tree(&plain(), false)), LINK)?;
    check(replay(&book), LINK)
}

// ADR 0369：新建和描述符一起记下，指向后来改过的目标。
#[test]
fn paired_creation() -> Result<(), Status> {
    let entry = Entry {
        path: wide(r"MACHINE\SOFTWARE\Vendor\Alias"),
        time: 123,
        what: What::Create { class: wide("类别"), volatile: false, link: true },
    };
    let security = crate::security::Given::everyone(7).for_key();
    let mut records = Vec::new();
    entry.write_with_security(&mut records, &security);
    assert!(!plain().may_overlap_seed(&records));
    assert!(updated().may_overlap_seed(&records));
    let r = updated();
    assert_eq!(r.replay_entries(&records), (records.len(), true));
    for r in [load(r.tree(&updated(), false)), r] {
        let link = r.open(None, &wide(&format!("{HOME}{LINK}")), OBJ_OPENLINK)?;
        assert_eq!(link.security.handed(), security);
        assert_eq!(link.class, wide("类别"));
        for target in [r"\Two", r"\One"] {
            r.set_value(&link, &wide(view::LINK_VALUE), REG_LINK, &bytes(&wide(&format!("{HOME}{target}"))))?;
            assert!(Arc::ptr_eq(&open(&r, LINK)?, &open(&r, target)?));
        }
    }
    Ok(())
}

// regshare.c 的 passing 和 ADR 0318 第 5 条：临时链接到期后仍用原来的普通键。
#[test]
fn temporary() -> Result<(), Status> {
    let book = Book::default();
    let r = process(&book);
    make(&r, LINK, REG_OPTION_CREATE_LINK | REG_OPTION_VOLATILE)?;
    for current in [replay(&book), load(r.tree(&plain(), true))] {
        assert_eq!(open(&current, LINK).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(vendor(&load(current.tree(&updated(), false)), true), vendor(&updated(), true));
    }
    Ok(())
}
