// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盘上的符号链接：删、改名、清空、设属性、建硬链接动的是哪一个。写错了丢的是用户的文件，所以从系统调用的入口测，
//! 每一行的答案都是真 Windows Server 2025 上同样摆法问出来的。
//!
//! 依据：文档「Symbolic Link Effects on File Systems Functions」「DeleteFileW」（路径是符号链接的，删的是链接，不是那头）、
//! 「MoveFileExW」「CreateHardLinkW」；带 FILE_OPEN_REPARSE_POINT（CreateFile 的 FILE_FLAG_OPEN_REPARSE_POINT）打开的是链接自己。
//! DeleteFile、RemoveDirectory、MoveFileEx、CreateHardLink、SetFileAttributes 都带这一位。
#![cfg(target_os = "macos")]

mod waits;

use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::Arc;

use base_host::calls::Arguments;
use waits::*;

const READ: u32 = 0x12_0089;
const READ_WRITE: u32 = 0x12_019f;
const DELETE: u32 = 0x11_0080;
/// 设属性、时间
const WRITE_ATTRIBUTES: u32 = 0x10_0180;
const ALL_SHARE: u32 = 7;
/// FILE_SYNCHRONOUS_IO_NONALERT
const SYNC: u32 = 0x20;
const FOLDER: u32 = 1;
const NOT_FOLDER: u32 = 0x40;
const ON_CLOSE: u32 = 0x1000;
/// FILE_OPEN_REPARSE_POINT
const ITSELF: u32 = 0x20_0000;
const THERE: u32 = 0;

/// 在一个临时文件夹（盘 `D:`）里从系统调用的入口问
struct Drive {
    calls: Arc<TestCalls>,
    root: PathBuf,
}

/// OBJECT_ATTRIBUTES、UNICODE_STRING 和名字
struct Named {
    _text: Vec<u16>,
    _string: Box<[u64; 2]>,
    attributes: Box<[u64; 6]>,
}

fn named(path: &str) -> Named {
    let text: Vec<u16> = path.encode_utf16().collect();
    let bytes = text.len() as u64 * 2;
    let string = Box::new([bytes | bytes << 16, text.as_ptr() as u64]);
    // OBJ_CASE_INSENSITIVE
    let attributes = Box::new([48, 0, string.as_ptr() as u64, 0x40, 0, 0]);
    Named { _text: text, _string: string, attributes }
}

