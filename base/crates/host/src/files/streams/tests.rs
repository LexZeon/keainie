// SPDX-License-Identifier: LGPL-2.1-or-later
//! 写到一半断了、两边同时写、记录认不得：文件的正文一个字不动，流不是原来的就是新的（ADR 0402）
use super::super::tests::{dos, given};
use super::super::{to_inherit, wrap_inherited, Asked, Drives, From};
use super::*;
use base_nt::file::{Create, Disposition};
use std::path::Path;

const ALL: u32 = 0x1F_01FF;

thread_local! {
    /// 走到这一步就断
    static BREAK: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
    /// 文件刚为流建好，流还没建：这时插进来的
    static MEANWHILE: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

pub(super) fn step(at: &str) -> Result<(), Status> {
    if at == "建了文件" {
        if let Some(meanwhile) = MEANWHILE.take() {
            meanwhile();
        }
    }
    if BREAK.get() == at {
        return Err(Status::UNSUCCESSFUL);
    }
    Ok(())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn how(disposition: Disposition) -> Create {
    let open = file::Open { access: ALL, keeps_position: true, want: Want::File, share: 7, mode: 0x20 };
    Create { open, disposition, delete_on_close: false }
}

fn opened(drives: &Drives, path: &str, name: &str, how: Create) -> Result<File<MacFile>, Status> {
    let path = dos(path);
    let asked = Asked { from: From::Drive(&path), dont_reparse: false };
    open(drives, asked, wide(name), how, 0).map(|(file, _)| file)
}

fn put(file: &File<MacFile>, text: &str) -> Result<(), Status> {
    file.storage().write_here(text.as_ptr() as u64, text.len() as u32)
}

fn text(file: &File<MacFile>) -> String {
    let mut bytes = [0u8; 100];
    let got = file.storage().read_at(bytes.as_mut_ptr() as u64, 100, 0).unwrap();
    String::from_utf8(bytes[..got as usize].to_vec()).unwrap()
}

fn main_text(at: &Path) -> String {
    std::fs::read_to_string(at).unwrap()
}

#[test]
fn a_break_leaves_the_old_stream_or_the_new_one() {
    let (root, drives) = given("streams-break");
    let main = root.join("game/f.txt");
    std::fs::write(&main, "main").unwrap();
    put(&opened(&drives, r"D:\f.txt", "s", how(Disposition::Create)).unwrap(), "before").unwrap();
    let look = || text(&opened(&drives, r"D:\f.txt", "s", how(Disposition::Open)).unwrap());
    let all = || std::fs::read_dir(root.join("game")).unwrap().count();
    let before = all();
    // 只盖了前五个字
    for (at, after) in [("写以前", "before"), ("写好了", "aftere")] {
        let file = opened(&drives, r"D:\f.txt", "s", how(Disposition::Open)).unwrap();
        BREAK.set(at);
        assert_eq!(put(&file, "after"), Err(Status::UNSUCCESSFUL));
        BREAK.set("");
        drop(file);
        assert_eq!(look(), after, "{at}");
        // 清空
        BREAK.set(at);
        assert!(opened(&drives, r"D:\f.txt", "s", how(Disposition::OverwriteIf)).is_err());
        BREAK.set("");
        assert_eq!(look(), if at == "写以前" { "before" } else { "" });
        // 文件是为流新建的，流没建成就不留
        BREAK.set(at);
        assert!(opened(&drives, r"D:\fresh.txt", "s", how(Disposition::Create)).is_err());
        BREAK.set("");
        assert!(!root.join("game/fresh.txt").exists(), "{at}");
        assert_eq!((main_text(&main), all()), ("main".into(), before), "{at}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

/// 每次写都要读、改、换整条：几个打开同时往后接，一条不少
#[test]
fn appends_from_everywhere_all_stay() {
    let (root, drives) = given("streams-append");
    std::fs::write(root.join("game/f.txt"), "main").unwrap();
    opened(&drives, r"D:\f.txt", "log", how(Disposition::Create)).unwrap();
    std::thread::scope(|scope| {
        for who in 0..4 {
            let drives = &drives;
            scope.spawn(move || {
                let file = opened(drives, r"D:\f.txt", "LOG", how(Disposition::Open)).unwrap();
                let line = format!("{who}\n");
                for _ in 0..100 {
                    file.storage().append(line.as_ptr() as u64, line.len() as u32).unwrap();
                }
            });
        }
    });
    let file = opened(&drives, r"D:\f.txt", "log", how(Disposition::Open)).unwrap();
    assert_eq!(file.storage().standard().unwrap().end_of_file, 800);
    let mut bytes = [0u8; 800];
    assert_eq!(file.storage().read_here(bytes.as_mut_ptr() as u64, 800), Ok(800));
    for who in b'0'..b'4' {
        assert_eq!(bytes.iter().filter(|&&byte| byte == who).count(), 100);
    }
    drop(file);
    std::fs::remove_dir_all(root).unwrap();
}

/// 号碰上了别的名字的、别的版本写的、抄坏了的：不当是它，也绝不盖
#[test]
fn a_record_it_does_not_know_is_left_alone() {
    let (root, drives) = given("streams-record");
    let main = root.join("game/f.txt");
    std::fs::write(&main, "main").unwrap();
    let raw = std::fs::File::open(&main).unwrap();
    let key = key_of(&wide("s"));
    for odd in [&b""[..], &[VERSION], &[9, 1, 0, b's', 0], &[VERSION, 9, 0, b's', 0], &[VERSION, 1, 0, b'z', 0, 7]] {
        write(raw.as_raw_fd(), &key, odd).unwrap();
        for disposition in [Disposition::Open, Disposition::Create, Disposition::OverwriteIf] {
            assert_eq!(opened(&drives, r"D:\f.txt", "s", how(disposition)).err(), Some(Status::FILE_CORRUPT));
        }
        assert_eq!(read(raw.as_raw_fd(), &key).unwrap().unwrap(), odd);
    }
    // 认得出名字的才列
    assert_eq!(list(raw.as_raw_fd()).unwrap().iter().map(|one| one.name.clone()).collect::<Vec<_>>(), [wide("z")]);
    assert_eq!(main_text(&main), "main");
    std::fs::remove_dir_all(root).unwrap();
}

/// 旁边真有一个带冒号的 Mac 文件：以前的流写在那里，也可能是用户自己的，都不碰
#[test]
fn a_mac_file_with_a_colon_is_not_a_stream() {
    let (root, drives) = given("streams-colon");
    std::fs::write(root.join("game/f.txt"), "main").unwrap();
    let beside = root.join("game/f.txt:s");
    std::fs::write(&beside, "user").unwrap();
    assert_eq!(opened(&drives, r"D:\f.txt", "s", how(Disposition::Open)).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    let file = opened(&drives, r"D:\f.txt", "s", how(Disposition::Create)).unwrap();
    put(&file, "stream").unwrap();
    let gone = file::Dispose { delete: true, posix: true, ignore_read_only: false };
    file.storage().dispose(gone).unwrap();
    drop(file);
    assert_eq!((main_text(&beside), main_text(&root.join("game/f.txt"))), ("user".into(), "main".into()));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_stream_has_a_limit_and_travels_to_a_child() {
    let (root, drives) = given("streams-limit");
    std::fs::write(root.join("game/f.txt"), "main").unwrap();
    let file = opened(&drives, r"D:\f.txt", "s", how(Disposition::Create)).unwrap();
    put(&file, "stream").unwrap();
    let mac = file.storage();
    assert_eq!(mac.set_end(MOST as u64 + 1), Err(Status::DISK_FULL));
    assert_eq!(mac.write_at("x".as_ptr() as u64, 1, u64::MAX), Err(Status::DISK_FULL));
    assert_eq!(text(&file), "stream");
    // 交过去的是同一个位置
    mac.set_position(2);
    let (fd, passed) = to_inherit(&file);
    let there = wrap_inherited(fd.try_clone_to_owned().unwrap(), passed, ALL).unwrap();
    put(&there, "RR").unwrap();
    assert_eq!((mac.position(), text(&file)), (4, "stRRam".into()));
    // 删了以后还拿着的写不回来
    // 安全：fd 是打开的，名字以 0 结尾
    unsafe { libc::fremovexattr(fd.as_raw_fd(), key_of(&wide("s")).as_ptr(), 0) };
    assert_eq!(put(&file, "again"), Err(Status::FILE_DELETED));
    assert!(list(fd.as_raw_fd()).unwrap().is_empty());
    assert_eq!(main_text(&root.join("game/f.txt")), "main");
    drop((there, file));
    std::fs::remove_dir_all(root).unwrap();
}

/// 两边同时 `新名:流`：慢的那个没开成，文件已经是快的那个的了，不能当自己建的收掉
#[test]
fn a_file_someone_else_uses_by_now_is_kept() {
    let (root, drives) = given("streams-both");
    let drives: &'static Drives = Box::leak(Box::new(drives));
    let alone =
        Create { open: file::Open { share: 0, ..how(Disposition::Create).open }, ..how(Disposition::OverwriteIf) };
    let (first, there) = std::sync::mpsc::channel();
    MEANWHILE.set(Some(Box::new(move || {
        let file = opened(drives, r"D:\new.txt", "s", alone).unwrap();
        put(&file, "first").unwrap();
        first.send(file).unwrap();
    })));
    assert_eq!(opened(drives, r"D:\new.txt", "s", alone).err(), Some(Status::SHARING_VIOLATION));
    assert_eq!(text(&there.recv().unwrap()), "first");
    assert_eq!(text(&opened(drives, r"D:\new.txt", "s", how(Disposition::Open)).unwrap()), "first");
    // 两边都要新建的，慢的拿到重名
    MEANWHILE.set(Some(Box::new(move || {
        put(&opened(drives, r"D:\both.txt", "s", how(Disposition::Create)).unwrap(), "first").unwrap();
    })));
    let status = opened(drives, r"D:\both.txt", "s", how(Disposition::Create)).err();
    assert_eq!(status, Some(Status::OBJECT_NAME_COLLISION));
    assert_eq!(text(&opened(drives, r"D:\both.txt", "s", how(Disposition::Open)).unwrap()), "first");
    // 写的是另一条流，自己的没建成的，也一样
    MEANWHILE.set(Some(Box::new(move || {
        put(&opened(drives, r"D:\other.txt", "t", how(Disposition::Create)).unwrap(), "theirs").unwrap();
        BREAK.set("写以前");
    })));
    assert!(opened(drives, r"D:\other.txt", "s", alone).is_err());
    BREAK.set("");
    assert_eq!(text(&opened(drives, r"D:\other.txt", "t", how(Disposition::Open)).unwrap()), "theirs");
    std::fs::remove_dir_all(root).unwrap();
}

/// 只读挂着的文件上，只要读的 OPEN_ALWAYS 也不给添一条（adsuse.c 的 system_file），有的照样能读
#[test]
fn nothing_is_added_to_a_file_mounted_read_only() {
    let (root, drives) = given("streams-kept");
    let (main, key) = (root.join("game/in/a.txt"), key_of(&wide("s")));
    put(&opened(&drives, r"D:\in\a.txt", "s", how(Disposition::Create)).unwrap(), "stream").unwrap();
    drives.mount_read_only(b'C', "opt", root.join("game/in"));
    let look = |name, disposition| {
        let read =
            Create { open: file::Open { access: file::FILE_READ_DATA, ..how(disposition).open }, ..how(disposition) };
        opened(&drives, r"C:\opt\a.txt", name, read)
    };
    assert_eq!(text(&look("s", Disposition::OpenIf).unwrap()), "stream");
    assert_eq!(look("t", Disposition::OpenIf).err(), Some(Status::ACCESS_DENIED));
    assert_eq!(look("t", Disposition::Open).err(), Some(Status::OBJECT_NAME_NOT_FOUND));
    let file = std::fs::File::open(&main).unwrap();
    assert_eq!(keys(file.as_raw_fd()), [key]);
    std::fs::remove_dir_all(root).unwrap();
}

/// 正文给换掉时还开着的流（adsuse.c 的 main_replaced）：照样读写，关了才没有；没开着的马上没有
#[test]
fn a_stream_open_while_the_file_is_replaced_goes_when_closed() {
    let (root, drives) = given("streams-replaced");
    let main = root.join("game/f.txt");
    std::fs::write(&main, "main").unwrap();
    for name in ["s", "t"] {
        put(&opened(&drives, r"D:\f.txt", name, how(Disposition::Create)).unwrap(), "stream").unwrap();
    }
    let stream = opened(&drives, r"D:\f.txt", "S", how(Disposition::Open)).unwrap();
    let path = dos(r"D:\f.txt");
    let place = super::super::locate(&drives, &path).unwrap();
    let Place::Found(found) = place else { panic!() };
    let file = super::super::open_existing(&found, how(Disposition::Open).open, false, false).unwrap().unwrap();
    drop_all(&file);
    let raw = file.storage().raw();
    assert_eq!(keys(raw), [key_of(&wide("s"))]);
    assert_eq!(text(&stream), "stream");
    put(&stream, "STR").unwrap();
    assert_eq!(text(&stream), "STReam");
    assert_eq!(opened(&drives, r"D:\f.txt", "s", how(Disposition::Open)).err(), Some(Status::DELETE_PENDING));
    drop(stream);
    assert!(keys(raw).is_empty());
    std::fs::remove_dir_all(root).unwrap();
}
