// SPDX-License-Identifier: LGPL-2.1-or-later
//! regshare.c 的 gone、back、back_new 和 ADR 0318 第 4 条：新键不接被删的那把。
//! 换运行时后，逐笔读和压短后读必须一样。新种子在被删的名字下多给一层，旁边也加一项。
use super::*;

const OLD: &str = r"\App";
fn original() -> Registry {
    seeded(&[(OLD, "old")])
}
fn updated() -> Registry {
    seeded(&[(OLD, "old"), (OLD, "added"), (r"\App\Extra", "default"), (r"\Two", "added")])
}
fn connected(r: Registry, book: &Book) -> Registry {
    r.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    r
}
fn replace(r: &Registry, name: &str) -> Result<(), Status> {
    let held = open(r, OLD)?;
    r.delete(&held)?;
    let (key, how) = r.create(Some(&open(r, "")?), &wide(name), &[], 0, 0)?;
    assert_eq!(how, REG_CREATED_NEW_KEY);
    assert_eq!(held.value(&wide("old")), Err(Status::KEY_DELETED));
    r.set_value(&key, &wide("mine"), 3, &[5])
}
fn compare(book: &Book, tree: Vec<u8>) {
    let expected = connected(updated(), book);
    let got = updated();
    got.lay_tree(Arc::new(tree), 0);
    let read = |r: &Registry| {
        assert!(open(r, r"\Two").unwrap().value(&wide("added")).is_ok());
        open(r, OLD).map(|key| {
            let get = |s| key.value(&wide(s));
            (key.name(), get("mine"), get("old"), get("added"), open(r, r"\App\Extra").is_ok())
        })
    };
    assert_eq!(read(&got), read(&expected));
}
#[test]
fn same_name_and_class() -> Result<(), Status> {
    let book = Book::default();
    let writer = connected(original(), &book);
    let reader = connected(original(), &book);
    let held = open(&reader, OLD)?;
    replace(&writer, "App")?;
    reader.fresh();
    assert!(held.is_deleted());
    for r in [writer, reader] {
        compare(&book, r.tree(&original(), true));
    }
    Ok(())
}
#[test]
fn between_delete_and_create() -> Result<(), Status> {
    let book = Book::default();
    let a = connected(original(), &book);
    a.delete(&open(&a, OLD)?)?;
    let b = original();
    b.lay_tree(Arc::new(a.tree(&original(), false)), 0);
    let b = connected(b, &Book::default());
    for r in [&a, &b] {
        let (key, how) = r.create(Some(&open(r, "")?), &wide("App"), &[], 0, 0)?;
        assert_eq!(how, REG_CREATED_NEW_KEY);
        r.set_value(&key, &wide("mine"), 3, &[5])?;
    }
    compare(&book, b.tree(&original(), false));
    Ok(())
}
#[test]
fn absent_in_middle_seed() -> Result<(), Status> {
    for rebuild in [false, true] {
        let book = Book::default();
        let a = connected(original(), &book);
        if rebuild {
            replace(&a, "aPP")?;
        } else {
            a.delete(&open(&a, OLD)?)?;
        }
        for b in [from_tree(a.tree(&original(), true)), connected(plain(), &book)] {
            let _ = open(&b, OLD);
            compare(&book, b.tree(&plain(), false));
        }
    }
    Ok(())
}
#[test]
fn many_rounds() -> Result<(), Status> {
    let book = Book::default();
    let a = connected(original(), &book);
    replace(&a, "App")?;
    let mut tree = a.tree(&original(), true);
    for (expand, middle) in [(false, true), (true, false), (false, false), (true, true)] {
        let seed = if middle { plain } else { original };
        let b = seed();
        b.lay_tree(Arc::new(tree), 0);
        if expand {
            assert_eq!(open(&b, OLD)?.value(&wide("mine")), Ok((3, vec![5])));
        }
        tree = b.tree(&seed(), true);
    }
    compare(&book, tree);
    Ok(())
}
#[test]
fn removing_temporary_names_does_not_grow_the_tree() -> Result<(), Status> {
    let r = plain();
    let mut size = None;
    for i in 0..128 {
        let (key, _) = make(&r, &format!(r"\tmp{i}"), 0)?;
        r.delete(&key)?;
        let current = r.tree(&plain(), true).len();
        assert_eq!(*size.get_or_insert(current), current);
    }
    Ok(())
}
#[test]
#[ignore = "手动量同名重建后压短"]
fn cost() -> Result<(), Status> {
    let names: Vec<_> = (0..512).map(|i| format!(r"\Key{i}")).collect();
    let more: Vec<_> = names.iter().map(|path| (path.as_str(), "old")).collect();
    let base = seeded(&more);
    let r = seeded(&more);
    for name in names.iter().step_by(2) {
        r.delete(&open(&r, name)?)?;
        r.create(None, &wide(&format!("{HOME}{name}")), &[], 0, 0)?;
    }
    let len = r.tree(&base, true).len();
    let mut times = [0; 15];
    for t in &mut times {
        let start = std::time::Instant::now();
        for _ in 0..10 {
            std::hint::black_box(r.tree(&base, true));
        }
        *t = start.elapsed().as_nanos() / 10;
    }
    times.sort_unstable();
    eprintln!("键状态 {} 字节，树 {len} 字节，压短 {} 纳秒", std::mem::size_of::<State>(), times[7]);
    Ok(())
}

// regshare.c 的 rename：旧句柄跟到新名。占用原名的空类键不能和移走的那把混合。
#[test]
fn reuse_after_rename() -> Result<(), Status> {
    let book = Book::default();
    let a = connected(original(), &book);
    let held = open(&a, OLD)?;
    a.rename(&held, &wide("Moved"))?;
    let (key, how) = a.create(Some(&open(&a, "")?), &wide("App"), &[], 0, 0)?;
    assert_eq!(how, REG_CREATED_NEW_KEY);
    a.set_value(&key, &wide("mine"), 3, &[5])?;
    assert_eq!(held.value(&wide("old"))?, (1, vec![1, 2, 3]));
    compare(&book, a.tree(&original(), false));
    Ok(())
}

// ADR 0318 第 5 条：共享时是新键，全部关完后只剩原来的删除。
#[test]
fn volatile_replacement_expires_without_restoring_defaults() -> Result<(), Status> {
    let a = original();
    a.delete(&open(&a, OLD)?)?;
    a.create(Some(&open(&a, "")?), &wide("App"), &[], 0, REG_OPTION_VOLATILE)?;
    let b = from_tree(a.tree(&original(), true));
    assert!(open(&b, OLD)?.value(&wide("old")).is_err());
    let c = updated();
    c.lay_tree(Arc::new(b.tree(&plain(), false)), 0);
    assert_eq!(open(&c, OLD).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    Ok(())
}

// ADR 0318 第 4 条：前面一笔改值可能先把暂缺的键补出来。它仍是原来那把。
#[test]
fn absent_when_replaying_writes_before_delete() -> Result<(), Status> {
    let book = Book::default();
    let a = connected(original(), &book);
    a.set_value(&open(&a, OLD)?, &wide("old"), 3, &[7])?;
    replace(&a, "App")?;
    let middle = connected(plain(), &book);
    assert_eq!(open(&middle, OLD)?.value(&wide("mine")), Ok((3, vec![5])));
    compare(&book, middle.tree(&plain(), false));
    Ok(())
}