impl Drive {
    /// 两个文件、两个文件夹，指着它们的链接；断了的、转圈的
    fn new(name: &str) -> Drive {
        let root = std::env::temp_dir().join(format!("keainie-symlinks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("d")).unwrap();
        std::fs::create_dir_all(root.join("d2")).unwrap();
        std::fs::write(root.join("f.txt"), "target").unwrap();
        std::fs::write(root.join("g.txt"), "second!").unwrap();
        std::fs::write(root.join("d/in.txt"), "in").unwrap();
        for (to, link) in [
            ("f.txt", "lf"),
            ("d", "ld"),
            ("d2", "le"),
            ("lf", "ll"),
            ("nowhere.txt", "lb"),
            ("nofolder/x", "lp"),
            ("loop2", "loop1"),
            ("loop1", "loop2"),
        ] {
            symlink(to, root.join(link)).unwrap();
        }
        symlink(root.join("f.txt"), root.join("lfa")).unwrap();
        let calls = calls();
        calls.drives.set(b'D', root.clone());
        Drive { calls, root }
    }

    fn call(&self, name: &str, arguments: &[u64]) -> u32 {
        const NUMBER: u32 = 0x33;
        let answer = self.calls.clone().by_number([(NUMBER, name.to_string())].into());
        let mut padded = arguments.to_vec();
        padded.resize(12, 0);
        // 安全：参数在这次调用里一直在
        answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) })
    }

    /// NtCreateFile：答句柄和做了什么
    fn create(&self, name: &str, access: u32, disposition: u32, options: u32) -> Result<(u64, u64), u32> {
        let path = named(&format!(r"\??\D:\{name}"));
        let (mut handle, mut io) = (0u64, [0u64; 2]);
        let status = self.call(
            "NtCreateFile",
            &[
                &raw mut handle as u64,
                access.into(),
                path.attributes.as_ptr() as u64,
                io.as_mut_ptr() as u64,
                0,
                0x80,
                ALL_SHARE.into(),
                disposition.into(),
                (options | SYNC).into(),
            ],
        );
        if status == 0 {
            Ok((handle, io[1]))
        } else {
            Err(status)
        }
    }

    /// NtOpenFile
    fn open(&self, name: &str, access: u32, options: u32) -> Result<u64, u32> {
        let path = named(&format!(r"\??\D:\{name}"));
        let (mut handle, mut io) = (0u64, [0u64; 2]);
        let at = [&raw mut handle as u64, access.into(), path.attributes.as_ptr() as u64, io.as_mut_ptr() as u64];
        match self.call("NtOpenFile", &[at[0], at[1], at[2], at[3], ALL_SHARE.into(), (options | SYNC).into()]) {
            0 => Ok(handle),
            status => Err(status),
        }
    }

    fn close(&self, handle: u64) {
        assert_eq!(self.call("NtClose", &[handle]), 0);
    }

    fn set(&self, handle: u64, class: u32, bytes: &[u8]) -> u32 {
        let mut io = [0u64; 2];
        let mut aligned = vec![0u64; bytes.len().div_ceil(8)];
        for (i, byte) in bytes.iter().enumerate() {
            aligned[i / 8] |= u64::from(*byte) << (i % 8 * 8);
        }
        let at = aligned.as_ptr() as u64;
        self.call("NtSetInformationFile", &[handle, io.as_mut_ptr() as u64, at, bytes.len() as u64, class.into()])
    }

    fn query(&self, handle: u64, class: u32, len: usize) -> Vec<u8> {
        let (mut io, mut out) = ([0u64; 2], vec![0u8; len]);
        let at = out.as_mut_ptr() as u64;
        let status =
            self.call("NtQueryInformationFile", &[handle, io.as_mut_ptr() as u64, at, len as u64, class.into()]);
        assert_eq!(status, 0, "第 {class} 类");
        out
    }

    /// NtQueryAttributesFile（GetFileAttributes）
    fn attributes(&self, name: &str) -> Result<u32, u32> {
        let path = named(&format!(r"\??\D:\{name}"));
        let mut out = [0u8; 40];
        match self.call("NtQueryAttributesFile", &[path.attributes.as_ptr() as u64, out.as_mut_ptr() as u64]) {
            0 => Ok(word(&out, 32)),
            status => Err(status),
        }
    }

    /// 开、设、关：DeleteFile（第 13 类）那样
    fn change(&self, name: &str, access: u32, options: u32, class: u32, bytes: &[u8]) -> u32 {
        match self.open(name, access, options) {
            Err(status) => status,
            Ok(handle) => {
                let status = self.set(handle, class, bytes);
                self.close(handle);
                status
            }
        }
    }

    fn rename(&self, from: &str, to: &str, options: u32, replace: bool) -> u32 {
        self.change(from, DELETE, options, 10, &name_bytes(to, replace))
    }

    fn hard_link(&self, from: &str, to: &str, options: u32, replace: bool) -> u32 {
        self.change(from, WRITE_ATTRIBUTES, options, 11, &name_bytes(to, replace))
    }

    /// 这个名字上是什么：没有、链接（指着哪）、文件夹、文件（内容）
    fn is(&self, name: &str) -> String {
        let path = self.root.join(name);
        match path.symlink_metadata() {
            Err(_) => "没有".into(),
            Ok(m) if m.is_symlink() => format!("->{}", std::fs::read_link(&path).unwrap().display()),
            Ok(m) if m.is_dir() => "文件夹".into(),
            Ok(_) => format!("={}", std::fs::read_to_string(&path).unwrap()),
        }
    }

    /// 列出来的：名字、属性、大小、标记（第 63 类）
    fn list(&self, handle: u64) -> Vec<(String, u32, u64, u32)> {
        let mut all = Vec::new();
        loop {
            let (mut io, mut out) = ([0u64; 2], vec![0u64; 512]);
            let at = [handle, 0, 0, 0, io.as_mut_ptr() as u64, out.as_mut_ptr() as u64, 4096, 63, 1, 0, 0];
            match self.call("NtQueryDirectoryFile", &at) {
                0 => {}
                0x8000_0006 => break,
                status => panic!("列到一半答 {status:08x}"),
            }
            let bytes: Vec<u8> = out.iter().flat_map(|w| w.to_le_bytes()).collect();
            let len = word(&bytes, 60) as usize;
            let name: Vec<u16> = bytes[114..114 + len].chunks(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
            let size = u64::from(word(&bytes, 40)) | u64::from(word(&bytes, 44)) << 32;
            all.push((String::from_utf16(&name).unwrap(), word(&bytes, 56), size, word(&bytes, 68)));
        }
        all.sort();
        all
    }
}

