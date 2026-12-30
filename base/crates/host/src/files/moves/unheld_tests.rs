// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 rename_exists、rename_simple_name，Apple fstatat(2)、renameatx_np(2)。
//! 直接走不支持独占改名的分支。只在本线程跳过占位、让下一次查目标报错，真正改名交给系统。
use super::*;
use std::cell::Cell;
use std::fs;

thread_local! {
    pub(super) static NO_EXCL_OR_LINK: Cell<bool> = const { Cell::new(false) };
    pub(super) static LOOKUP_ERROR: Cell<Option<i32>> = const { Cell::new(None) };
}

// Apple kqueue(2)。FAT32、exFAT 上改名会报一次 NOTE_ATTRIB（本机量过），在别的盘上照样报。
pub(super) fn renamed(at: Spot) {
    if let (true, Ok(c), Ok(m)) = (NO_EXCL_OR_LINK.get(), at.c(), Metadata::direct(at)) {
        // 安全：路径以 0 结尾，权限照原来的写。
        unsafe { libc::fchmodat(at.folder, c.as_ptr(), m.0.st_mode & 0o7777, 0) };
    }
}

fn exercise(folder: bool, inside: bool) -> io::Result<()> {
    let root = tests::empty_folder(&format!("unheld-{folder}-{inside}"));
    let [from, to, kept] = ["tmp", "doc", "saved"].map(|name| root.join(name));
    let body = |path: &Path| if folder { path.join("note") } else { path.to_owned() };
    if folder {
        fs::create_dir(&from)?;
        fs::create_dir(&to)?;
    } else {
        fs::write(&to, "原稿")?;
    }
    fs::write(body(&from), "新稿")?;
    let source = Metadata::direct(&from)?.file();
    let original = Metadata::direct(&to)?.file();
    let parent = fs::File::open(&root)?;
    let dir = if inside { parent.as_raw_fd() } else { libc::AT_FDCWD };
    let attempt = |error| {
        NO_EXCL_OR_LINK.set(true);
        LOOKUP_ERROR.set(error);
        let result = move_to_new(Spot { folder: dir, path: &from }, Spot { folder: dir, path: &to });
        NO_EXCL_OR_LINK.set(false);
        assert_eq!(LOOKUP_ERROR.take(), None);
        result.map_err(|e| e.raw_os_error())
    };
    for error in [libc::EIO, libc::EACCES, libc::ELOOP] {
        let result = attempt(Some(error));
        let read = |path: &Path| fs::read_to_string(body(path)).ok();
        assert_eq!(
            (result, read(&from), read(&to)),
            (Err(Some(error)), Some("新稿".into()), (!folder).then(|| "原稿".into()))
        );
        assert_eq!(Metadata::direct(&from)?.file(), source);
        assert_eq!(Metadata::direct(&to)?.file(), original);
        assert_eq!(root.read_dir()?.count(), 2);
    }
    // 查名恢复，原件仍在就拒绝。腾出名字后再试，原件和新稿各在各的位置。
    assert_eq!(attempt(None), Err(Some(libc::EEXIST)));
    fs::rename(&to, &kept)?;
    assert_eq!(attempt(None), Ok(()));
    assert_eq!(Metadata::direct(&kept)?.file(), original);
    assert_eq!(Metadata::direct(&to)?.file(), source);
    assert_eq!(fs::read_to_string(body(&to))?, "新稿");
    if !folder {
        assert_eq!(fs::read_to_string(&kept)?, "原稿");
    }
    assert!(!from.try_exists()?);
    assert_eq!(root.read_dir()?.count(), 2);
    fs::remove_dir_all(root)
}

#[test]
fn file() -> io::Result<()> {
    exercise(false, false)?;
    exercise(false, true)
}

#[test]
fn folder() -> io::Result<()> {
    exercise(true, false)?;
    exercise(true, true)
}

