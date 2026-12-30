// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 reglink 的 through、make_through、itself，ADR 0318 第 4 条。
//! 账上记的是当时解完链接的路径。换种子不能把旧写入、删除再转给新目标。
use super::*;

const OLD: &str = r"\App";
const LEAF: &str = r"\App\Deep";
const DEST: &str = r"\Two";
fn before() -> Registry {
    seeded(&[(OLD, "choice"), (LEAF, "keep")])
}
fn updated(target: &str) -> Registry {
    let source = seeded(&[(DEST, "choice"), (r"\Two\Deep", "keep")]);
    let link = make(&source, OLD, REG_OPTION_CREATE_LINK).unwrap().0;
    source.set_value(&link, &wide(view::LINK_VALUE), REG_LINK, &bytes(&wide(&format!(r"{HOME}{target}")))).unwrap();
    let r = Registry::new(USER);
    assert!(r.attach_seed(Arc::new(source.to_seed()), 77));
    r
}
fn writer(book: &Book) -> Registry {
    let r = before();
    r.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    r
}
fn replay(book: &Book, target: &str) -> Registry {
    let r = updated(target);
    let bytes = book.0.lock().unwrap().clone();
    assert_eq!(r.follow_all(&bytes), bytes.len());
    r
}
fn load(tree: Vec<u8>, target: &str) -> Registry {
    let r = updated(target);
    r.lay_tree(Arc::new(tree), 0);
    r
}
fn unchanged(r: &Registry) -> Result<(), Status> {
    assert_eq!(open(r, DEST)?.value(&wide("choice")), Ok((1, vec![1, 2, 3])));
    assert_eq!(tell(&open(r, DEST)?, true, false), tell(&open(&updated(DEST), DEST)?, true, false));
    Ok(())
}
#[test]
fn replace_value() -> Result<(), Status> {
    let book = Book::default();
    let a = writer(&book);
    a.set_value(&open(&a, OLD)?, &wide("choice"), 3, &[9])?;
    for target in [DEST, r"\Missing", OLD] {
        let mut r = replay(&book, target);
        for keep in [true, false] {
            unchanged(&r)?;
            assert_eq!(open(&r, OLD)?.value(&wide("choice")), Ok((3, vec![9])));
            assert_eq!(vendor(&r, true), vendor(&load(a.tree(&before(), true), target), true));
            r = load(r.tree(&updated(target), keep), target);
        }
    }
    Ok(())
}
#[test]
fn delete_value_and_branch() -> Result<(), Status> {
    let book = Book::default();
    let a = writer(&book);
    a.delete_value(&open(&a, OLD)?, &wide("choice"))?;
    a.delete(&open(&a, LEAF)?)?;
    let r = replay(&book, DEST);
    unchanged(&r)?;
    assert_eq!(open(&r, LEAF).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    assert_eq!(vendor(&r, true), vendor(&load(a.tree(&before(), true), DEST), true));
    Ok(())
}
#[test]
fn below_link() -> Result<(), Status> {
    let book = Book::default();
    let a = writer(&book);
    a.set_value(&open(&a, LEAF)?, &[], 3, &[8])?;
    let child = make(&a, r"\App\Child", 0)?.0;
    a.set_value(&child, &wide("mine"), 3, &[7])?;
    for target in [DEST, r"\Missing", OLD] {
        let r = replay(&book, target);
        unchanged(&r)?;
        assert_eq!(open(&r, LEAF)?.value(&[]), Ok((3, vec![8])));
        assert_eq!(vendor(&r, true), vendor(&load(a.tree(&before(), true), target), true));
    }
    Ok(())
}
#[test]
fn create_empty() -> Result<(), Status> {
    let book = Book::default();
    let a = process(&book);
    make(&a, OLD, 0)?;
    for r in [replay(&book, DEST), load(a.tree(&plain(), true), DEST)] {
        assert_eq!(open(&r, OLD)?.value(&wide("choice")), Err(Status::OBJECT_NAME_NOT_FOUND));
        assert_eq!(lock(open(&r, OLD)?.as_ref()).values.len(), 0);
        unchanged(&r)?;
    }
    Ok(())
}
#[test]
fn ordinary_value_named_like_target() -> Result<(), Status> {
    let book = Book::default();
    let a = writer(&book);
    let name = wide(view::LINK_VALUE);
    a.set_value(&open(&a, OLD)?, &name, 3, &[1, 2])?;
    for r in [replay(&book, DEST), load(a.tree(&before(), true), DEST)] {
        assert_eq!(open(&r, OLD)?.value(&name), Ok((3, vec![1, 2])));
        unchanged(&r)?;
    }
    Ok(())
}
#[test]
fn actual_link() -> Result<(), Status> {
    let book = Book::default();
    let a = updated(DEST);
    a.attach(Box::new(Reader(book.clone(), AtomicUsize::new(0))));
    let child = make(&a, r"\App\Child", 0)?.0;
    a.set_value(&child, &[], 3, &[7])?;
    let link = a.open(None, &wide(&format!(r"{HOME}{OLD}")), OBJ_OPENLINK)?;
    let name = wide(view::LINK_VALUE);
    a.set_value(&link, &name, REG_LINK, &bytes(&wide(&format!(r"{HOME}\One"))))?;
    let r = replay(&book, DEST);
    assert!(Arc::ptr_eq(&open(&r, OLD)?, &open(&r, r"\One")?));
    assert_eq!(open(&r, r"\Two\Child")?.value(&[]), Ok((3, vec![7])));
    a.delete_value(&link, &name)?;
    let r = replay(&book, DEST);
    assert_eq!(open(&r, OLD).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    assert!(lock(r.open(None, &wide(&format!(r"{HOME}{OLD}")), OBJ_OPENLINK)?.as_ref()).link);
    Ok(())
}

#[test]
#[ignore = "手动量换种子后回放和压短"]
fn cost() -> Result<(), Status> {
    let book = Book::default();
    let a = writer(&book);
    for i in 0..128 {
        let child = make(&a, &format!(r"\App\Key{i}"), 0)?.0;
        a.set_value(&child, &[], 3, &[7])?;
    }
    let bytes = book.0.lock().unwrap().clone();
    for seed in [before, || updated(DEST)] {
        let base = seed();
        let mut times = [0; 15];
        let mut size = 0;
        for t in &mut times {
            let r = seed();
            let start = std::time::Instant::now();
            assert_eq!(r.follow_all(&bytes), bytes.len());
            size = r.tree(&base, false).len();
            *t = start.elapsed().as_micros();
        }
        times.sort_unstable();
        eprintln!("回放和压短 {} 微秒，树 {} 字节", times[7], size);
    }
    Ok(())
}

// ADR 0318 第 4 条：第二版恰好给了链接，第三版恢复普通键。删除还有效，
// 后来新增的默认项跟着种子回来。先压短、后压短都试，另试未展开就再压一次。
#[test]
fn restored_in_third_seed() -> Result<(), Status> {
    let book = Book::default();
    let a = writer(&book);
    a.delete_value(&open(&a, OLD)?, &wide("choice"))?;
    a.delete_value(&open(&a, LEAF)?, &wide("keep"))?;
    let last = || seeded(&[(OLD, "choice"), (OLD, "new"), (LEAF, "keep"), (LEAF, "late")]);
    let expected = last();
    expected.lay_tree(Arc::new(a.tree(&before(), false)), 0);
    for middle in [replay(&book, DEST), load(a.tree(&before(), true), DEST)] {
        for keep in [true, false] {
            let r = last();
            r.lay_tree(Arc::new(middle.tree(&updated(DEST), keep)), 0);
            assert_eq!(vendor(&r, true), vendor(&expected, true));
            assert_eq!(open(&r, LEAF)?.value(&wide("keep")), Err(Status::OBJECT_NAME_NOT_FOUND));
            assert!(open(&r, OLD)?.value(&wide("new")).is_ok());
            unchanged(&middle)?;
            open(&middle, OLD)?;
        }
    }
    Ok(())
}

// regshare.c 的 rename：改走后还给原来的链接。没有改走的按普通键保留。
#[test]
fn renamed_to_link() -> Result<(), Status> {
    for again in [false, true] {
        let book = Book::default();
        let a = process(&book);
        let k = make(&a, r"\Tmp", 0)?.0;
        a.set_value(&k, &wide("choice"), 3, &[9])?;
        a.rename(&k, &wide("App"))?;
        a.set_value(&k, &wide("late"), 3, &[7])?;
        if again {
            a.rename(&k, &wide("Final"))?;
        }
        let r = replay(&book, DEST);
        unchanged(&r)?;
        let key = open(&r, if again { r"\Final" } else { OLD })?;
        assert_eq!(key.value(&wide("choice")), Ok((3, vec![9])));
        assert_eq!(key.value(&wide("late")), Ok((3, vec![7])));
        assert_eq!(Arc::ptr_eq(&open(&r, OLD)?, &open(&r, DEST)?), again);
        assert_eq!(vendor(&r, true), vendor(&load(a.tree(&plain(), true), DEST), true));
    }
    Ok(())
}

// reglink.c 的 make_through：第一笔就是建子键，没有上层的写入可供判断。
#[test]
fn first_child() -> Result<(), Status> {
    let book = Book::default();
    let a = writer(&book);
    make(&a, r"\App\Child", 0)?;
    let r = replay(&book, DEST);
    unchanged(&r)?;
    open(&r, r"\App\Child")?;
    assert_eq!(vendor(&r, true), vendor(&load(a.tree(&before(), true), DEST), true));
    Ok(())
}
