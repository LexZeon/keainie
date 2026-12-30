// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 reboot.c「接着登记四回」、ADR 0321 第 4 条、0370。
//! 用临时盘登记删除和覆盖。另一把写句柄在最后一行写完时改动前面已经认过的行。
use super::*;
use base_nt::registry::{OpenKey, REG_NOTIFY_CHANGE_LAST_SET};
use std::fs;

thread_local! {
    static TABLE: std::cell::Cell<Option<&'static [u8]>> = const { std::cell::Cell::new(None) };
    static EARLY: std::cell::Cell<&'static [u8]> = const { std::cell::Cell::new(&[]) };
    static LATE: std::cell::Cell<&'static [u8]> = const { std::cell::Cell::new(&[]) };
    static REPLACE: std::cell::Cell<Option<Vec<u8>>> = const { std::cell::Cell::new(None) };
}

fn append(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    if !bytes.is_empty() {
        File::options().append(true).open(path)?.write_all(bytes)?;
    }
    Ok(())
}

pub(in crate::reboot) fn before_write(path: &Path) -> io::Result<()> {
    append(path, EARLY.take())
}

// Apple pwrite(2)、futimens(2)：换成另一个目录的完整身份行，恢复修改时间。
// 只在本线程写 Z 时发生一次，不在登记锁里回调。
pub(in crate::reboot) fn after_write(path: &Path, line: &[u8]) -> io::Result<()> {
    append(path, LATE.take())?;
    if line.first() != Some(&b'Z') {
        return Ok(());
    }
    if let Some(data) = TABLE.take() {
        return fs::write(path, data);
    }
    let Some(other) = REPLACE.take() else { return Ok(()) };
    let bytes = fs::read(path)?;
    let mut changed = Vec::new();
    for row in bytes.split_inclusive(|&b| b == b'\n') {
        if row.starts_with(b"Y ") {
            changed.extend_from_slice(&other);
        } else {
            changed.extend_from_slice(row);
        }
    }
    assert_ne!(bytes, changed);
    let file = File::options().write(true).open(path)?;
    let time = file.metadata()?.modified()?;
    file.write_all_at(&changed, 0)?;
    file.set_len(changed.len() as u64)?;
    file.set_modified(time)?;
    Ok(())
}

const FIRST: &str = r"\??\C:\last|||";
const DELETE: &str = r"\??\C:\last||\??\Y:\doc||\??\Z:\next|||";
const COVER: &str = r"\??\C:\last||\??\Y:\temp|!\??\Y:\doc|\??\Z:\next|||";

fn changed_root(list: &str, retry: bool) -> io::Result<()> {
    let folder = Folder::new("changed-row");
    let drives = folder.drives();
    let (a, b, z) = (folder.0.join("甲"), folder.0.join("乙"), folder.0.join("末"));
    let original = &[("doc", "用户"), ("temp", "邻件")];
    let update = &[("doc", "旧件"), ("temp", "新版")];
    put(&folder.c(), &[("last", "首单")]);
    put(&a, update);
    put(&b, original);
    put(&z, &[("next", "追加")]);
    drives.set(b'Z', z.clone());
    drives.set(b'Y', b.clone());
    let other = Root::find(&drives, b'Y').ok_or(io::ErrorKind::NotFound)?.line(b'Y');
    drives.set(b'Y', a.clone());
    let path = folder.0.join(DRIVES);
    let (result, notified) = folder.reopen(|registry, _| {
        let process = Mutex::default();
        let ask = |text| register(&process, registry, &folder, &drives, text);
        assert_eq!(ask(FIRST), Ok(()));
        let before = fs::read(&path)?;
        let key = registry.open(None, &wide(KEY), 0).unwrap();
        let watch = OpenKey::new(key, 0);
        let event = Arc::new(base_nt::Event::new(true, false));
        watch.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone()).unwrap();
        REPLACE.set(Some(other.clone()));
        let result = ask(list);
        assert!(REPLACE.take().is_none());
        let notified = event.is_set();
        assert!(has_line(&fs::read(&path)?, &other));
        if retry {
            assert_eq!(listed(registry).map(|(_, data)| data), Some(list_of(FIRST)));
            fs::write(&path, before)?;
            assert_eq!(ask(list), Ok(()));
            assert!(event.is_set());
        }
        assert!(registry.flush());
        Ok((result, notified))
    })?;
    let pending = folder.pending()?;
    if !retry {
        drives.set(b'Y', b.clone());
    }
    folder.interrupt(&drives, At::Taken)?;
    assert!(folder.resume(&drives, false)?);
    eprintln!("登记={result:?} 通知={notified} 乙={:?} 末={:?}", tree(&b), tree(&z));
    assert_eq!(tree(&b), expected(original));
    assert_eq!(pending, Some(list_of(if retry { list } else { FIRST })));
    assert_eq!((result, notified), (Err(Status::REGISTRY_IO_FAILED), false));
    assert!(tree(&folder.c()).is_empty());
    if retry {
        assert!(tree(&z).is_empty());
        let after = if list == COVER { ("doc", "新版") } else { ("temp", "新版") };
        assert_eq!(tree(&a), expected(&[after]));
    } else {
        assert_eq!(tree(&a), expected(update));
        assert_eq!(tree(&z), expected(&[("next", "追加")]));
    }
    folder.check_finished()
}