// Server 2025 的 NtQueryDirectoryFile/c63_exact。列目录恢复中断的旧稿不能盖掉后来存的文件。
// 沿用 aside_names 的做法，用本进程号和早于本进程的时间模拟号已重用。
#[test]
fn listing() -> io::Result<()> {
    use base_nt::{file::Storage, listing::Filter};
    let root = tests::empty_folder("unheld-list");
    let name = format!(".keainie-{}-ab-1-doc.tmp", std::process::id());
    let old = root.join(&name);
    let doc = root.join("doc");
    fs::write(&old, "旧稿")?;
    fs::write(&doc, "现稿")?;
    let before = [Metadata::direct(&old)?.file(), Metadata::direct(&doc)?.file()];
    let dir = crate::files::wrap(fs::File::open(&root)?.into(), false)?;
    let mask: Vec<_> = "*.TMP".encode_utf16().collect();
    let list = || {
        NO_EXCL_OR_LINK.set(true);
        let entries = dir.storage().entries(&Filter::from_upper(&mask));
        NO_EXCL_OR_LINK.set(false);
        assert_eq!(LOOKUP_ERROR.take(), None);
        entries.map(|v| v.iter().map(|e| String::from_utf16_lossy(&e.name)).collect::<Vec<_>>())
    };
    LOOKUP_ERROR.set(Some(libc::EIO));
    let found = list();
    assert_eq!((found, fs::read_to_string(&doc)?), (Ok(vec![name.clone()]), "现稿".into()));
    assert_eq!(list(), Ok(vec![name]));
    assert_eq!([Metadata::direct(&old)?.file(), Metadata::direct(&doc)?.file()], before);
    let kept = root.join("saved");
    fs::rename(&doc, &kept)?;
    assert_eq!(list(), Ok(vec![]));
    assert_eq!([Metadata::direct(&doc)?.file(), Metadata::direct(&kept)?.file()], before);
    assert_eq!(fs::read_to_string(doc)?, "旧稿");
    assert_eq!(fs::read_to_string(kept)?, "现稿");
    drop(dir);
    fs::remove_dir_all(root)
}

// 微软 EndDocPrinter、Apple NSFilePromiseProviderDelegate。FAT32、exFAT 的 U 盘上存新文件。
// 交付和收残稿都不能只靠独占改名，占得住新名字和占不住的两种盘各走一遍。TMPDIR 指到真的 U 盘上也照样过。
#[test]
fn output() -> io::Result<()> {
    use crate::print::promise;
    use std::io::{ErrorKind, Write};
    let root = tests::empty_folder("unheld-output");
    let doc = root.join("报告.pdf");
    // FAT32、exFAT 把扩展属性放在旁边 `._` 开头的文件里
    let count = || -> io::Result<usize> {
        let names = root.read_dir()?.map(|e| Ok(e?.file_name())).collect::<io::Result<Vec<_>>>()?;
        Ok(names.iter().filter(|name| !name.as_bytes().starts_with(b"._")).count())
    };
    for flag in [&NO_EXCL_OR_LINK, &new_parent::HOLD] {
        let without = |write: &dyn Fn(&mut fs::File) -> io::Result<()>| {
            flag.set(true);
            let result = promise(doc.clone(), write);
            flag.set(false);
            result.map_err(|e| e.kind())
        };
        // 一个字节没写、写到一半不写了，隐藏稿都不能留在盘上
        assert_eq!(without(&|_| Err(ErrorKind::Interrupted.into())), Err(ErrorKind::Interrupted));
        let half = without(&|f| f.write_all(b"half").and(Err(ErrorKind::Interrupted.into())));
        assert_eq!((half, count()?), (Err(ErrorKind::Interrupted), 0));
        assert_eq!(without(&|f| f.write_all(b"hello")), Ok(()));
        assert_eq!((fs::read(&doc)?, count()?), (b"hello".to_vec(), 1));
        fs::remove_file(&doc)?;
        // 写的工夫别人先存了一份
        let taken = without(&|f| f.write_all(b"ours").and_then(|()| fs::write(&doc, "saved")));
        assert_eq!(taken, Err(ErrorKind::AlreadyExists));
        assert_eq!((fs::read(&doc)?, count()?), (b"saved".to_vec(), 1));
        fs::remove_file(&doc)?;
    }
    fs::remove_dir(root)
}
