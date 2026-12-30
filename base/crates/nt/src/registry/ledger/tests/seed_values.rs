// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318 第 4 条：改动树和逐笔回放在下一份种子上也要读到同一份程序设置。
use super::*;

fn defaults(n: usize, byte: u8) -> Registry {
    let source = plain();
    let key = open(&source, r"\One\Deep").unwrap();
    for i in 0..n {
        key.set_value(&name(i), 3, &[byte; 16]).unwrap();
    }
    let r = Registry::new(USER);
    assert!(r.attach_seed(Arc::new(source.to_seed()), 77));
    r
}

fn name(i: usize) -> Vec<u16> {
    if i == 0 {
        Vec::new()
    } else {
        wide(&format!("item{i}"))
    }
}

fn edited(n: usize) -> (Registry, Book) {
    let book = Book::default();
    let r = defaults(n, 1);
    r.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    let key = open(&r, r"\One\Deep").unwrap();
    for i in (0..n).step_by(2) {
        r.set_value(&key, &name(i), 3, &[2; 16]).unwrap();
    }
    (r, book)
}

fn round_trip(n: usize, from_tree: bool, expand: bool) {
    let (source, book) = edited(n);
    let middle = defaults(n, 2);
    if from_tree {
        middle.lay_tree(Arc::new(source.tree(&defaults(n, 1), false)), 0);
    } else {
        middle.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    }
    if expand {
        let key = open(&middle, r"\One\Deep").unwrap();
        assert_eq!(key.value(&[]), Ok((3, vec![2; 16])));
    }
    let actual = defaults(n, 3);
    actual.lay_tree(Arc::new(middle.tree(&defaults(n, 2), true)), 0);
    let expected = defaults(n, 3);
    expected.attach(Box::new(Reader(book, AtomicUsize::new(0))));
    let read = |r: &Registry| {
        let key = open(r, r"\One\Deep").unwrap();
        (0..n).map(|i| key.value(&name(i)).unwrap().1[0]).collect::<Vec<_>>()
    };
    assert_eq!(read(&actual), read(&expected));
}

#[test]
fn replay_on_matching_seed() {
    round_trip(4, false, true);
}

#[test]
fn expand_tree_on_matching_seed() {
    round_trip(4, true, true);
}

#[test]
fn unopened_tree_on_matching_seed() {
    round_trip(4, true, false);
}

#[test]
fn indexed_values() {
    round_trip(96, false, true);
}

/// regshare.c 的 hears_same_value：从来没改变过的值不能因一次相同写入而固定下来。
#[test]
fn same_write_is_still_a_noop() -> Result<(), Status> {
    let book = Book::default();
    let a = defaults(3, 1);
    a.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    let key = open(&a, r"\One\Deep")?;
    a.set_value(&key, &wide("ITEM1"), 3, &[1; 16])?;
    assert!(book.0.lock().unwrap().is_empty());
    a.set_value(&key, &[], 3, &[5])?;
    let b = defaults(3, 2);
    b.lay_tree(Arc::new(a.tree(&defaults(3, 1), true)), 0);
    let after = open(&b, r"\One\Deep")?;
    assert_eq!(after.value(&name(1)), Ok((3, vec![2; 16])));
    assert_eq!(after.value(&[]), Ok((3, vec![5])));
    Ok(())
}

#[test]
#[ignore = "手动量压短时和种子同值的开销"]
fn compaction_cost() {
    let n = 512;
    let (_, book) = edited(n);
    for byte in [1, 2] {
        let r = defaults(n, byte);
        r.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
        let base = defaults(n, byte);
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
        eprintln!("默认 {byte}，值结构 {}，树 {len} 字节，压短 {} 纳秒", std::mem::size_of::<Value>(), times[7]);
    }
}

/// regshare.c 的 hears_same_value 和 spell_other：回放只补记值的来处，不重发通知或换拼法。
#[test]
fn matching_replay_is_quiet() -> Result<(), Status> {
    let book = Book::default();
    let a = defaults(4, 1);
    let b = defaults(4, 2);
    for r in [&a, &b] {
        r.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    }
    let held = open(&b, r"\One\Deep")?;
    let before = lock(&held).written;
    let handle = OpenKey::new(held.clone(), 0);
    let event = Arc::new(crate::Event::default());
    handle.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone())?;
    let key = open(&a, r"\One\Deep")?;
    a.set_value(&key, &wide("ITEM1"), 3, &[2; 16])?;
    b.fresh();
    assert!(!event.is_set());
    assert_eq!(lock(&held).written, before);
    assert_eq!(lock(&held).values.named(&name(1)).unwrap().name, name(1));
    let c = defaults(4, 3);
    c.lay_tree(Arc::new(b.tree(&defaults(4, 2), true)), 0);
    assert_eq!(open(&c, r"\One\Deep")?.value(&name(1)), Ok((3, vec![2; 16])));
    a.set_value(&key, &name(1), 3, &[4])?;
    b.fresh();
    assert!(event.is_set());
    Ok(())
}

/// ADR 0318：改过再写回原数据是两笔真改动。按键删除、按值删除都不能带回先前的值。
#[test]
fn return_to_original_then_delete() -> Result<(), Status> {
    let a = defaults(4, 1);
    let key = open(&a, r"\One\Deep")?;
    for byte in [7, 1] {
        a.set_value(&key, &name(1), 3, &[byte; 16])?;
    }
    let b = defaults(4, 2);
    b.lay_tree(Arc::new(a.tree(&defaults(4, 1), true)), 0);
    let key = open(&b, r"\One\Deep")?;
    assert_eq!(key.value(&name(1)), Ok((3, vec![1; 16])));
    b.delete_value(&key, &name(1))?;
    let c = defaults(4, 3);
    c.lay_tree(Arc::new(b.tree(&defaults(4, 2), false)), 0);
    let key = open(&c, r"\One\Deep")?;
    assert_eq!(key.value(&name(1)), Err(Status::OBJECT_NAME_NOT_FOUND));
    c.delete(&key)?;
    let d = defaults(4, 4);
    d.lay_tree(Arc::new(c.tree(&defaults(4, 3), false)), 0);
    assert_eq!(open(&d, r"\One\Deep").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
    Ok(())
}
