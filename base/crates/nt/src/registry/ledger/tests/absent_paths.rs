// SPDX-License-Identifier: LGPL-2.1-or-later
//! regshare.c 的 hears_unvalue、gone、tree，ADR 0318 第 4 条。
//! 换种子属于底座，末版从头读原账作对照。中间不能凭空多出一层空键。
use super::*;

const KEY: &str = r"\App\Options\Deep";
const LEAF: &str = r"\App\Options\Deep\Leaf";
fn first() -> Registry {
    seeded(&[(KEY, "Écho"), (KEY, ""), (LEAF, "old")])
}
fn last() -> Registry {
    seeded(&[(KEY, "ÉCHO"), (KEY, ""), (KEY, "other"), (LEAF, "new"), (r"\App\New", "added")])
}
fn join(r: Registry, book: &Book) -> Registry {
    r.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    r
}
fn changes(value: bool, child: bool) -> Result<(Registry, Book), Status> {
    let book = Book::default();
    let r = join(first(), &book);
    if value {
        let key = open(&r, KEY)?;
        r.delete_value(&key, &wide("éCHO"))?;
        r.delete_value(&key, &[])?;
    }
    if child {
        r.delete(&open(&r, LEAF)?)?;
    }
    Ok((r, book))
}
fn compare(book: &Book, bytes: Vec<u8>) -> Result<(), Status> {
    let expected = join(last(), book);
    let got = last();
    got.lay_tree(Arc::new(bytes), 0);
    assert_eq!(tell(&open(&got, r"\App")?, true, false), tell(&open(&expected, r"\App")?, true, false));
    Ok(())
}
fn cycle(tree: bool, value: bool, child: bool) -> Result<(), Status> {
    let (a, book) = changes(value, child)?;
    let mut r = if tree { from_tree(a.tree(&first(), true)) } else { join(plain(), &book) };
    let mut size = None;
    for keep in [true, false, true] {
        assert_eq!(open(&r, r"\App").map(|_| ()), Err(Status::OBJECT_NAME_NOT_FOUND));
        let bytes = r.tree(&plain(), keep);
        assert_eq!(*size.get_or_insert(bytes.len()), bytes.len());
        compare(&book, bytes.clone())?;
        r = from_tree(bytes);
    }
    Ok(())
}
#[test]
fn values_only() -> Result<(), Status> {
    cycle(false, true, false)
}
#[test]
fn child_only() -> Result<(), Status> {
    cycle(false, false, true)
}
#[test]
fn compact_before_switch() -> Result<(), Status> {
    cycle(true, true, true)
}
#[test]
fn quiet_missing_path() -> Result<(), Status> {
    let reader = plain();
    let root = open(&reader, "")?;
    let written = lock(&root).written;
    let event = Arc::new(crate::Event::default());
    let handle = OpenKey::new(root.clone(), 0);
    handle.watch(None, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, true, event.clone())?;
    let (_, book) = changes(true, true)?;
    let r = join(reader, &book);
    assert!(!event.is_set());
    assert_eq!(lock(&root).written, written);
    assert_eq!(tell(&root, true, false), tell(&open(&plain(), "")?, true, false));
    compare(&book, r.tree(&plain(), false))?;
    make(&r, r"\App", 0)?;
    assert!(event.is_set());
    Ok(())
}
fn many(measure: bool) -> Result<(), Status> {
    let names: Vec<_> = (0..256).map(|i| format!(r"\Missing\Branch\Key{i}")).collect();
    let fields: Vec<_> = names.iter().map(|name| (name.as_str(), "x")).collect();
    let book = Book::default();
    let a = join(seeded(&fields), &book);
    for path in &names {
        a.delete_value(&open(&a, path)?, &wide("x"))?;
    }
    let r = join(plain(), &book);
    let base = plain();
    let tree = r.tree(&base, true);
    if measure {
        let mut times = [0; 15];
        for t in &mut times {
            let start = std::time::Instant::now();
            for _ in 0..10 {
                std::hint::black_box(r.tree(&base, true));
            }
            *t = start.elapsed().as_nanos() / 10;
        }
        times.sort_unstable();
        eprintln!("树 {} 字节，压短 {} 纳秒", tree.len(), times[7]);
    } else {
        let next = seeded(&fields);
        next.lay_tree(Arc::new(tree), 0);
        for path in &names {
            assert_eq!(open(&next, path)?.value(&wide("X")), Err(Status::OBJECT_NAME_NOT_FOUND));
        }
    }
    Ok(())
}
#[test]
fn siblings() -> Result<(), Status> {
    many(false)
}
#[test]
#[ignore = "手动量中间种子缺 256 把键时压短的开销"]
fn cost() -> Result<(), Status> {
    many(true)
}

#[test]
fn positive_sibling_requires_only_its_own_path() -> Result<(), Status> {
    let (a, book) = changes(true, true)?;
    let mine = make(&a, r"\App\Options\Mine", 0)?.0;
    a.set_value(&mine, &[], 3, &[8])?;
    for r in [from_tree(a.tree(&first(), true)), join(plain(), &book)] {
        assert_eq!(open(&r, r"\App\Options\Mine")?.value(&[]), Ok((3, vec![8])));
        assert!(open(&r, KEY).is_err());
        compare(&book, r.tree(&plain(), false))?;
    }
    Ok(())
}

