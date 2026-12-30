// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 4 条和 regshare.c 的 hears_unvalue、order_again、spell_again。
//! 用新种子逐笔回放作对照，同时比值的有无、拼法、次序和内容。
use super::*;

const KEY: &str = r"\One\Deep";

fn first() -> Registry {
    seeded(&[(KEY, ""), (KEY, "Écho")])
}
fn last() -> Registry {
    seeded(&[(KEY, ""), (KEY, "ÉCHO"), (KEY, "extra")])
}
fn join(r: Registry, book: &Book) -> Registry {
    r.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    r
}
fn compare(book: &Book, tree: Vec<u8>) -> Result<(), Status> {
    let expected = join(last(), book);
    let actual = last();
    actual.lay_tree(Arc::new(tree), 0);
    let read = |r: &Registry| {
        let k = open(r, KEY)?;
        let state = lock(&k);
        Ok::<_, Status>(state.values.iter().map(|v| (v.name.clone(), v.kind, v.data.clone())).collect::<Vec<_>>())
    };
    assert_eq!(read(&actual)?, read(&expected)?);
    Ok(())
}

fn round_trip(tree: bool, write: bool, readd: bool) -> Result<(), Status> {
    let book = Book::default();
    let a = join(first(), &book);
    let key = open(&a, KEY)?;
    for name in [wide("éCHO"), vec![]] {
        if write {
            a.set_value(&key, &name, 3, &[7])?;
        }
        a.delete_value(&key, &name)?;
    }
    if readd {
        a.set_value(&key, &wide("Écho"), 3, &[8])?;
    }
    let mut middle = if tree { from_tree(a.tree(&first(), true)) } else { join(plain(), &book) };
    let mut size = None;
    for keep in [false, true, false] {
        let key = open(&middle, KEY)?;
        assert_eq!(key.value(&[]), Err(Status::OBJECT_NAME_NOT_FOUND));
        let bytes = middle.tree(&plain(), keep);
        assert_eq!(*size.get_or_insert(bytes.len()), bytes.len());
        compare(&book, bytes.clone())?;
        middle = from_tree(bytes);
    }
    Ok(())
}

#[test]
fn missing_during_replay() -> Result<(), Status> {
    round_trip(false, false, false)
}
#[test]
fn missing_when_expanding_tree() -> Result<(), Status> {
    round_trip(true, false, false)
}
#[test]
fn changed_then_removed() -> Result<(), Status> {
    round_trip(false, true, false)
}
#[test]
fn deleted_then_readded_at_same_position() -> Result<(), Status> {
    for tree in [false, true] {
        round_trip(tree, false, true)?;
    }
    Ok(())
}

#[test]
fn failed_delete_does_not_hide_future_default() -> Result<(), Status> {
    let a = plain();
    let key = open(&a, KEY)?;
    assert_eq!(a.delete_value(&key, &[]), Err(Status::OBJECT_NAME_NOT_FOUND));
    a.set_value(&key, &wide("mine"), 3, &[7])?;
    let next = last();
    next.lay_tree(Arc::new(a.tree(&plain(), true)), 0);
    assert_eq!(open(&next, KEY)?.value(&[]), Ok((1, vec![1, 2, 3])));
    Ok(())
}

#[test]
fn missing_replay_is_quiet_but_retained() -> Result<(), Status> {
    let book = Book::default();
    let writer = join(first(), &book);
    let reader = join(plain(), &book);
    let key = open(&reader, KEY)?;
    let before = lock(&key).written;
    let handle = OpenKey::new(key.clone(), 0);
    let event = Arc::new(crate::Event::default());
    handle.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone())?;
    let source = open(&writer, KEY)?;
    writer.delete_value(&source, &[])?;
    reader.fresh();
    assert!(!event.is_set());
    assert_eq!(lock(&key).written, before);
    compare(&book, reader.tree(&plain(), false))?;
    writer.delete_value(&source, &wide("Y"))?;
    reader.fresh();
    assert!(event.is_set());
    Ok(())
}

fn many(measure: bool) -> Result<(), Status> {
    let names: Vec<_> = (0..512).map(|i| format!("V{i}")).collect();
    let all: Vec<_> = names.iter().map(|name| (KEY, name.as_str())).collect();
    let rest: Vec<_> = all.iter().skip(1).step_by(2).copied().collect();
    let book = Book::default();
    let a = join(seeded(&all), &book);
    let key = open(&a, KEY)?;
    for (_, name) in all.iter().step_by(2) {
        a.delete_value(&key, &wide(name))?;
    }
    let base = seeded(&rest);
    let middle = join(seeded(&rest), &book);
    let tree = middle.tree(&base, true);
    if measure {
        let mut times = [0; 15];
        for t in &mut times {
            let start = std::time::Instant::now();
            for _ in 0..10 {
                std::hint::black_box(middle.tree(&base, true));
            }
            *t = start.elapsed().as_nanos() / 10;
        }
        times.sort_unstable();
        eprintln!("树 {} 字节，压短 {} 纳秒", tree.len(), times[7]);
    } else {
        let next = seeded(&all);
        next.lay_tree(Arc::new(tree), 0);
        let key = open(&next, KEY)?;
        assert_eq!(lock(&key).values.len(), 257);
        for (i, name) in names.iter().enumerate() {
            assert_eq!(key.value(&wide(name)).is_ok(), i % 2 == 1);
        }
    }
    Ok(())
}

#[test]
fn indexed() -> Result<(), Status> {
    many(false)
}
#[test]
#[ignore = "手动量中间那份种子缺了 256 项时压短的开销"]
fn cost() -> Result<(), Status> {
    many(true)
}

/// ADR 0318 第 4 条：新建键上没有默认项，不为程序自己用过的每个临时名字占地方。
#[test]
fn temporary_values_in_new_key() -> Result<(), Status> {
    let r = plain();
    let base = plain();
    let key = make(&r, r"\Temporary", 0)?.0;
    let size = r.tree(&base, true).len();
    for i in 0..128 {
        let name = wide(&format!("v{i}"));
        r.set_value(&key, &name, 3, &[])?;
        r.delete_value(&key, &name)?;
    }
    assert_eq!(r.tree(&base, true).len(), size);
    Ok(())
}

/// ADR 0318 第 7 条：迟填前回放删除，填完又压短，下一次仍不能把被删项填回来。
#[test]
fn filled_between_compactions() -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    let key = a.open(None, &wide(FONTS_KEY), 0)?;
    let fill = |k: &Key| k.fill(vec![(wide("Bold"), 1, vec![1]), (wide("Other"), 1, vec![2])]);
    fill(&key);
    a.delete_value(&key, &wide("BOLD"))?;
    let b = process(&book);
    let mut tree = b.tree(&plain(), true);
    for _ in 0..3 {
        let c = from_tree(tree);
        let key = c.open(None, &wide(FONTS_KEY), 0)?;
        fill(&key);
        assert_eq!(key.value(&wide("bold")), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(key.value(&wide("other")), Ok((1, vec![2])));
        tree = c.tree(&plain(), false);
    }
    Ok(())
}