impl Drop for Drive {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

/// FILE_RENAME_INFORMATION、FILE_LINK_INFORMATION
fn name_bytes(to: &str, replace: bool) -> Vec<u8> {
    let name: Vec<u8> = format!(r"\??\D:\{to}").encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = vec![0u8; 20];
    out[0] = replace.into();
    out[16..20].copy_from_slice(&(name.len() as u32).to_le_bytes());
    out.extend_from_slice(&name);
    out.resize(out.len().max(24), 0);
    out
}

const EXISTS: u32 = 0xC000_0035;
const DENIED: u32 = 0xC000_0022;
const NOT_FOUND: u32 = 0xC000_0034;
const PENDING: u32 = 0xC000_0056;
const LINK: u32 = 0xA000_000C;

/// 删：关时删、第 13、64 类（照 POSIX 的也算）都一样。带 FILE_OPEN_REPARSE_POINT 的删链接，那头原样；不带的删那头，链接还在
#[test]
fn deleting_a_link_leaves_what_it_points_at() {
    for (how, class, bytes) in
        [("关时删", 0, vec![]), ("13", 13, vec![1]), ("64", 64, vec![1, 0, 0, 0]), ("64 POSIX", 64, vec![3, 0, 0, 0])]
    {
        for (link, target, there) in [
            ("lf", "f.txt", "=target"),
            ("lfa", "f.txt", "=target"),
            ("ll", "f.txt", "=target"),
            ("ld", "d", "文件夹"),
            ("le", "d2", "文件夹"),
        ] {
            let drive = Drive::new("delete");
            let delete = |options: u32| match class {
                0 => drive.open(link, DELETE, options | ON_CLOSE).map(|h| drive.close(h)).err().unwrap_or(0),
                _ => drive.change(link, DELETE, options, class, &bytes),
            };
            assert_eq!(delete(ITSELF), 0, "{how} {link}");
            assert_eq!((drive.is(link), drive.is(target)), ("没有".into(), there.into()), "{how} {link}");
            assert_eq!(std::fs::read_to_string(drive.root.join("d/in.txt")).unwrap(), "in", "{how} {link}");
        }
        let drive = Drive::new("delete");
        let delete = |link: &str| match class {
            0 => drive.open(link, DELETE, ON_CLOSE).map(|h| drive.close(h)).err().unwrap_or(0),
            _ => drive.change(link, DELETE, 0, class, &bytes),
        };
        let before = (drive.is("ll"), drive.is("le"));
        assert_eq!((delete("ll"), delete("le")), (0, 0), "{how}");
        assert_eq!((drive.is("f.txt"), drive.is("d2")), ("没有".into(), "没有".into()), "{how} 不带的删那头");
        assert_eq!((drive.is("ll"), drive.is("le")), before, "{how} 不带的，链接还在");
        // 开着的时候那头多了一个名字：删的还是链接写着的那个
        if class == 0 {
            std::fs::write(drive.root.join("f.txt"), "again").unwrap();
            let handle = drive.open("lfa", DELETE, ON_CLOSE).unwrap();
            std::fs::hard_link(drive.root.join("f.txt"), drive.root.join("other")).unwrap();
            drive.close(handle);
            assert_eq!((drive.is("f.txt"), drive.is("other")), ("没有".into(), "=again".into()));
        }
        // 断了的、转圈的也删得掉
        for link in ["lb", "lp", "loop1"] {
            let itself = match class {
                0 => drive.open(link, DELETE, ITSELF | ON_CLOSE).map(|h| drive.close(h)).err().unwrap_or(0),
                _ => drive.change(link, DELETE, ITSELF, class, &bytes),
            };
            assert_eq!((itself, drive.is(link)), (0, "没有".into()), "{how} {link}");
        }
    }
}

/// 等着删的时候：链接自己等着删，经它、开它都答 C0000056，直接开那头没事；那头等着删，开链接自己没事
#[test]
fn a_link_waiting_to_go_does_not_touch_the_other_end() {
    let drive = Drive::new("pending");
    for link in ["lf", "lb"] {
        let handle = drive.open(link, DELETE, ITSELF).unwrap();
        assert_eq!(drive.set(handle, 13, &[1]), 0);
        assert_eq!(drive.open(link, READ, THERE), Err(PENDING), "{link}");
        assert_eq!(drive.open(link, READ, ITSELF), Err(PENDING), "{link}");
        drive.close(handle);
        assert_eq!(drive.is(link), "没有");
    }
    drive.close(drive.open("f.txt", READ, THERE).unwrap());
    let handle = drive.open("lfa", DELETE, THERE).unwrap();
    assert_eq!(drive.set(handle, 13, &[1]), 0);
    assert_eq!(drive.open("lfa", READ, THERE), Err(PENDING));
    drive.close(drive.open("lfa", READ, ITSELF).unwrap());
    drive.close(handle);
    assert_eq!(drive.is("f.txt"), "没有");
    assert!(drive.is("lfa").starts_with("->"));
}

/// 只读看的是链接自己的：那头只读不碍着删链接，链接只读的删不掉；Mac 不让删的先说，不能答成功又留着
#[test]
fn read_only_belongs_to_the_link() {
    let drive = Drive::new("read-only");
    let mode = |name: &str, mode| {
        std::fs::set_permissions(drive.root.join(name), std::fs::Permissions::from_mode(mode)).unwrap();
    };
    mode("f.txt", 0o444);
    assert_eq!(drive.open("lf", DELETE, ITSELF | ON_CLOSE).map(|h| drive.close(h)), Ok(()));
    assert_eq!((drive.is("lf"), drive.is("f.txt")), ("没有".into(), "=target".into()));
    mode("f.txt", 0o644);
    // SetFileAttributes(链接, 只读)：第 4 类，那头不动
    let mut basic = [0u8; 40];
    basic[32] = 1;
    assert_eq!(drive.change("lfa", WRITE_ATTRIBUTES, ITSELF, 4, &basic), 0);
    assert_eq!((drive.attributes("lfa"), drive.attributes("f.txt")), (Ok(0x401), Ok(0x20)));
    assert_eq!(drive.open("lfa", DELETE, ITSELF | ON_CLOSE), Err(0xC000_0121));
    assert_eq!(drive.create("lfa", READ_WRITE, 5, ITSELF), Err(DENIED), "只读的链接清空不了");
    assert_eq!(drive.create("lfa", READ_WRITE, 1, ITSELF), Err(DENIED));
    assert_eq!((drive.is("lfa").starts_with("->"), drive.is("f.txt")), (true, "=target".into()));

    symlink("../f.txt", drive.root.join("d/up")).unwrap();
    mode("d", 0o555);
    for name in ["d\\up", "d\\in.txt"] {
        assert_eq!(drive.open(name, DELETE, ITSELF | ON_CLOSE), Err(DENIED), "{name}");
        assert_eq!(drive.change(name, DELETE, ITSELF, 13, &[1]), DENIED, "{name}");
    }
    // 不带那一位的看那头在的文件夹让不让删，不看链接在的
    symlink("d/in.txt", drive.root.join("lin")).unwrap();
    assert_eq!(drive.open("lin", DELETE, THERE | ON_CLOSE), Err(DENIED));
    drive.close(drive.open("d\\up", DELETE, THERE | ON_CLOSE).unwrap());
    mode("d", 0o755);
    assert_eq!((drive.is("d/up"), drive.is("d/in.txt")), ("->../f.txt".into(), "=in".into()));
    assert_eq!((drive.is("lin"), drive.is("f.txt")), ("->d/in.txt".into(), "没有".into()));
}

/// 改名动的是链接自己（MoveFileEx 带 FILE_OPEN_REPARSE_POINT），不带的动那头；目标是链接的，换掉的是链接，那头不动
#[test]
fn renaming_moves_the_link_and_replaces_only_the_link() {
    let drive = Drive::new("rename");
    for (link, to) in [("lf", "f.txt"), ("ld", "d"), ("lb", "nowhere.txt")] {
        assert_eq!(drive.rename(link, "zz", ITSELF, false), 0, "{link}");
        assert_eq!((drive.is(link), drive.is("zz")), ("没有".into(), format!("->{to}")));
        // 只改大小写；挪进别的文件夹
        assert_eq!(drive.rename("zz", "ZZ", ITSELF, false), 0);
        assert_eq!(drive.rename("ZZ", r"d2\zz", ITSELF, false), 0);
        assert_eq!(drive.rename(r"d2\zz", link, ITSELF, false), 0);
    }
    assert_eq!((drive.is("f.txt"), drive.is("d")), ("=target".into(), "文件夹".into()));

    // 不替换：链接在就是有，断了的也是
    for to in ["lf", "lb", "ld", "loop1"] {
        assert_eq!(drive.rename("g.txt", to, ITSELF, false), EXISTS, "{to}");
    }
    // 替换：程序「先写临时文件再盖过去」遇到链接，换掉的是链接，那头还是原来的
    assert_eq!(drive.rename("g.txt", "lf", ITSELF, true), 0);
    assert_eq!(
        (drive.is("lf"), drive.is("f.txt"), drive.is("g.txt")),
        ("=second!".into(), "=target".into(), "没有".into())
    );
    assert_eq!(drive.rename("lf", "lb", ITSELF, true), 0);
    assert_eq!((drive.is("lb"), drive.is("nowhere.txt")), ("=second!".into(), "没有".into()));
    // 指着自己的链接也一样
    assert_eq!(drive.rename("f.txt", "lfa", ITSELF, true), 0);
    assert_eq!((drive.is("lfa"), drive.is("f.txt")), ("=target".into(), "没有".into()));
    // 指着文件夹的链接换不掉
    assert_eq!(drive.rename("lfa", "le", ITSELF, true), DENIED);
    assert_eq!((drive.is("lfa"), drive.is("le"), drive.is("d2")), ("=target".into(), "->d2".into(), "文件夹".into()));

    // 只给一段名字的（同一个文件夹里改名）一样
    let drive = Drive::new("rename");
    let beside = |from: &str, to: &str, replace: bool| {
        let name: Vec<u8> = to.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut bytes = vec![0u8; 20];
        (bytes[0], bytes[16]) = (replace.into(), name.len() as u8);
        bytes.extend_from_slice(&name);
        drive.change(from, DELETE, ITSELF, 10, &bytes)
    };
    assert_eq!((beside("f.txt", "lf", false), beside("g.txt", "lb", false)), (EXISTS, EXISTS));
    assert_eq!((drive.is("lf"), drive.is("lb")), ("->f.txt".into(), "->nowhere.txt".into()));
    assert_eq!(beside("g.txt", "lf", true), 0);
    assert_eq!((drive.is("lf"), drive.is("f.txt")), ("=second!".into(), "=target".into()));

    // 不带的，改的是那头的名字，链接断了
    let drive = Drive::new("rename");
    assert_eq!(drive.rename("ll", "zz", THERE, false), 0);
    assert_eq!((drive.is("zz"), drive.is("f.txt"), drive.is("ll")), ("=target".into(), "没有".into(), "->lf".into()));
    // 只读的目标盖不掉（MoveFileEx 答 5）；那头只读、链接不只读的能盖
    let read_only = std::fs::Permissions::from_mode(0o444);
    std::fs::set_permissions(drive.root.join("zz"), read_only).unwrap();
    assert_eq!(drive.rename("g.txt", "zz", ITSELF, true), DENIED);
    symlink("zz", drive.root.join("lz")).unwrap();
    assert_eq!(drive.rename("g.txt", "lz", ITSELF, true), 0);
    assert_eq!((drive.is("lz"), drive.is("zz")), ("=second!".into(), "=target".into()));
}

/// 有别人开着的链接换不掉；那头开着没关系
#[test]
fn an_open_link_is_not_replaced() {
    let drive = Drive::new("open");
    let handle = drive.open("f.txt", READ, THERE).unwrap();
    assert_eq!(drive.rename("g.txt", "lf", ITSELF, true), 0);
    drive.close(handle);
    let handle = drive.open("lfa", READ, ITSELF).unwrap();
    assert_eq!(drive.rename("lf", "lfa", ITSELF, true), DENIED);
    drive.close(handle);
    assert_eq!((drive.is("lf"), drive.is("f.txt")), ("=second!".into(), "=target".into()));
    assert!(drive.is("lfa").starts_with("->"));
}

/// 清空、换新：带 FILE_OPEN_REPARSE_POINT 的把链接换成空的普通文件，那头原样；不带的清空那头，链接还在
#[test]
fn emptying_a_link_itself_keeps_the_other_end() {
    for (disposition, did) in [(0, 0), (4, 3), (5, 3)] {
        let drive = Drive::new("empty");
        let (handle, done) = drive.create("lf", READ_WRITE | 0x1_0000, disposition, ITSELF | NOT_FOLDER).unwrap();
        assert_eq!(done, did, "disposition {disposition}");
        assert_eq!(word(&drive.query(handle, 4, 40), 32), 0x20);
        drive.close(handle);
        assert_eq!((drive.is("lf"), drive.is("f.txt")), ("=".into(), "=target".into()), "disposition {disposition}");
        assert_eq!(std::fs::read_dir(&drive.root).unwrap().count(), 13, "旁边没留下东西");
        drive.close(drive.create("lfa", READ_WRITE | 0x1_0000, disposition, NOT_FOLDER).unwrap().0);
        assert_eq!((drive.is("f.txt"), drive.is("lfa").starts_with("->")), ("=".into(), true));
        // 指着文件夹的
        assert_eq!(drive.create("ld", READ_WRITE | 0x1_0000, disposition, ITSELF), Err(EXISTS));
        assert_eq!((drive.is("ld"), drive.is("d/in.txt")), ("->d".into(), "=in".into()));
    }
}

/// 断了的链接：不带的建在那头，带的看链接自己；要文件夹的不建
#[test]
fn creating_through_a_broken_link_makes_the_other_end() {
    for disposition in [0, 2, 3, 5] {
        let drive = Drive::new("broken");
        let (handle, done) = drive.create("lb", READ_WRITE | 0x1_0000, disposition, NOT_FOLDER).unwrap();
        assert_eq!(done, 2);
        drive.close(handle);
        assert_eq!((drive.is("lb"), drive.is("nowhere.txt")), ("->nowhere.txt".into(), "=".into()));
        assert_eq!(drive.create("lp", READ_WRITE | 0x1_0000, disposition, 0), Err(0xC000_003A), "那头的文件夹也没有");
    }
    let drive = Drive::new("broken");
    // 几层链接到头是断的：建在最后那头
    symlink("lb", drive.root.join("lx")).unwrap();
    drive.close(drive.create("lx", READ_WRITE, 2, NOT_FOLDER).unwrap().0);
    assert_eq!((drive.is("lx"), drive.is("nowhere.txt")), ("->lb".into(), "=".into()));
    std::fs::remove_file(drive.root.join("nowhere.txt")).unwrap();
    for disposition in [1, 4] {
        assert_eq!(drive.create("lb", READ, disposition, 0), Err(NOT_FOUND));
    }
    assert_eq!(drive.create("lb", READ, 2, FOLDER), Err(EXISTS), "CreateDirectory");
    assert_eq!(drive.create("lb", READ, 3, FOLDER), Err(0xC000_0103));
    assert_eq!(drive.create("lb", READ, 2, ITSELF), Err(EXISTS));
    for name in ["loop1", r"loop1\x"] {
        assert_eq!(drive.open(name, READ, THERE), Err(0xC000_0280), "{name}");
    }
    assert_eq!((drive.attributes("loop1"), drive.attributes(r"loop1\x")), (Ok(0x420), Err(NOT_FOUND)));
    for name in [r"lb\x", r"lf\x"] {
        assert_eq!(drive.open(name, READ, THERE), Err(0xC000_003A), "{name}");
    }
    assert_eq!(drive.is("nowhere.txt"), "没有");
}

/// 平常用不能变：不带 FILE_OPEN_REPARSE_POINT 的，最后一段、中间几段是链接都跟过去，读、写、列、在里头建和删
#[test]
fn ordinary_use_still_follows_links() {
    let drive = Drive::new("follow");
    for name in ["lf", "lfa", "ll", r"ld\in.txt"] {
        let handle = drive.open(name, READ_WRITE, NOT_FOLDER).unwrap();
        assert_eq!(word(&drive.query(handle, 4, 40), 32), 0x20, "{name}");
        assert!(word(&drive.query(handle, 5, 24), 8) > 0, "{name} 有大小");
        drive.close(handle);
    }
    // 中间几段的链接，带了也照样跟
    let handle = drive.open(r"ld\in.txt", READ, ITSELF).unwrap();
    assert_eq!(word(&drive.query(handle, 5, 24), 8), 2);
    drive.close(handle);
    drive.close(drive.create(r"ld\new.txt", READ_WRITE, 2, ITSELF).unwrap().0);
    assert_eq!(drive.is("d/new.txt"), "=");
    assert_eq!(drive.rename("g.txt", r"ld\new.txt", ITSELF, true), 0);
    assert_eq!(drive.is("d/new.txt"), "=second!");
    assert_eq!(drive.change(r"ld\new.txt", DELETE, ITSELF, 13, &[1]), 0);
    assert_eq!(drive.is("d/new.txt"), "没有");
    let handle = drive.open("ld", READ, FOLDER).unwrap();
    let names: Vec<_> = drive.list(handle).into_iter().map(|(name, ..)| name).collect();
    assert_eq!(names, [".", "..", "in.txt"]);
    drive.close(handle);
    // 结尾带反斜杠、要文件夹的：看链接自己是不是文件夹的
    assert_eq!(drive.attributes(r"ld\"), Ok(0x410));
    assert_eq!((drive.attributes(r"lf\"), drive.attributes(r"lb\")), (Err(0xC000_0103), Err(0xC000_0103)));
}

/// 按名字查、列出来的是链接自己：0x420、0x410，大小 0，标记 A000000C。整棵删的程序看这一位，不进链接
#[test]
fn links_show_themselves() {
    let drive = Drive::new("show");
    let expected = [("lf", 0x420), ("lb", 0x420), ("loop1", 0x420), ("ld", 0x410), ("le", 0x410)];
    let root = drive.open("", READ, FOLDER).unwrap();
    let listed = drive.list(root);
    drive.close(root);
    for (name, attributes) in expected {
        assert_eq!(drive.attributes(name), Ok(attributes), "{name}");
        assert!(listed.contains(&(name.into(), attributes, 0, LINK)), "{name} {listed:?}");
        let handle = drive.open(name, READ, ITSELF).unwrap();
        assert_eq!(drive.query(handle, 35, 8), [attributes.to_le_bytes(), LINK.to_le_bytes()].concat(), "{name}");
        let standard = drive.query(handle, 5, 24);
        assert_eq!(standard[..16], [0; 16], "{name} 的分配量、大小");
        assert_eq!(standard[21], u8::from(attributes & 0x10 != 0), "{name} 是不是文件夹");
        // 标记在第 68 类的 56 格属性后面
        assert_eq!(word(&drive.query(handle, 68, 72), 60), LINK, "{name}");
        drive.close(handle);
    }
    assert!(listed.contains(&("f.txt".into(), 0x20, 6, 0)));
    assert!(listed.contains(&("d".into(), 0x10, 0, 0)));
    // 指着文件夹的链接自己：里头只有 .（它自己）和 ..，不是那头的
    let handle = drive.open("ld", READ, FOLDER | ITSELF).unwrap();
    assert_eq!(drive.list(handle), [(".".into(), 0x410, 0, LINK), ("..".into(), 0x10, 0, 0)]);
    drive.close(handle);
    assert_eq!(drive.open("lf", READ, FOLDER | ITSELF), Err(0xC000_0103));
    assert_eq!(drive.open("ld", READ, NOT_FOLDER | ITSELF), Err(0xC000_00BA));
}

/// 链接自己是空的：读到末尾、大小 0、建不了映射；写不进去要说，不能假装写好了
#[test]
fn a_link_itself_holds_nothing() {
    let drive = Drive::new("nothing");
    let handle = drive.open("lf", READ_WRITE, ITSELF).unwrap();
    let (mut io, mut buffer) = ([0u64; 2], [7u64; 2]);
    let at = [handle, 0, 0, 0, io.as_mut_ptr() as u64, buffer.as_mut_ptr() as u64, 8, 0, 0];
    assert_eq!(drive.call("NtReadFile", &at), 0xC000_0011, "一读就到末尾");
    assert_eq!(buffer, [7; 2]);
    assert_eq!(drive.call("NtWriteFile", &at), DENIED);
    assert_eq!((drive.set(handle, 20, &[0; 8]), drive.set(handle, 19, &[0; 8])), (0, 0), "本来就是 0");
    assert_ne!(drive.set(handle, 20, &[1, 0, 0, 0, 0, 0, 0, 0]), 0, "变长 Mac 做不到，要说");
    let mut section = 0u64;
    // SECTION_MAP_READ、PAGE_READONLY、SEC_COMMIT
    let at = [&raw mut section as u64, 4, 0, 0, 2, 0x0800_0000, handle];
    assert_eq!(drive.call("NtCreateSection", &at), 0xC000_011E);
    drive.close(handle);
    assert_eq!((drive.is("lf"), drive.is("f.txt")), ("->f.txt".into(), "=target".into()));
}

/// 设时间（带 FILE_OPEN_REPARSE_POINT）只动链接
#[test]
fn times_set_on_a_link_stay_on_it() {
    let drive = Drive::new("times");
    let before = std::fs::metadata(drive.root.join("f.txt")).unwrap();
    let mut basic = [0u8; 40];
    // 2021-01-01
    basic[16..24].copy_from_slice(&132_539_328_000_000_000i64.to_le_bytes());
    assert_eq!(drive.change("lf", WRITE_ATTRIBUTES, ITSELF, 4, &basic), 0);
    let after = std::fs::metadata(drive.root.join("f.txt")).unwrap();
    assert_eq!((before.mtime(), before.mtime_nsec()), (after.mtime(), after.mtime_nsec()));
    assert_eq!(drive.root.join("lf").symlink_metadata().unwrap().mtime(), 1_609_459_200);
}

/// 硬链接：带的（CreateHardLinkW）新名字也是那个链接，不带的是那头的新名字；目标是链接的换掉链接
#[test]
fn hard_links_are_made_of_the_link_itself() {
    let drive = Drive::new("hard");
    assert_eq!(drive.hard_link("lf", "zz", ITSELF, false), 0);
    assert_eq!((drive.is("zz"), drive.is("f.txt")), ("->f.txt".into(), "=target".into()));
    assert_eq!(drive.hard_link("lf", "yy", THERE, false), 0);
    assert_eq!(drive.is("yy"), "=target");
    assert_eq!(drive.hard_link("ld", "xx", ITSELF, false), 0xC000_00BA);
    assert_eq!(drive.is("xx"), "没有");
    for to in ["lf", "lb"] {
        assert_eq!(drive.hard_link("g.txt", to, ITSELF, false), EXISTS, "{to}");
    }
    assert_eq!(drive.hard_link("g.txt", "lfa", ITSELF, true), 0);
    assert_eq!((drive.is("lfa"), drive.is("f.txt")), ("=second!".into(), "=target".into()));
    assert_eq!(drive.hard_link("g.txt", "ld", ITSELF, true), DENIED);
    assert_eq!((drive.is("ld"), drive.is("d/in.txt")), ("->d".into(), "=in".into()));
    // 那头有两个名字：经链接（不带）删掉的是链接写着的那个名字
    assert_eq!(drive.change("ll", DELETE, THERE, 13, &[1]), 0);
    assert_eq!((drive.is("f.txt"), drive.is("yy"), drive.is("ll")), ("没有".into(), "=target".into(), "->lf".into()));
}

/// FSCTL_GET_REPARSE_POINT：相对的照写、绝对的带盘符；不是链接的、跟过去的 C0000275
#[test]
fn a_link_tells_where_it_points() {
    let drive = Drive::new("where");
    symlink("d/in.txt", drive.root.join("deep")).unwrap();
    let ask = |name: &str, options: u32, room: u64| {
        let handle = drive.open(name, 0x10_0080, options).unwrap();
        let (mut io, mut out) = ([5u64; 2], vec![0u8; 4096]);
        let at = [handle, 0, 0, 0, io.as_mut_ptr() as u64, 0x0009_00A8, 0, 0, out.as_mut_ptr() as u64, room];
        let status = drive.call("NtFsControlFile", &at);
        drive.close(handle);
        out.truncate(io[1] as usize);
        (status, out)
    };
    let text = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let (status, bytes) = ask("deep", ITSELF, 4096);
    assert_eq!((status, word(&bytes, 0), word(&bytes, 16)), (0, LINK, 1));
    assert_eq!(bytes[20..], [text(r"d\in.txt"), text(r"d\in.txt")].concat());
    let (status, bytes) = ask("lfa", ITSELF, 4096);
    assert_eq!((status, word(&bytes, 16)), (0, 0));
    assert!(bytes[20..].ends_with(&text(r"\??\D:\f.txt")), "{bytes:?}");
    assert_eq!((ask("deep", ITSELF, 22).0, ask("deep", ITSELF, 30).0), (0xC000_0023, 0x8000_0005));
    assert_eq!((ask("lf", THERE, 4096).0, ask("f.txt", ITSELF, 4096).0), (0xC000_0275, 0xC000_0275));
}

/// `C:\windows\Fonts` 里指着 Mac 字体的链接是底座自己摆的：看着是普通文件，删、改名、清空都不行，带不带那一位都一样；
/// 从 Z: 这种没护着的盘进来是平常的链接，删的只是链接，Mac 的字体还在
#[test]
fn guarded_font_links_stay_ordinary_and_untouched() {
    let drive = Drive::new("fonts");
    std::fs::create_dir_all(drive.root.join("c/windows/Fonts")).unwrap();
    let fonts = drive.root.join("c/windows/Fonts");
    symlink(drive.root.join("f.txt"), fonts.join("Foo.ttf")).unwrap();
    drive.calls.drives.set(b'D', drive.root.join("c"));
    drive.calls.drives.guard_links(b'D', r"windows\Fonts", fonts);
    let name = r"windows\Fonts\Foo.ttf";
    assert_eq!(drive.attributes(name), Ok(0x20));
    let folder = drive.open(r"windows\Fonts", READ, FOLDER).unwrap();
    assert!(drive.list(folder).contains(&("Foo.ttf".into(), 0x20, 6, 0)));
    drive.close(folder);
    for options in [ITSELF, THERE] {
        assert_eq!(drive.open(name, DELETE, options | ON_CLOSE), Err(DENIED));
        assert_eq!(drive.change(name, DELETE, options, 13, &[1]), DENIED);
        assert_eq!(drive.create(name, READ_WRITE, 5, options), Err(DENIED));
        assert_eq!(drive.rename(name, r"windows\x.ttf", options, false), DENIED);
        let handle = drive.open(name, READ, options).unwrap();
        assert_eq!(word(&drive.query(handle, 5, 24), 8), 6, "读得到那头的");
        drive.close(handle);
    }
    // 别的文件盖不到它上面
    std::fs::write(drive.root.join("c/windows/new.ttf"), "new").unwrap();
    assert_eq!(drive.rename(r"windows\new.ttf", name, ITSELF, true), DENIED);
    assert_eq!(drive.is("f.txt"), "=target");
    // 另一个盘符进来，没护着
    drive.calls.drives.set(b'D', drive.root.clone());
    assert_eq!(drive.attributes(r"c\windows\Fonts\Foo.ttf"), Ok(0x420));
}
