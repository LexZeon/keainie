// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 regshare.c 的 rename、rename_old、rename_new，ADR 0318 第 4 条。
//! 对照先压短再换种子和直接拿新种子回放，程序写的跟着走，新增的默认项仍可见。
use super::*;

fn updated() -> Registry {
    seeded(&[(r"\NEW", "choice"), (r"\NEW", "extra"), (r"\NEW\Child", "extra"), (r"\NEW\Default", "extra")])
}

fn replay(book: &Book, r: Registry) -> Registry {
    let bytes = book.0.lock().unwrap().clone();
    assert_eq!(r.follow_all(&bytes), bytes.len());
    r
}

fn load(tree: Vec<u8>) -> Registry {
    let r = updated();
    r.lay_tree(Arc::new(tree), 0);
    r
}

fn write(r: &Registry, old: &str) -> Result<Arc<Key>, Status> {
    let key = make(r, old, 0)?.0;
    r.set_value(&key, &wide("Choice"), 3, &[9])?;
    r.set_value(&key, &[], 3, &[8])?;
    let child = make(r, &format!(r"{old}\Child"), 0)?.0;
    r.set_value(&child, &wide("mine"), 3, &[6])?;
    r.rename(&key, &wide("New"))?;
    r.set_value(&key, &wide("after"), 3, &[4])?;
    Ok(key)
}

fn compare(old: &str) -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    write(&a, old)?;
    let expected = load(a.tree(&plain(), true));
    let mut r = replay(&book, updated());
    for keep in [true, false, true] {
        let read = |name: &str| open(&r, r"\New")?.value(&wide(name));
        assert_eq!(read("choice"), Ok((3, vec![9])));
        assert_eq!(read("extra"), Ok((1, vec![1, 2, 3])));
        assert_eq!(open(&r, old).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(vendor(&r, true), vendor(&expected, true));
        r = load(r.tree(&updated(), keep));
    }
    Ok(())
}

#[test]
fn earlier_destination() -> Result<(), Status> {
    compare(r"\Tmp")
}
#[test]
fn later_destination() -> Result<(), Status> {
    compare(r"\App")
}
#[test]
fn moved_default_with_unopened_children() -> Result<(), Status> {
    compare(r"\One")
}

#[test]
fn source_in_tree_rename_in_tail() -> Result<(), Status> {
    let a = plain();
    let key = make(&a, r"\Old", 0)?.0;
    a.set_value(&key, &wide("Choice"), 3, &[9])?;
    let tree = a.tree(&plain(), true);
    let b = from_tree(tree.clone());
    let tail = Book::default();
    b.attach(Box::new(Reader(tail.clone(), AtomicUsize::new(0))));
    let key = open(&b, r"\Old")?;
    b.rename(&key, &wide("New"))?;
    b.set_value(&key, &wide("after"), 3, &[7])?;
    let r = replay(&tail, load(tree));
    assert_eq!(open(&r, r"\New")?.value(&wide("choice")), Ok((3, vec![9])));
    assert_eq!(vendor(&r, true), vendor(&load(b.tree(&plain(), true)), true));
    Ok(())
}

#[test]
fn live_collision_still_fails() -> Result<(), Status> {
    let r = updated();
    let old = open(&r, r"\One")?;
    assert_eq!(r.rename(&old, &wide("New")), Err(Status::ACCESS_DENIED));
    assert_eq!(vendor(&r, true), vendor(&updated(), true));
    Ok(())
}

#[test]
#[ignore = "手动量改名回放和压短"]
fn cost() -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    let names: Vec<_> = (0..128).map(|i| format!(r"\New{i}")).collect();
    let more: Vec<_> = names.iter().map(|s| (s.as_str(), "extra")).collect();
    for i in 0..128 {
        let key = make(&a, &format!(r"\Tmp{i}"), 0)?.0;
        a.set_value(&key, &wide("choice"), 3, &[9])?;
        a.rename(&key, &wide(&format!("New{i}")))?;
    }
    let bytes = book.0.lock().unwrap().clone();
    for additions in [&[][..], &more] {
        let base = seeded(additions);
        let mut times = [0; 15];
        let mut size = 0;
        for t in &mut times {
            let r = seeded(additions);
            let start = std::time::Instant::now();
            assert_eq!(r.follow_all(&bytes), bytes.len());
            size = r.tree(&base, false).len();
            *t = start.elapsed().as_micros();
        }
        times.sort_unstable();
        eprintln!("同名 {} 把，回放压短 {} 微秒，树 {} 字节", additions.len(), times[7], size);
    }
    Ok(())
}

// regshare.c 的 rename、gone，ADR 0318 第 4 条。中间只借过的新名字不带走默认项。
#[test]
fn intermediate_name() -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    let held = write(&a, r"\Tmp")?;
    a.rename(&held, &wide("neW"))?;
    a.rename(&held, &wide("Final"))?;
    let r = replay(&book, updated());
    assert_eq!(open(&r, r"\New")?.value(&wide("choice")), Ok((1, vec![1, 2, 3])));
    assert_eq!(open(&r, r"\Final")?.value(&wide("choice")), Ok((3, vec![9])));
    assert_eq!(vendor(&r, true), vendor(&load(a.tree(&plain(), true)), true));
    Ok(())
}

#[test]
fn removed_before_reopen() -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    let held = write(&a, r"\Tmp")?;
    a.delete(&open(&a, r"\New\Child")?)?;
    a.delete(&held)?;
    let r = replay(&book, updated());
    assert_eq!(vendor(&r, true), vendor(&updated(), true));
    Ok(())
}

#[test]
fn repeated_destination() -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    let held = write(&a, r"\Tmp")?;
    a.rename(&held, &wide("OtherName"))?;
    let next = write(&a, r"\Tmp")?;
    a.set_value(&next, &wide("Choice"), 3, &[11])?;
    a.rename(&next, &wide("NEW"))?;
    let r = replay(&book, updated());
    assert_eq!(open(&r, r"\New")?.value(&wide("choice")), Ok((3, vec![11])));
    assert_eq!(vendor(&r, true), vendor(&load(a.tree(&plain(), true)), true));
    Ok(())
}

// 先写描述符、改名后还在，易失子键只留到独占压短。
#[test]
fn descriptor_and_volatile_child() -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    let key = make(&a, r"\Tmp", 0)?.0;
    assert_eq!(set_dacl(&a, &key, 7), Status::SUCCESS);
    make(&a, r"\Tmp\Passing", REG_OPTION_VOLATILE)?;
    a.rename(&key, &wide("New"))?;
    let r = replay(&book, updated());
    assert_eq!(key.security.handed(), open(&r, r"\New")?.security.handed());
    assert_eq!(vendor(&r, true), vendor(&load(a.tree(&plain(), true)), true));
    assert_eq!(vendor(&load(r.tree(&updated(), false)), true), vendor(&load(a.tree(&plain(), false)), true));
    Ok(())
}
