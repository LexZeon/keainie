// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 regshare.c 的 made、gone、back、rename 和 ADR 0318 第 4 条。
//! 原来建键答新建。新种子才有同名项时，拿先压短再换种子作对照。
use super::*;

fn updated() -> Registry {
    seeded(&[
        (r"\APP", "Choice"),
        (r"\APP", "extra"),
        (r"\APP\Child", "base"),
        (r"\APP\Default", "default"),
        (r"\NEW", "another"),
        (r"\NEW\Child", "other"),
    ])
}

fn load(tree: Vec<u8>) -> Registry {
    let r = updated();
    r.lay_tree(Arc::new(tree), 0);
    r
}

fn compare(book: &Book, writer: &Registry) {
    let expected = load(writer.tree(&plain(), true));
    let bytes = book.0.lock().unwrap().clone();
    let mut r = updated();
    assert_eq!(r.follow_all(&bytes), bytes.len());
    for keep in [true, false, true] {
        assert_eq!(vendor(&r, true), vendor(&expected, true));
        r = load(r.tree(&updated(), keep));
    }
}

#[test]
fn deleted() -> Result<(), Status> {
    let book = Book::default();
    let r = process(&book);
    let held = make(&r, r"\App", 0)?.0;
    r.set_value(&held, &wide("choice"), 3, &[9])?;
    r.delete(&held)?;
    compare(&book, &r);
    Ok(())
}

#[test]
fn reused() -> Result<(), Status> {
    let book = Book::default();
    let r = process(&book);
    for i in 0..3 {
        let key = make(&r, r"\App", 0)?.0;
        r.set_value(&key, &wide("choice"), 3, &[i])?;
        let child = make(&r, r"\App\Child", 0)?.0;
        r.set_value(&child, &wide("mine"), 3, &[7])?;
        if i == 0 {
            r.rename(&key, &wide("New"))?;
        } else if i == 1 {
            r.delete(&child)?;
            r.delete(&key)?;
        }
    }
    compare(&book, &r);
    Ok(())
}

#[test]
fn moved() -> Result<(), Status> {
    let book = Book::default();
    let r = process(&book);
    let key = make(&r, r"\App", 0)?.0;
    let child = make(&r, r"\App\Child", 0)?.0;
    r.set_value(&child, &wide("mine"), 3, &[6])?;
    r.rename(&key, &wide("app"))?;
    r.rename(&key, &wide("New"))?;
    r.set_value(&key, &wide("late"), 3, &[7])?;
    r.rename(&key, &wide("Final"))?;
    compare(&book, &r);
    Ok(())
}

#[test]
fn child_removed() -> Result<(), Status> {
    let book = Book::default();
    let r = process(&book);
    let key = make(&r, r"\App", 0)?.0;
    r.set_value(&key, &wide("choice"), 3, &[9])?;
    let child = make(&r, r"\App\Child", 0)?.0;
    r.delete(&child)?;
    compare(&book, &r);
    Ok(())
}

#[test]
fn previous_default_replaced() -> Result<(), Status> {
    let book = Book::default();
    let r = process(&book);
    r.delete(&open(&r, r"\Two")?)?;
    let key = make(&r, r"\Two", 0)?.0;
    r.set_value(&key, &wide("own"), 3, &[9])?;
    compare(&book, &r);
    Ok(())
}

#[test]
fn still_here() -> Result<(), Status> {
    let book = Book::default();
    let r = process(&book);
    let key = make(&r, r"\App", 0)?.0;
    r.set_value(&key, &wide("choice"), 3, &[9])?;
    assert_eq!(set_dacl(&r, &key, 3), Status::SUCCESS);
    compare(&book, &r);
    Ok(())
}

// ADR 0369：成对记账的建键也要查重，删除后不能把描述符交给新种子。
#[test]
fn paired_creation() -> Result<(), Status> {
    let entry = Entry {
        path: wide(r"MACHINE\SOFTWARE\Vendor\aPp"),
        time: 123,
        what: What::Create { class: wide("类别"), volatile: false, link: false },
    };
    let security = crate::security::Given::everyone(7).for_key();
    let mut bytes = Vec::new();
    entry.write_with_security(&mut bytes, &security);
    assert!(!plain().may_overlap_seed(&bytes));
    assert!(updated().may_overlap_seed(&bytes));
    let r = updated();
    assert_eq!(r.replay_entries(&bytes), (bytes.len(), true));
    assert_eq!(open(&r, r"\App")?.security.handed(), security);
    Entry { what: What::Delete, ..entry }.write(&mut bytes);
    let r = updated();
    assert_eq!(r.replay_entries(&bytes), (bytes.len(), true));
    assert_eq!(vendor(&r, true), vendor(&updated(), true));
    Ok(())
}

// regshare.c 的 race、back：运行中开已有键仍用原键，删后重建才有新的身份。
#[test]
fn live_open() -> Result<(), Status> {
    let book = Book::default();
    let r = updated();
    r.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    let key = open(&r, r"\App")?;
    let (again, how) = make(&r, r"\app", 0)?;
    assert_eq!(how, REG_OPENED_EXISTING_KEY);
    assert!(Arc::ptr_eq(&key, &again));
    assert!(book.0.lock().unwrap().is_empty());
    Ok(())
}