#[test]
fn delete_cannot_follow_a_rewritten_row() -> io::Result<()> {
    changed_root(DELETE, false)
}

#[test]
fn replace_cannot_follow_a_rewritten_row() -> io::Result<()> {
    changed_root(COVER, false)
}

#[test]
fn same_writer_can_retry_after_restoring_the_table() -> io::Result<()> {
    changed_root(DELETE, true)?;
    changed_root(COVER, true)
}

#[test]
#[ignore = "手动量登记时核对整张表的代价"]
fn cost_of_registration() -> io::Result<()> {
    for count in [1, 16] {
        let mut times = Vec::new();
        for _ in 0..9 {
            let folder = Folder::new("rows-cost");
            let (registry, drives, process) = (registry(), folder.drives(), Mutex::default());
            let mut list = String::new();
            for letter in b'C'..b'C' + count {
                drives.set(letter, folder.c());
                list.push_str(&format!(r"\??\{}:\absent||", char::from(letter)));
            }
            list.push('|');
            let start = std::time::Instant::now();
            assert_eq!(register(&process, &registry, &folder, &drives, &list), Ok(()));
            times.push(start.elapsed().as_micros());
            assert_eq!(listed(&registry).map(|(_, data)| data), Some(list_of(&list)));
            assert_eq!(fs::read_to_string(folder.0.join(DRIVES))?.lines().count(), usize::from(count) + 1);
        }
        times.sort_unstable();
        eprintln!("{count} 个盘符首次登记中位 {} 微秒 {times:?}", times[4]);
    }
    Ok(())
}

// Apple write(2)、lseek(2)：在同一行前后都插入其他登记者的记录。
// 已经有人写过相同的行，也不能把本次接在半行后面的字节算作成功。
#[test]
fn interleaved_rows() -> io::Result<()> {
    let folder = Folder::new("interleaved-rows");
    let path = folder.0.join(DRIVES);
    for (early, late, ok) in [
        (b"X\n".as_slice(), b"W\n".as_slice(), true),
        (b"Y\n", b"Y\n", true),
        (b"X /some path\n", b"X\n", true),
        (b"X /", b"Y\n", false),
        (b"Y\nX /", b"", false),
        (b"X\n", b"W", false),
        (b"X\n", b"extra\n", false),
        (b"unknown\n", b"W\n", false),
    ] {
        fs::write(&path, MARK)?;
        let mut table = Record::table(path.clone(), None)?;
        EARLY.set(early);
        LATE.set(late);
        let result = table.add(b"Y\n");
        assert_eq!(result.is_ok(), ok, "{early:?} {late:?}");
        let written = [MARK, early, b"Y\n", late].concat();
        assert_eq!(fs::read(&path)?, written);
        if ok {
            assert_eq!(table.data, written);
            table.add(late)?;
            assert_eq!(fs::read(&path)?, written);
        } else {
            assert_eq!(table.data, MARK);
        }
    }
    Ok(())
}

