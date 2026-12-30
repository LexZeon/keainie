// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 Rename/there_1、readonly_1、readonly_41 和 link2_ex_replace、
//! link2_ex_readonly_target、link2_ex_ignore_readonly。重认次数是底座自己的上限（ADR 0375），
//! 不是 Windows 的规定。让 Mac 接连换稿，分别在最后一次之前停手和用完全部机会。

use super::*;
use std::fs;

fn exercise(hard_link: bool, flags: u32, turns: usize, read_only: bool) -> io::Result<()> {
    let case = format!("retry-{hard_link}-{flags}-{turns}-{read_only}");
    let root = empty_folder(&case);
    let [tmp, doc, saved] = ["tmp", "doc", "saved"].map(|name| root.join(name));
    fs::create_dir(&saved)?;
    fs::write(&tmp, "ours")?;
    let source = opened(&tmp);
    let original = identity(&tmp)?;
    // 每稿多留一个名字。既能逐字查有没有串稿，也不会因文件号重用把别的打开算进来。
    let mut changes = VecDeque::new();
    let mut drafts = Vec::new();
    for n in 0..=turns {
        let name = saved.join(n.to_string());
        fs::write(&name, n.to_string())?;
        drafts.push((name.clone(), identity(&name)?.0));
        if n == 0 {
            fs::hard_link(name, &doc)?;
        } else {
            let path = root.join(n.to_string());
            fs::hard_link(name, &path)?;
            changes.push_back(Change { path, read_only: read_only && n == turns });
        }
    }
    let attempt = |flags| replace_doc(&source, target_at(&doc), hard_link, flags);
    BEFORE_REPLACE.set(changes);
    let result = attempt(flags);
    assert!(BEFORE_REPLACE.take().is_empty(), "{case} 没走完换稿");
    let blocked = turns == 16 || read_only;
    assert_eq!(result, if blocked { Err(Status::ACCESS_DENIED) } else { Ok(()) }, "{case}");
    for (n, (path, id)) in drafts.iter().enumerate() {
        assert!(!shares().contains_key(id), "{case} 第 {n} 稿仍占共享");
        assert_eq!(identity(path)?, (*id, 1 + u64::from(blocked && n == turns)), "{case}");
        assert_eq!(fs::read_to_string(path)?, n.to_string(), "{case}");
    }
    let (last, id) = drafts.last().ok_or(io::ErrorKind::NotFound)?;
    if blocked {
        assert_eq!(source.storage().own_name().as_ref(), Some(&tmp), "{case}");
        assert_eq!(identity(&tmp)?, original, "{case}");
        assert_eq!(fs::read(&tmp)?, b"ours");
        assert_eq!(identity(&doc)?, (*id, 2), "{case}");
        assert_eq!(fs::read_to_string(&doc)?, turns.to_string());
        assert_eq!(doc.metadata()?.permissions().readonly(), read_only);
        assert_eq!(root.read_dir()?.count(), 3, "{case}");
        // 停止换稿，仍从原句柄存一次。只有最后换上只读稿时才明确给忽略只读标志。
        assert_eq!(attempt(if read_only { 0x41 } else { flags }), Ok(()), "{case}");
    }
    assert_eq!(source.storage().own_name().as_ref(), Some(if hard_link { &tmp } else { &doc }), "{case}");
    drop(source);
    assert_eq!(identity(&doc)?, (original.0, 1 + u64::from(hard_link)), "{case}");
    assert_eq!(fs::read(&doc)?, b"ours");
    assert_eq!(tmp.try_exists()?, hard_link);
    if hard_link {
        assert_eq!(identity(&tmp)?, identity(&doc)?);
    }
    assert_eq!(root.read_dir()?.count(), 2 + usize::from(hard_link), "{case}");
    assert!(!shares().contains_key(&original.0));
    assert_eq!(fs::read_to_string(last)?, turns.to_string());
    assert_eq!(identity(last)?, (*id, 1));
    assert!(!shares().contains_key(id));
    fs::remove_dir_all(root)
}

fn cases(hard_link: bool) -> io::Result<()> {
    for flags in [1, 3] {
        exercise(hard_link, flags, 15, false)?;
        exercise(hard_link, flags, 16, false)?;
    }
    exercise(hard_link, 1, 15, true)
}

#[test]
fn rename() -> io::Result<()> {
    cases(false)
}

#[test]
fn link() -> io::Result<()> {
    cases(true)
}