#[test]
fn parent_returns_one_level_at_a_time() -> Result<(), Status> {
    let (_, book) = changes(true, true)?;
    let mut bytes = join(plain(), &book).tree(&plain(), false);
    for path in [r"\App", r"\App\Options", r"\App", r"\App\Options"] {
        let seed = || seeded(&[(path, "here")]);
        let r = seed();
        r.lay_tree(Arc::new(bytes), 0);
        assert!(open(&r, path)?.value(&wide("here")).is_ok());
        assert!(open(&r, KEY).is_err());
        bytes = r.tree(&seed(), true);
        compare(&book, bytes.clone())?;
    }
    Ok(())
}

#[test]
fn writes_after_an_absent_branch() -> Result<(), Status> {
    let (a, book) = changes(true, true)?;
    let r = join(plain(), &book);
    let b = from_tree(r.tree(&plain(), false));
    let tail = Book::default();
    let b = join(b, &tail);
    let key = open(&a, KEY)?;
    a.set_value(&key, &wide("Écho"), 3, &[7])?;
    let pos = [r"\App", r"\App\Options", KEY];
    for path in pos {
        b.create(None, &wide(&format!("{HOME}{path}")), &[], 0, 0)?;
    }
    b.set_value(&open(&b, KEY)?, &wide("Écho"), 3, &[7])?;
    for now in [r, b] {
        assert_eq!(open(&now, KEY)?.value(&wide("Écho")), Ok((3, vec![7])));
        compare(&book, now.tree(&plain(), false))?;
    }
    Ok(())
}

#[test]
fn deletion_of_a_whole_branch_supersedes_its_children() -> Result<(), Status> {
    let (a, book) = changes(true, true)?;
    let b = join(plain(), &book);
    a.delete(&open(&a, KEY)?)?;
    b.fresh();
    compare(&book, b.tree(&plain(), false))?;
    Ok(())
}

/// regshare.c 的 rename：改过名的整棵子树跟着走，包括未展开过的子键。
#[test]
fn renamed_branch_keeps_untouched_children() -> Result<(), Status> {
    let r = first();
    r.rename(&open(&r, r"\App")?, &wide("Moved"))?;
    let next = from_tree(r.tree(&first(), true));
    assert_eq!(open(&next, r"\Moved\Options\Deep\Leaf")?.value(&wide("old")), Ok((1, vec![1, 2, 3])));
    Ok(())
}

/// regshare.c 的 rename：后来移入同名位置的键，不受原来那把的删值影响。
#[test]
fn rename_to_a_missing_path() -> Result<(), Status> {
    let (_, book) = changes(true, true)?;
    let r = join(plain(), &book);
    for path in [r"\New", r"\New\Options", r"\New\Options\Deep"] {
        make(&r, path, 0)?;
    }
    r.set_value(&open(&r, r"\New\Options\Deep")?, &[], 3, &[42])?;
    r.rename(&open(&r, r"\New")?, &wide("App"))?;
    let mut next = from_tree(r.tree(&plain(), true));
    for _ in 0..2 {
        assert_eq!(open(&next, KEY)?.value(&[]), Ok((3, vec![42])));
        next = from_tree(next.tree(&plain(), false));
    }
    Ok(())
}

/// ADR 0318 第 4、5 条：临时同名键只活到本轮结束，不能带走以前的删除。
#[test]
fn volatile_key_does_not_consume_deletions() -> Result<(), Status> {
    let (_, book) = changes(true, true)?;
    let r = from_tree(join(plain(), &book).tree(&plain(), true));
    let (temp, _) = make(&r, r"\App", REG_OPTION_VOLATILE)?;
    r.set_value(&temp, &wide("session"), 3, &[9])?;
    let mut shared = from_tree(r.tree(&plain(), true));
    for _ in 0..2 {
        assert_eq!(open(&shared, r"\App")?.value(&wide("session")), Ok((3, vec![9])));
        assert_eq!(open(&shared, KEY).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
        let after = shared.tree(&plain(), false);
        assert!(open(&from_tree(after.clone()), r"\App").is_err());
        compare(&book, after)?;
        shared = from_tree(shared.tree(&plain(), true));
    }
    compare(&book, r.tree(&plain(), false))
}

/// ADR 0318 第 4 条：只开到父键再压短，未触及的缺席分支仍可整段沿用。
#[test]
fn untouched_branch_stays_lazy() -> Result<(), Status> {
    let (a, book) = changes(true, true)?;
    let r = from_tree(a.tree(&first(), true));
    let parent = open(&r, "")?;
    let absent = lock(&parent)
        .overrides
        .as_ref()
        .and_then(|o| o.absent.get(&wide("APP")))
        .cloned()
        .ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    assert!(raw_lock(&absent).seed.is_some());
    compare(&book, r.tree(&plain(), false))?;
    assert!(raw_lock(&absent).seed.is_some());
    Ok(())
}