// ADR 0321 第 3、4 条：旧单或进度本中也可能已经有 Y。仅拒绝新登记挡不住旧单。
// C 盘和 Y 盘原来都有待办，改写 Y 后，原单仍可在 C 盘上接手。
fn earlier_request(taken: bool) -> io::Result<()> {
    let folder = Folder::new("prior-row");
    let drives = folder.drives();
    let (a, b) = (folder.0.join("甲"), folder.0.join("乙"));
    put(&folder.c(), &[("last", "首单")]);
    put(&a, &[("doc", "旧稿")]);
    put(&b, &[("doc", "用户")]);
    drives.set(b'Y', b.clone());
    let other = Root::find(&drives, b'Y').ok_or(io::ErrorKind::NotFound)?.line(b'Y');
    drives.set(b'Y', a.clone());
    let prior = r"\??\C:\last||\??\Y:\doc|||";
    folder.register(&drives, prior)?;
    if taken {
        folder.interrupt(&drives, At::Taken)?;
    }
    REPLACE.set(Some(other));
    let result = folder.reopen(|registry, _| {
        let next = if taken { r"\??\Z:\next|||" } else { DELETE };
        Ok(register(&Mutex::default(), registry, &folder, &drives, next))
    })?;
    assert!(REPLACE.take().is_none());
    assert_eq!(result, Err(Status::REGISTRY_IO_FAILED));
    let marks = fs::read(folder.0.join(DRIVES))?;
    assert!(has_line(&marks, b"Y\n"));
    assert!(!has_line(&marks, b"C\n"));
    assert_eq!(folder.pending()?, (!taken).then(|| list_of(prior)));
    drives.set(b'Y', b.clone());
    assert!(folder.resume(&drives, !taken)?);
    assert!(tree(&folder.c()).is_empty());
    assert_eq!(tree(&a), expected(&[("doc", "旧稿")]));
    assert_eq!(tree(&b), expected(&[("doc", "用户")]));
    folder.check_finished()
}

#[test]
fn earlier_list_cannot_borrow_the_new_root() -> io::Result<()> {
    earlier_request(false)
}

#[test]
fn earlier_book_cannot_borrow_the_new_root() -> io::Result<()> {
    earlier_request(true)
}

// ADR 0370、0376：只有原来有记录、如今却指向另一处的盘要补短行。
// 原已冲突的不能靠抹掉其中一行变回正常，丢了旧单记号更不能认成新表。
#[test]
fn only_changed_roots_are_blocked() -> io::Result<()> {
    let folder = Folder::new("lost-row");
    let path = folder.0.join(DRIVES);
    for (old, changed, extra) in [
        (b"+2\nC /c\nX /a\nY /b\n".as_slice(), b"+2\nC /c\nX /b\nY /a\nZ\n".as_slice(), b"X\nY\n".as_slice()),
        (b"+2\nY /a\nY /b\n", b"+2\nY /a\nZ\n", b"Y\n"),
        (b"+2\nY\n", b"+2\nY /a\nZ\n", b"Y\n"),
        (b"+2\nY /a\n", b"+2\nY /b\nY /c\nZ\n", b""),
        (b"+2\nY /a\n", b"+2\nY\nZ\n", b""),
        (b"+2\nY /a\n", b"+2\nZ\n", b""),
        (b"+2\nY /a\n", b"+2\nY /b\nZ", b""),
        (b"+2\nY /a\n", b"+2\nY /b\nforeign\nZ\n", b""),
        (b"+2\n?\nY /a\n", b"+2\nY /a\nZ\n", MIXED),
        (b"+\nY /a\n", b"+2\nY /b\nZ\n", MIXED),
    ] {
        fs::write(&path, old)?;
        let mut table = Record::table(path.clone(), None)?;
        TABLE.set(Some(changed));
        assert!(table.add(b"Z\n").is_err());
        assert!(TABLE.take().is_none());
        assert_eq!(fs::read(&path)?, [changed, extra].concat());
        assert_eq!(table.data, old);
    }
    Ok(())
}
