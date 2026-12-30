// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盘上的符号链接：删、改名、清空、设属性、建硬链接动的是哪一个。写错了丢的是用户的文件，所以从系统调用的入口测，
//! 依据真 Windows Server 2025 的答案和公开文档。Mac 属性记录损坏时，按 ADR 0251、0255 核对原件。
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
        padded.resize(arguments.len().max(12), 0);
        // 安全：参数在这次调用里一直在
        answer(NUMBER, unsafe { Arguments::new(padded.as_ptr()) })
    }

    /// NtCreateFile：答句柄和做了什么
    fn create(&self, name: &str, access: u32, disposition: u32, options: u32) -> Result<(u64, u64), u32> {
        self.create_as(name, access, disposition, options, 0x80)
    }

    /// 同上，带属性
    fn create_as(
        &self,
        name: &str,
        access: u32,
        disposition: u32,
        options: u32,
        attributes: u32,
    ) -> Result<(u64, u64), u32> {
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
                attributes.into(),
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
        self.open_shared(name, access, options, ALL_SHARE)
    }

    fn open_shared(&self, name: &str, access: u32, options: u32, share: u32) -> Result<u64, u32> {
        let path = named(&format!(r"\??\D:\{name}"));
        let (mut handle, mut io) = (0u64, [0u64; 2]);
        let at = [&raw mut handle as u64, access.into(), path.attributes.as_ptr() as u64, io.as_mut_ptr() as u64];
        match self.call("NtOpenFile", &[at[0], at[1], at[2], at[3], share.into(), (options | SYNC).into()]) {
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

/// 设属性：不能设的位（重解析点 0x400、压缩、稀疏、加密这些）不算，照样成功；读出来改一位再设回去要成。
/// 给文件设文件夹位、给文件夹设临时的 C000000D、什么都不动。真 Windows Server 2025 第 4 类，设以前都是 0x80
#[test]
fn attributes_that_cannot_be_set_are_ignored() {
    const REFUSED: u32 = 0xC000_000D;
    let drive = Drive::new("attributes");
    let set = |name: &str, attributes: u32| {
        let mut basic = [0u8; 40];
        basic[32..36].copy_from_slice(&attributes.to_le_bytes());
        drive.change(name, WRITE_ATTRIBUTES, ITSELF, 4, &basic)
    };
    // 设的、文件最后是什么、文件夹最后是什么；链接的再加 0x400
    for (given, file, folder) in [
        (0x400, Ok(0x80), Ok(0x10)),
        (0x402, Ok(2), Ok(0x12)),
        (0x422, Ok(0x22), Ok(0x32)),
        (0x412, Err(REFUSED), Ok(0x12)),
        (0x10, Err(REFUSED), Ok(0x10)),
        (0x200, Ok(0x80), Ok(0x10)),
        (0x802, Ok(2), Ok(0x12)),
        (0x2002, Ok(0x2002), Ok(0x2012)),
        (0x4002, Ok(2), Ok(0x12)),
        (0x8, Ok(0x80), Ok(0x10)),
        (0x42, Ok(2), Ok(0x12)),
        (0x100, Ok(0x100), Err(REFUSED)),
        (0x2_0002, Ok(0x2_0002), Ok(0x2_0012)),
        (0x8_0002, Ok(0x8_0002), Ok(0x8_0012)),
        (0x10_0002, Ok(0x10_0002), Ok(0x10_0012)),
        (0x40_0002, Ok(2), Ok(0x12)),
        (0x8000_0002, Ok(2), Ok(0x12)),
        (0xffff_ffef, Ok(0x1a_3127), Err(REFUSED)),
        (0xffff_ffff, Err(REFUSED), Err(REFUSED)),
    ] {
        for (name, after, none) in
            [("f.txt", file, 0x80), ("d", folder, 0x10), ("lf", file, 0x400), ("ld", folder, 0x410)]
        {
            assert_eq!(set(name, 0x80), 0, "{name}");
            assert_eq!(drive.attributes(name), Ok(none), "{name}");
            let link = none & 0x400;
            let after = after.map(|a| if link != 0 { a & !0x80 | link } else { a });
            assert_eq!(set(name, given), after.err().unwrap_or(0), "{name} {given:#x}");
            assert_eq!(drive.attributes(name), Ok(after.unwrap_or(none)), "{name} {given:#x}");
        }
    }
    // SetFileAttributes(名字, GetFileAttributes(名字) | 隐藏)，再去掉
    for name in ["f.txt", "d", "lf", "ld"] {
        assert_eq!(set(name, 0xa0), 0);
        let now = drive.attributes(name).unwrap();
        assert_eq!((set(name, now | 2), drive.attributes(name)), (0, Ok(now | 2)), "{name}");
        assert_eq!((set(name, now), drive.attributes(name)), (0, Ok(now)), "{name}");
    }
}

/// 句柄开着的时候，名字在外面（别的程序、Mac 上）怎么变的。`s` 是经它开的，`k` 是另一个名字
#[derive(Debug, Clone, Copy, PartialEq)]
enum Outside {
    /// 加了 k，按 k 查过
    Linked,
    /// 改名成 z，s 上放了新的
    Renamed,
    /// 挪到 d2/z，s 上放了新的
    Moved,
    /// 在 d3 里开的 s：加了 k，d3 改名成 d4
    LinkedFolderRenamed,
    /// 在 d3 里开的 s：d3 改名成 d4，d3 重新建了、里面又有一个 s
    FolderRenamed,
    /// 开的时候就有 k：s 改名成 z
    TwoRenamed,
    /// 删了，s 上放了新的
    Gone,
    /// 开的时候就有 k：s 删了，放了新的
    TwoGone,
}
use Outside::*;

impl Outside {
    const ALL: [Outside; 8] = [Linked, Renamed, Moved, LinkedFolderRenamed, FolderRenamed, TwoRenamed, Gone, TwoGone];

    /// 开的名字
    fn opened(self) -> &'static str {
        if matches!(self, LinkedFolderRenamed | FolderRenamed) {
            r"d3\s"
        } else {
            "s"
        }
    }

    /// 变了以后开的那个名字在哪；没了的 None
    fn now(self) -> Option<&'static str> {
        match self {
            Linked => Some("s"),
            Renamed | TwoRenamed => Some("z"),
            Moved => Some("d2/z"),
            LinkedFolderRenamed | FolderRenamed => Some("d4/s"),
            Gone | TwoGone => None,
        }
    }

    /// 别的名字、后来放上去的：都不能动
    fn others(self) -> &'static [&'static str] {
        match self {
            Linked | LinkedFolderRenamed | TwoRenamed => &["k"],
            Renamed | Moved | Gone => &["s"],
            FolderRenamed => &["d3/s"],
            TwoGone => &["k", "s"],
        }
    }

    fn before(self, root: &std::path::Path, link: bool) {
        let s = root.join(self.opened().replace('\\', "/"));
        std::fs::create_dir(root.join("d3")).unwrap();
        if link {
            symlink("f.txt", &s).unwrap();
        } else {
            std::fs::write(&s, "old").unwrap();
        }
        if matches!(self, TwoRenamed | TwoGone) {
            std::fs::hard_link(&s, root.join("k")).unwrap();
        }
    }

    fn after(self, root: &std::path::Path) {
        use std::fs::{create_dir, hard_link, remove_file, rename, write};
        let at = |name: &str| root.join(name);
        match self {
            Linked => hard_link(at("s"), at("k")).unwrap(),
            Renamed | TwoRenamed => rename(at("s"), at("z")).unwrap(),
            Moved => rename(at("s"), at("d2/z")).unwrap(),
            LinkedFolderRenamed => {
                hard_link(at("d3/s"), at("k")).unwrap();
                rename(at("d3"), at("d4")).unwrap();
            }
            FolderRenamed => {
                rename(at("d3"), at("d4")).unwrap();
                create_dir(at("d3")).unwrap();
            }
            Gone | TwoGone => remove_file(at("s")).unwrap(),
        }
        if self != TwoRenamed {
            for name in self.others().iter().filter(|name| **name != "k") {
                write(at(name), "new").unwrap();
            }
        }
        // Mac 从此当这个文件叫 k（F_GETPATH 答最近查过的名字）
        let _ = at("k").symlink_metadata();
    }
}

/// 每一种，开的是普通文件和符号链接自己。有几个名字的符号链接在外面改名的除外：Mac 分不出它的几个名字，底座当名字没了
fn all_outside() -> impl Iterator<Item = (Outside, bool)> {
    let both = Outside::ALL.into_iter().flat_map(|outside| [(outside, false), (outside, true)]);
    both.filter(|which| *which != (TwoRenamed, true))
}

impl Drive {
    /// 照 `outside` 摆好，经 `s` 打开（`options` 另加的），名字在外面变了
    fn opened_then(&self, outside: Outside, link: bool, options: u32) -> u64 {
        outside.before(&self.root, link);
        let handle = self.open(outside.opened(), DELETE | 0x180, ITSELF | options).unwrap();
        outside.after(&self.root);
        handle
    }

    /// 别的名字、后来放上去的都原样
    fn untouched(&self, outside: Outside, what: &str) {
        for name in outside.others() {
            assert_ne!(self.is(name), "没有", "{outside:?} {what}：动了 {name}");
            if *name != "k" {
                assert_eq!(self.is(name), "=new", "{outside:?} {what}");
            }
        }
        assert_eq!(self.is("f.txt"), "=target", "{outside:?} {what}");
    }
}

/// 关时删的是经它开的那个名字：改了名、挪了、上层文件夹改了名的跟着去删，别的名字、后来放在原处的不碰；
/// 名字已经没了的，设删除、取消都是 C0000123（真 Windows Server 2025；上层文件夹改名真 Windows 不让，Mac 上拦不住）
#[test]
fn deleting_follows_the_name_it_was_opened_by() {
    const DELETED: u32 = 0xC000_0123;
    for (outside, link) in all_outside() {
        for (what, class, bytes) in [("关时删", 0, vec![]), ("13", 13, vec![1]), ("64 POSIX", 64, vec![3, 0, 0, 0])]
        {
            let drive = Drive::new("follow-delete");
            let handle = drive.opened_then(outside, link, if class == 0 { ON_CLOSE } else { 0 });
            if class != 0 {
                let gone = if outside.now().is_none() { DELETED } else { 0 };
                assert_eq!(drive.set(handle, class, &bytes), gone, "{outside:?} {what} 链接 {link}");
                if gone != 0 {
                    let keep = vec![0; bytes.len()];
                    assert_eq!(drive.set(handle, class, &keep), gone, "{outside:?} {what} 取消");
                }
            }
            drive.close(handle);
            drive.untouched(outside, what);
            if let Some(now) = outside.now() {
                assert_eq!(drive.is(now), "没有", "{outside:?} {what} 链接 {link}");
            }
        }
    }
}

/// 改名、建硬链接动的也是经它开的那个名字，不会挪走后来放在原处的。名字没了的改名答 C0000022，目标有没有都一样；
/// 建硬链接要是文件还有别的名字就成，一个都没有了的 C0000022；只给一段名字的（没有文件夹可放了）C000000D
/// （真 Windows Server 2025）
#[test]
fn renaming_and_linking_follow_the_name_it_was_opened_by() {
    const NO_FOLDER: u32 = 0xC000_000D;
    let simple = |to: &str| {
        let name: Vec<u8> = to.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut out = vec![0u8; 20];
        out[16..20].copy_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(&name);
        out.resize(out.len().max(24), 0);
        out
    };
    for (outside, link) in all_outside() {
        let old = if link { "->f.txt" } else { "=old" };
        let gone = outside.now().is_none();
        let folder = outside.now().map_or("", |now| &now[..now.rfind('/').map_or(0, |at| at + 1)]);
        // 类、给的名字、最后在哪、名字没了时答什么
        let linked = if outside == Gone { DENIED } else { 0 };
        for (class, bytes, to, answer) in [
            (10, name_bytes("moved", false), "moved".to_string(), DENIED),
            (10, name_bytes("g.txt", true), "g.txt".into(), DENIED),
            (10, simple("moved"), format!("{folder}moved"), DENIED),
            (11, name_bytes("moved", false), "moved".into(), linked),
            (11, name_bytes("g.txt", true), "g.txt".into(), linked),
            (11, simple("moved"), format!("{folder}moved"), if outside == Gone { DENIED } else { NO_FOLDER }),
        ] {
            let drive = Drive::new("follow-rename");
            let handle = drive.opened_then(outside, link, 0);
            let what = format!("第 {class} 类 {to} 链接 {link}");
            let answer = if gone { answer } else { 0 };
            let before = drive.is(&to);
            assert_eq!(drive.set(handle, class, &bytes), answer, "{outside:?} {what}");
            drive.untouched(outside, &what);
            assert_eq!(drive.is(&to), if answer == 0 { old } else { &before }, "{outside:?} {what}");
            if let Some(now) = outside.now() {
                assert_eq!(drive.is(now), if class == 10 { "没有" } else { old }, "{outside:?} {what}");
            }
            // 改了名以后再删，删的是新名字
            if class == 10 && !gone {
                assert_eq!(drive.set(handle, 13, &[1]), 0);
            }
            drive.close(handle);
            drive.untouched(outside, &what);
            if class == 10 && !gone {
                assert_eq!(drive.is(&to), "没有", "{outside:?} {what} 再删");
            }
        }
    }
    // 目标有了、不替换：先说名字没了
    let drive = Drive::new("follow-exists");
    let handle = drive.opened_then(Gone, false, 0);
    for class in [10, 11] {
        assert_eq!(drive.set(handle, class, &name_bytes("g.txt", false)), DENIED);
    }
    drive.close(handle);
    let drive = Drive::new("follow-exists-two");
    let handle = drive.opened_then(TwoGone, false, 0);
    assert_eq!(drive.set(handle, 10, &name_bytes("g.txt", false)), DENIED);
    assert_eq!(drive.set(handle, 11, &name_bytes("g.txt", false)), EXISTS);
    // 换掉后来放在原处的：换上的是还有名字的旧文件
    assert_eq!(drive.set(handle, 11, &name_bytes("s", true)), 0);
    assert_eq!(drive.is("s"), "=old");
    drive.close(handle);
}

/// 经一个打开照 POSIX 删了名字，文件还有别的名字：别的打开问叫什么，答没以前的，不答别的名字（真 Windows Server 2025 答一个内部的名字）
#[test]
fn a_name_gone_is_not_answered_with_another() {
    for before in [true, false] {
        let drive = Drive::new("gone-name");
        let link = || std::fs::hard_link(drive.root.join("s"), drive.root.join("k")).unwrap();
        std::fs::write(drive.root.join("s"), "old").unwrap();
        if before {
            link();
        }
        let handle = drive.open("s", DELETE | 0x80, ITSELF).unwrap();
        if !before {
            link();
        }
        let other = drive.open("s", DELETE, ITSELF).unwrap();
        assert_eq!(drive.set(other, 64, &[3, 0, 0, 0]), 0);
        drive.close(other);
        assert_eq!((drive.is("s"), drive.is("k")), ("没有".into(), "=old".into()));
        for _ in 0..2 {
            let name = drive.query(handle, 9, 64);
            let name = String::from_utf16_lossy(
                &name[4..4 + word(&name, 0) as usize]
                    .chunks(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .collect::<Vec<_>>(),
            );
            assert_eq!(name, r"\s", "先有 {before}");
            // Mac 从此当它叫 k
            let _ = drive.root.join("k").symlink_metadata();
        }
        // 同一个文件又有了叫 s 的名字，也不是经它开的那个了
        std::fs::hard_link(drive.root.join("k"), drive.root.join("s")).unwrap();
        assert_eq!(drive.set(handle, 13, &[1]), 0xC000_0123, "先有 {before}");
        drive.close(handle);
        assert_eq!((drive.is("s"), drive.is("k")), ("=old".into(), "=old".into()));
    }
}

/// FILE_CREATE（文档「NtCreateFile」）：新建，已经有了就不成
const NEW: u32 = 2;

/// 建的时候给的属性留得下的比后来设的少：0x2000、0x20000、0x80000、0x100000 都不留（真 Windows Server 2025，给 0x1A3127 是 0x1127）
#[test]
fn attributes_given_when_making_a_file() {
    let drive = Drive::new("made");
    let (handle, _) = drive.create_as("n", WRITE_ATTRIBUTES | 0x80, NEW, 0, 0x1a_3127).unwrap();
    assert_eq!(word(&drive.query(handle, 4, 40), 32), 0x1127);
    drive.close(handle);
}

/// 名字从头到尾分得清是哪个：怎么知道的各不一样，删的、动的都是经它开的那个（真 Windows Server 2025）
#[test]
fn the_name_is_known_however_it_came_about() {
    use std::fs::{hard_link, remove_file, rename, write};
    let gone = |drive: &Drive, name: &str| assert_eq!(drive.is(name), "没有", "{name}");
    let delete = |drive: &Drive, handle: u64| drive.set(handle, 13, &[1]);
    let new = |tag: &str| {
        let drive = Drive::new(tag);
        write(drive.root.join("s"), "old").unwrap();
        drive
    };
    // 刚建的，别处又加了 k
    let drive = Drive::new("known-made");
    let (handle, _) = drive.create("s", DELETE | 2, NEW, 0).unwrap();
    hard_link(drive.root.join("s"), drive.root.join("k")).unwrap();
    assert!(drive.root.join("k").symlink_metadata().is_ok());
    assert_eq!(delete(&drive, handle), 0);
    drive.close(handle);
    gone(&drive, "s");
    assert_eq!(drive.is("k"), "=");

    // 先有一个不要 DELETE 的打开，再来一个要的
    let drive = new("known-second");
    let first = drive.open("s", WRITE_ATTRIBUTES, ITSELF).unwrap();
    let handle = drive.open("s", DELETE, ITSELF).unwrap();
    hard_link(drive.root.join("s"), drive.root.join("k")).unwrap();
    assert!(drive.root.join("k").symlink_metadata().is_ok());
    assert_eq!(delete(&drive, handle), 0);
    drive.close(handle);
    drive.close(first);
    gone(&drive, "s");
    assert_eq!(drive.is("k"), "=old");

    // 经它自己建了第二个名字，再在外面改名
    let drive = new("known-linked");
    let handle = drive.open("s", DELETE, ITSELF).unwrap();
    assert_eq!(drive.set(handle, 11, &name_bytes("k", false)), 0);
    rename(drive.root.join("s"), drive.root.join("z")).unwrap();
    assert!(drive.root.join("k").symlink_metadata().is_ok());
    assert_eq!(delete(&drive, handle), 0);
    drive.close(handle);
    gone(&drive, "z");
    assert_eq!(drive.is("k"), "=old");

    // 两个名字，经 s 开着，s 在外面删了，再经 k 开：是两个名字，不是一个
    let drive = new("known-other");
    hard_link(drive.root.join("s"), drive.root.join("k")).unwrap();
    let handle = drive.open("s", DELETE, ITSELF).unwrap();
    remove_file(drive.root.join("s")).unwrap();
    let other = drive.open("k", DELETE, ITSELF).unwrap();
    assert_eq!(delete(&drive, handle), 0xC000_0123);
    drive.close(handle);
    assert_eq!(drive.is("k"), "=old");
    assert_eq!(delete(&drive, other), 0);
    drive.close(other);
    gone(&drive, "k");

    // 两个名字在两个文件夹里，没要 DELETE：短名建在经它开的那个旁边
    let drive = Drive::new("known-beside");
    write(drive.root.join("d2/s"), "old").unwrap();
    hard_link(drive.root.join("d2/s"), drive.root.join("k")).unwrap();
    let handle = drive.open(r"d2\s", WRITE_ATTRIBUTES, ITSELF).unwrap();
    assert!(drive.root.join("k").symlink_metadata().is_ok());
    let mut bytes = vec![0u8; 24];
    bytes[16] = 2;
    bytes[20] = b'q';
    assert_eq!(drive.set(handle, 11, &bytes), 0);
    assert_eq!((drive.is("d2/q"), drive.is("q")), ("=old".into(), "没有".into()));
    drive.close(handle);
}

/// 改成文件自己的另一个名字：原来的没了，那个留着，替不替换都一样（真 Windows Server 2025）；之后句柄跟着那个名字。
/// 只改大小写的还是它自己，不能删
#[test]
fn renaming_to_its_other_name() {
    for replace in [false, true] {
        let drive = Drive::new("rename-other");
        std::fs::write(drive.root.join("s"), "old").unwrap();
        std::fs::hard_link(drive.root.join("s"), drive.root.join("k")).unwrap();
        let handle = drive.open("s", DELETE, ITSELF).unwrap();
        assert_eq!(drive.set(handle, 10, &name_bytes("k", replace)), 0);
        assert_eq!((drive.is("s"), drive.is("k")), ("没有".into(), "=old".into()));
        // 只剩一个名字了：再在外面改名也跟得上
        assert_eq!(drive.set(handle, 10, &name_bytes("K", replace)), 0);
        assert_eq!(drive.is("k"), "=old");
        std::fs::rename(drive.root.join("k"), drive.root.join("z")).unwrap();
        assert_eq!(drive.set(handle, 13, &[1]), 0);
        drive.close(handle);
        assert_eq!(drive.is("z"), "没有");
        // 有两个名字时只改大小写
        std::fs::write(drive.root.join("a"), "a").unwrap();
        std::fs::hard_link(drive.root.join("a"), drive.root.join("b")).unwrap();
        let handle = drive.open("a", DELETE, ITSELF).unwrap();
        assert_eq!(drive.set(handle, 10, &name_bytes("A", replace)), 0);
        drive.close(handle);
        assert_eq!((drive.is("a"), drive.is("b")), ("=a".into(), "=a".into()));
    }
}

/// 建硬链接不用 DELETE 权限（CreateHardLinkW 只要写属性）：开着的时候别处又加了一个名字，照样按短名字建得成，经哪个名字开的都行；
/// 换掉已经有的也不留下临时的名字
#[test]
fn linking_without_the_right_to_delete() {
    let drive = Drive::new("link-plain");
    std::fs::write(drive.root.join("s"), "old").unwrap();
    let handle = drive.open("s", WRITE_ATTRIBUTES, ITSELF).unwrap();
    std::fs::hard_link(drive.root.join("s"), drive.root.join("k")).unwrap();
    let mut bytes = vec![0u8; 24];
    bytes[16] = 2;
    bytes[20] = b'q';
    assert_eq!((drive.set(handle, 11, &bytes), drive.is("q")), (0, "=old".into()));
    let count = || std::fs::read_dir(&drive.root).unwrap().count();
    let before = count();
    assert_eq!((drive.set(handle, 11, &name_bytes("g.txt", true)), drive.is("g.txt")), (0, "=old".into()));
    assert_eq!(count(), before);
    drive.close(handle);
}

/// 名字在外面被换掉的：链接数 0、待删；时间、属性还能设，不碰后来的（真 Windows Server 2025）
#[test]
fn a_file_without_a_name_is_as_good_as_deleted() {
    let drive = Drive::new("nameless");
    let handle = drive.opened_then(Gone, false, 0);
    let standard = drive.query(handle, 5, 24);
    assert_eq!((word(&standard, 16), standard[20]), (0, 1));
    let mut basic = [0u8; 40];
    basic[32] = 4;
    std::fs::rename(drive.root.join("d"), drive.root.join("d9")).unwrap();
    assert_eq!(drive.set(handle, 4, &basic), 0);
    assert_eq!((word(&drive.query(handle, 4, 40), 32), drive.attributes("s")), (4, Ok(0x20)));
    drive.close(handle);
    // 它在的文件夹也没了
    let gone = drive.open(r"d2", 0x10_0080, FOLDER).map(|h| drive.close(h));
    assert_eq!(gone, Ok(()));
    std::fs::write(drive.root.join("d2/x"), "x").unwrap();
    let handle = drive.open(r"d2\x", DELETE | 0x180, 0).unwrap();
    std::fs::remove_dir_all(drive.root.join("d2")).unwrap();
    assert_eq!(drive.set(handle, 4, &basic), 0);
    drive.close(handle);
}

/// 文件夹也一样：删了又建的同名文件夹不是它，改名 C0000022、删 C0000123、标准信息是 0 个链接、待删；
/// 改了名的跟着（真 Windows Server 2025）
#[test]
fn a_folder_made_again_is_another_one() {
    for (removed, class, bytes, answer) in [
        (true, 10, name_bytes("moved", false), DENIED),
        (true, 13, vec![1], 0xC000_0123),
        (true, 64, vec![3, 0, 0, 0], 0xC000_0123),
        (false, 10, name_bytes("moved", false), 0),
        (false, 13, vec![1], 0),
    ] {
        let drive = Drive::new("folder-again");
        std::fs::create_dir(drive.root.join("a")).unwrap();
        let handle = drive.open("a", DELETE | 0x80, FOLDER).unwrap();
        if removed {
            std::fs::remove_dir(drive.root.join("a")).unwrap();
        } else {
            std::fs::rename(drive.root.join("a"), drive.root.join("b")).unwrap();
        }
        std::fs::create_dir(drive.root.join("a")).unwrap();
        assert_eq!(drive.set(handle, class, &bytes), answer, "删过 {removed} 第 {class} 类");
        if removed {
            let standard = drive.query(handle, 5, 24);
            assert_eq!((word(&standard, 16), standard[20], standard[21]), (0, 1, 1));
        }
        drive.close(handle);
        assert_eq!((drive.is("a"), drive.is("b")), ("文件夹".into(), "没有".into()), "删过 {removed} 第 {class} 类");
        assert_eq!(drive.is("moved"), if class == 10 && !removed { "文件夹" } else { "没有" });
    }
}

impl Drive {
    /// 一个空文件夹当盘 `D:`
    fn on(root: PathBuf) -> Drive {
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let calls = calls();
        calls.drives.set(b'D', root.clone());
        Drive { calls, root }
    }

    /// 同 [`Drive::on`]，在临时文件夹里；放好写着 old 的 `first`，`more` 是它别的名字
    fn with(tag: &str, first: &str, more: &[&str]) -> Drive {
        let drive = Drive::on(std::env::temp_dir().join(format!("keainie-names-{tag}-{}", std::process::id())));
        std::fs::write(drive.root.join(first), "old").unwrap();
        for name in more {
            drive.also(first, name);
        }
        drive
    }

    /// 在外面（别的程序、Mac 上）给 `from` 加一个名字
    fn also(&self, from: &str, to: &str) {
        std::fs::hard_link(self.root.join(from), self.root.join(to)).unwrap();
        // Mac 从此当这个文件叫 `to`（F_GETPATH 答最近查过的名字）
        assert!(self.root.join(to).symlink_metadata().is_ok());
    }

    /// 在外面改名、删
    fn mv(&self, from: &str, to: &str) {
        std::fs::rename(self.root.join(from), self.root.join(to)).unwrap();
    }
    fn rm(&self, name: &str) {
        std::fs::remove_file(self.root.join(name)).unwrap();
    }

    /// 文件夹里都叫什么，照写的样子
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(&self.root).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        // Mac 自己在 FAT32、exFAT 上放的
        names.retain(|name| !name.starts_with("._") && name != ".fseventsd");
        names.sort();
        names
    }

    /// 第 9 类：叫什么
    fn name_of(&self, handle: u64) -> String {
        let bytes = self.query(handle, 9, 256);
        let text = bytes[4..4 + word(&bytes, 0) as usize].chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        String::from_utf16_lossy(&text.collect::<Vec<_>>())
    }

    /// fclasses.c、q_pipename.c：第 48 类拒绝和截断时，还要看状态块、缓冲区到底写了多少。
    fn normalized(&self, handle: u64, room: usize) -> (u32, [u64; 2], [u8; 600]) {
        let mut io = [0x5555u64; 2];
        let mut out = [0xa5u8; 600];
        assert!(room <= out.len());
        let args = [handle, io.as_mut_ptr() as u64, out.as_mut_ptr() as u64, room as u64, 48];
        (self.call("NtQueryInformationFile", &args), io, out)
    }

    /// 第 5 类：几个链接、待删没有
    fn links(&self, handle: u64) -> (u32, bool) {
        let standard = self.query(handle, 5, 24);
        (word(&standard, 16), standard[20] != 0)
    }

    fn delete(&self, handle: u64) -> u32 {
        self.set(handle, 13, &[1])
    }

    /// 写在开头（要 [`READ_WRITE`]）
    fn write(&self, handle: u64, text: &str) {
        let (mut io, at) = ([0u64; 2], 0u64);
        let to =
            [handle, 0, 0, 0, io.as_mut_ptr() as u64, text.as_ptr() as u64, text.len() as u64, &raw const at as u64];
        assert_eq!(self.call("NtWriteFile", &to), 0);
    }
}

const DELETED: u32 = 0xC000_0123;

/// 改成文件自己的另一个名字，那个名字正给别的句柄开着、设了删除（或者没设）：答 0，剩下的就是程序写的那个，替不替换都一样；
/// 两个句柄从此是同一个名字，设过的删除不算了，关了不会没。以后哪个设删除都算数（真 Windows Server 2025，Drive 是 D:）
#[test]
fn renaming_to_a_name_that_is_going_keeps_the_file() {
    for (to, replace, going) in [
        ("k", true, true),
        ("K", true, true),
        ("k", false, true),
        ("K", false, true),
        ("k", true, false),
        ("K", false, false),
    ] {
        let what = format!("{to} 替换 {replace} 正在删 {going}");
        let drive = Drive::with("going", "s", &["k"]);
        let k = drive.open("k", DELETE, ITSELF).unwrap();
        let s = drive.open("s", DELETE, ITSELF).unwrap();
        if going {
            assert_eq!(drive.delete(k), 0);
        }
        assert_eq!(drive.set(s, 10, &name_bytes(to, replace)), 0, "{what}");
        assert_eq!((drive.names(), drive.is(to)), (vec![to.to_string()], "=old".into()), "{what}");
        for handle in [s, k] {
            assert_eq!((drive.name_of(handle), drive.links(handle)), (format!(r"\{to}"), (1, false)), "{what}");
        }
        assert_eq!((drive.delete(k), drive.links(s)), (0, (0, true)), "{what}");
        assert_eq!(drive.set(k, 13, &[0]), 0, "{what}");
        drive.close(k);
        assert_eq!(drive.names(), [to], "{what}");
        assert_eq!(drive.delete(s), 0, "{what}");
        drive.close(s);
        assert_eq!(drive.names(), Vec::<String>::new(), "{what}");
    }
    // 建硬链接换掉自己正在删的名字：什么都不变，删还是照删
    let drive = Drive::with("going-link", "s", &["k"]);
    let k = drive.open("k", DELETE, ITSELF).unwrap();
    assert_eq!(drive.delete(k), 0);
    assert_eq!(drive.hard_link("s", "k", ITSELF, true), 0);
    assert_eq!(drive.hard_link("s", "k", ITSELF, false), EXISTS);
    drive.close(k);
    assert_eq!((drive.names(), drive.is("s")), (vec!["s".to_string()], "=old".into()));
    // 别的文件正在删的名字还是不行
    std::fs::write(drive.root.join("o"), "other").unwrap();
    let other = drive.open("o", DELETE, ITSELF).unwrap();
    assert_eq!(drive.delete(other), 0);
    assert_eq!((drive.rename("s", "o", ITSELF, true), drive.rename("s", "o", ITSELF, false)), (PENDING, EXISTS));
    assert_eq!((drive.hard_link("s", "o", ITSELF, true), drive.hard_link("s", "o", ITSELF, false)), (PENDING, EXISTS));
    drive.close(other);
}

/// 同上，设删除的是另一个底座进程，这边看不见：它关了以后文件还在（真 Windows Server 2025 上两个进程也是这个答案）。
/// 那边是把这个测试程序自己再开一份，开着 k 等在那里
#[test]
fn a_deletion_set_by_another_process_never_takes_the_last_name() {
    use std::io::{BufRead, Write};
    const THERE_AT: &str = "KEAINIE_TEST_NAMES_AT";
    const ME: &str = "a_deletion_set_by_another_process_never_takes_the_last_name";
    let mut line = String::new();
    if let Ok(root) = std::env::var(THERE_AT) {
        // 另一个进程那边。文件夹是这边的，不归它删
        let drive = std::mem::ManuallyDrop::new(Drive { calls: calls(), root: root.into() });
        drive.calls.drives.set(b'D', drive.root.clone());
        let on_close = drive.root.join("on-close").exists();
        let k = drive.open("k", DELETE, ITSELF | if on_close { ON_CLOSE } else { 0 }).unwrap();
        assert!(on_close || drive.delete(k) == 0);
        println!("\nready");
        std::io::stdin().read_line(&mut line).unwrap();
        drive.close(k);
        return;
    }
    for on_close in [false, true] {
        for (first, to) in [(true, "k"), (true, "K"), (false, "k")] {
            // k 也可能是那边开着以后才有第二个名字的
            let drive = Drive::with("elsewhere", if first { "s" } else { "k" }, if first { &["k"] } else { &[] });
            if on_close {
                std::fs::create_dir(drive.root.join("on-close")).unwrap();
            }
            let mut there = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", ME, "--nocapture"])
                .env(THERE_AT, &drive.root)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let mut said = std::io::BufReader::new(there.stdout.take().unwrap()).lines();
            assert!(said.by_ref().any(|line| line.unwrap() == "ready"), "那边没开成");
            if !first {
                drive.also("k", "s");
            }
            let s = drive.open("s", DELETE, ITSELF).unwrap();
            assert_eq!(drive.set(s, 10, &name_bytes(to, true)), 0);
            assert_eq!((drive.is("s"), drive.is(to)), ("没有".into(), "=old".into()));
            assert_eq!(drive.links(s), (1, false), "那边设的已经不算了");
            there.stdin.take().unwrap().write_all(b"\n").unwrap();
            assert!(there.wait().unwrap().success());
            assert_eq!(drive.is(to), "=old", "{to} 先有 {first} 关时删 {on_close}");
            assert_eq!((drive.name_of(s), drive.links(s)), (format!(r"\{to}"), (1, false)));
            assert_eq!(drive.delete(s), 0);
            drive.close(s);
            assert_eq!(drive.is(to), "没有");
        }
    }
}

/// 两个名字都开着，换成一个以后别的名字不受影响；符号链接自己有几个名字的也一样（Mac 分不出是哪个）
#[test]
fn other_names_stay_known_when_one_is_changed() {
    for link in [false, true] {
        let drive = Drive::on(std::env::temp_dir().join(format!("keainie-names-three-{}", std::process::id())));
        let old = if link { "->f" } else { "=old" };
        if link {
            symlink("f", drive.root.join("a")).unwrap();
        } else {
            std::fs::write(drive.root.join("a"), "old").unwrap();
        }
        drive.also("a", "b");
        drive.also("a", "c");
        let [a, b, c] = ["a", "b", "c"].map(|name| drive.open(name, DELETE, ITSELF).unwrap());
        // 改名、改成另一个名字、经它建新的、删掉一个，每一样过后别的还认得
        assert_eq!(drive.set(a, 10, &name_bytes("a2", false)), 0, "链接 {link}");
        assert_eq!(drive.set(a, 10, &name_bytes("b", false)), 0, "链接 {link}");
        assert_eq!(drive.names(), ["b", "c"], "链接 {link}");
        assert_eq!(drive.set(a, 11, &name_bytes("e", false)), 0, "链接 {link}");
        assert_eq!(drive.set(c, 10, &name_bytes("c2", false)), 0, "链接 {link}");
        assert_eq!((drive.name_of(a), drive.name_of(b), drive.name_of(c)), (r"\b".into(), r"\b".into(), r"\c2".into()));
        assert_eq!(drive.delete(a), 0, "链接 {link}");
        drive.close(a);
        drive.close(b);
        assert_eq!(drive.names(), ["c2", "e"], "链接 {link}");
        assert_eq!((drive.name_of(c), drive.delete(c)), (r"\c2".into(), 0), "链接 {link}");
        drive.close(c);
        assert_eq!((drive.names(), drive.is("e")), (vec!["e".to_string()], old.into()), "链接 {link}");
    }
}

/// 开的时候有两个名字，别的在外面删了，剩下的就是经它开的：再改名、只改大小写都跟着（真 Windows Server 2025）
#[test]
fn the_last_name_left_is_followed() {
    for to in ["z", "S"] {
        let drive = Drive::with("left", "s", &["k"]);
        let handle = drive.open("s", DELETE, ITSELF).unwrap();
        drive.rm("k");
        drive.mv("s", to);
        assert_eq!((drive.name_of(handle), drive.links(handle)), (format!(r"\{to}"), (1, false)));
        assert_eq!(drive.set(handle, 10, &name_bytes("n", false)), 0, "{to}");
        assert_eq!(drive.names(), ["n"], "{to}");
        assert_eq!(drive.delete(handle), 0, "{to}");
        drive.close(handle);
        assert_eq!(drive.names(), Vec::<String>::new(), "{to}");
    }
}

/// 在外面改了名，原来的地方又放上同一个文件的另一个名字：跟着改了名的那个，后来放上的不碰。只有一个名字时开的、开的时候就有两个的都是
/// （真 Windows Server 2025）
#[test]
fn another_name_put_in_its_place_is_not_it() {
    for more in [&["k"][..], &[]] {
        for what in ["删", "改名"] {
            let drive = Drive::with("place", "s", more);
            let handle = drive.open("s", DELETE, ITSELF).unwrap();
            drive.mv("s", "z");
            drive.also("z", "s");
            assert_eq!(drive.name_of(handle), r"\z", "{more:?} {what}");
            if what == "删" {
                assert_eq!(drive.delete(handle), 0, "{more:?}");
            } else {
                assert_eq!(drive.set(handle, 10, &name_bytes("n", false)), 0, "{more:?}");
                assert_eq!(drive.is("n"), "=old", "{more:?}");
            }
            drive.close(handle);
            assert_eq!((drive.is("z"), drive.is("s")), ("没有".into(), "=old".into()), "{more:?} {what}");
            assert_eq!(drive.is("k"), if more.is_empty() { "没有" } else { "=old" }, "{more:?} {what}");
        }
    }
}

/// 只有一个名字时开的 s，外面加了 k、删了 s（k 又改叫 s 也一样）：剩下的那个不是它，删、改名都不成，k 留着（真 Windows Server 2025）
#[test]
fn the_name_left_behind_is_not_it() {
    for back in [false, true] {
        for on_close in [false, true] {
            let drive = Drive::with("behind", "s", &[]);
            let handle = drive.open("s", DELETE, ITSELF | if on_close { ON_CLOSE } else { 0 }).unwrap();
            drive.also("s", "k");
            drive.rm("s");
            if back {
                drive.mv("k", "s");
            }
            let left = if back { "s" } else { "k" };
            assert_eq!(drive.delete(handle), DELETED, "{left}");
            assert_eq!(drive.set(handle, 10, &name_bytes("n", false)), DENIED, "{left}");
            drive.close(handle);
            assert_eq!((drive.names(), drive.is(left)), (vec![left.to_string()], "=old".into()));
        }
    }
}

/// 经 s 开着，s 在外面删了，再经剩下的 k 开（不要 DELETE 的也是）：是 k，不是 s。k 设了删除，经 k 开的都看得到，最后一个关了 k 才没；
/// 经 s 开的不碍事（真 Windows Server 2025）
#[test]
fn opening_the_name_left_is_another_name() {
    for access in [DELETE, WRITE_ATTRIBUTES] {
        let drive = Drive::with("remain", "s", &["k"]);
        let s = drive.open("s", DELETE, ITSELF).unwrap();
        drive.rm("s");
        let plain = drive.open("k", access, ITSELF).unwrap();
        assert_eq!((drive.name_of(plain), drive.links(plain)), (r"\k".into(), (1, false)));
        let k = drive.open("k", DELETE, ITSELF).unwrap();
        assert_eq!(drive.delete(k), 0);
        assert_eq!((drive.links(plain), drive.links(k)), ((0, true), (0, true)));
        drive.close(k);
        assert_eq!(drive.is("k"), "=old");
        assert_eq!(drive.open("k", READ, ITSELF), Err(PENDING));
        drive.close(plain);
        assert_eq!(drive.is("k"), "没有", "经 s 开的还开着，不碍事");
        drive.close(s);
    }
}

/// 只有 s 一个名字时开着它（没要 DELETE，不记名字），外面加了 k：经 k 开的是另一个名字，设了删除、关了 k 就没，不等 s 的，
/// s 还在（删除挂在名字上：真 Windows 的 /dispose2_link_a、_b）
#[test]
fn an_open_without_delete_does_not_hold_a_name_added_later() {
    let drive = Drive::with("later", "s", &[]);
    let s = drive.open("s", READ, ITSELF).unwrap();
    drive.also("s", "k");
    let k = drive.open("k", DELETE, ITSELF).unwrap();
    assert_eq!(drive.delete(k), 0);
    assert!(drive.open("s", READ, ITSELF).map(|again| drive.close(again)).is_ok());
    assert_eq!(drive.open("k", READ, ITSELF), Err(PENDING));
    drive.close(k);
    assert_eq!(drive.names(), ["s"]);
    drive.close(s);
    assert_eq!(drive.is("s"), "=old");
}

/// 给文件加硬链接、把名字改成它自己，不惊动别的打开：几个名字的符号链接，别的打开照样认得出自己的名字，删得掉
#[test]
fn linking_and_renaming_to_itself_disturb_nobody() {
    let drive = Drive::with("undisturbed", "s", &[]);
    drive.rm("s");
    symlink("nowhere", drive.root.join("s")).unwrap();
    drive.also("s", "k");
    let s = drive.open("s", DELETE, ITSELF).unwrap();
    let k = drive.open("k", DELETE, ITSELF).unwrap();
    // 开了一会儿的，不是刚打开就动手
    std::thread::sleep(std::time::Duration::from_millis(1));
    assert_eq!(drive.set(k, 10, &name_bytes("k", false)), 0);
    assert_eq!(drive.set(k, 11, &name_bytes("z", false)), 0);
    assert_eq!((drive.delete(s), drive.name_of(k)), (0, r"\k".into()));
    drive.close(s);
    drive.close(k);
    assert_eq!(drive.names(), ["k", "z"]);
}

/// 没要 DELETE 的打开不记名字，问它叫什么照样要答得出：外面给文件加了个名字、把原来那个删了，还有名字就答还有的那个
/// （真 Windows Server 2025 上问名字没有不成的，这时答一个内部的名字）
#[test]
fn a_name_is_answered_while_any_is_left() {
    let drive = Drive::with("answered", "s", &[]);
    let s = drive.open("s", READ, ITSELF).unwrap();
    drive.also("s", "k");
    drive.rm("s");
    assert_eq!((drive.name_of(s), drive.links(s)), (r"\k".into(), (1, false)));
    drive.close(s);
    assert_eq!(drive.is("k"), "=old");
}

/// 带 DELETE 打开的当口，Mac 上别的程序把名字改走、把文件的另一个名字删了：开成了的都认得出自己的名字，删得掉；改走在先的开不成。
/// 真 Windows Server 2025 上改名 4000 回、删另一个名字 2000 回，开成了的没有一回删不掉、改不了
#[test]
fn opening_while_the_names_change() {
    for (what, rounds) in [("改走", 1500u64), ("删另一个", 1000)] {
        let drive = Drive::with("meanwhile", "s", &[]);
        let _ = std::fs::remove_file(drive.root.join("s"));
        let mut both = 0;
        for turn in 0..rounds {
            put(&drive, "s", "old");
            if what != "改走" {
                drive.also("s", "k");
            }
            let opened = std::thread::scope(|scope| {
                scope.spawn(|| {
                    let until = std::time::Instant::now() + std::time::Duration::from_nanos(turn * 137 % 60_000);
                    while std::time::Instant::now() < until {}
                    if what == "改走" {
                        drive.mv("s", "z");
                    } else {
                        drive.rm("k");
                    }
                });
                drive.open("s", DELETE, ITSELF)
            });
            match opened {
                Ok(s) => {
                    both += 1;
                    assert_eq!(drive.delete(s), 0, "{what} 第 {turn} 回");
                    drive.close(s);
                }
                Err(error) => {
                    assert_eq!((what, error), ("改走", NOT_FOUND), "第 {turn} 回");
                    drive.rm("z");
                }
            }
            assert_eq!(drive.names(), [""; 0], "{what} 第 {turn} 回");
        }
        assert!(both > rounds / 20, "{what} 只开成 {both} 回");
    }
}

/// 没有固定文件号的盘（FAT32、exFAT）：建一个 40 MB 的映像，挂在临时文件夹里，跑完卸掉
struct Volume {
    folder: PathBuf,
}

impl Volume {
    fn new(kind: &str) -> Volume {
        let folder =
            std::env::temp_dir().join(format!("keainie-volume-{}-{}", kind.replace(' ', "-"), std::process::id()));
        std::fs::create_dir_all(folder.join("mnt")).unwrap();
        let volume = Volume { folder };
        let image = volume.folder.join("image.dmg");
        volume.hdiutil(&["create", "-quiet", "-size", "40m", "-fs", kind, "-volname", "KN", image.to_str().unwrap()]);
        let mount = volume.mount();
        volume.hdiutil(&[
            "attach",
            "-quiet",
            "-nobrowse",
            "-mountpoint",
            mount.to_str().unwrap(),
            image.to_str().unwrap(),
        ]);
        volume
    }
    fn mount(&self) -> PathBuf {
        self.folder.join("mnt")
    }
    fn hdiutil(&self, arguments: &[&str]) {
        let done = std::process::Command::new("/usr/bin/hdiutil").args(arguments).status().unwrap();
        assert!(done.success(), "hdiutil {arguments:?}");
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        let mount = self.mount();
        let detach = ["detach", "-quiet", "-force", mount.to_str().unwrap()];
        let done = std::process::Command::new("/usr/bin/hdiutil").args(detach).status();
        // 没卸掉就别删：文件夹里还是那个盘
        if done.is_ok_and(|done| done.success()) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

/// FAT32、exFAT 上文件号跟着内容放在哪走，清空了、写头一个字节都会变，空出来的马上给别的文件：删的、改名的还是经它开的那个，
/// 开着没有、共享方式、正在删都认得出来是不是同一个。改名到还没有的名字也改得成（这种盘不会 RENAME_EXCL），已经有了的照样拦。
/// 要建映像、挂上，平常不跑：`cargo test -p base-host --test symlinks -- --ignored`
#[test]
#[ignore = "要建两个小映像、挂上，手动跑"]
fn on_a_disk_without_lasting_file_numbers() {
    for kind in ["MS-DOS FAT32", "ExFAT"] {
        let volume = Volume::new(kind);
        let drive = Drive::on(volume.mount().join("t"));
        numbers_given_to_another(&drive, kind);
        moved_and_taken(&drive, kind);
        renamed_there(&drive, kind);
        a_folder_with_a_used_number(&drive, kind);
        new_names_are_never_empty(&drive, kind);
    }
}

/// 开着的文件夹给外面改名、删了，原来的号给了新建的文件夹（FAT32 上每次都这样）：新的不是它，不能搬走、删掉
/// （真 Windows Server 2025：改名答 C0000022，设删除答 C0000123，新的都在）
fn a_folder_with_a_used_number(drive: &Drive, kind: &str) {
    let number = |name: &str| drive.root.join(name).metadata().unwrap().ino();
    for renames in [true, false] {
        std::fs::create_dir(drive.root.join("s")).unwrap();
        let was = number("s");
        let s = drive.open("s", DELETE | 0x80, FOLDER).unwrap();
        drive.mv("s", "t");
        std::fs::remove_dir(drive.root.join("t")).unwrap();
        std::fs::create_dir(drive.root.join("t")).unwrap();
        assert!(kind == "ExFAT" || number("t") == was, "{kind}：没撞上同一个号");
        if renames {
            put(drive, "t/new", "NEW");
            assert_eq!(drive.set(s, 10, &name_bytes("q", false)), DENIED, "{kind}");
        } else {
            assert_eq!(drive.delete(s), DELETED, "{kind}");
        }
        drive.close(s);
        assert_eq!(drive.names(), ["E", "t"], "{kind}");
        std::fs::remove_dir_all(drive.root.join("t")).unwrap();
    }
}

/// 改成还没有的名字，这种盘不会一步做完，要先占住：等着它出现就读的，读到的都是改过来的那份（真 Windows Server 2025 上 400 回没有一回空的）；
/// 占住以后没改成的（原来那个刚给外面删了），占着的收掉
fn new_names_are_never_empty(drive: &Drive, kind: &str) {
    let z = drive.root.join("z");
    for turn in 0..60u64 {
        put(drive, "s", "whole");
        std::thread::scope(|scope| {
            let reader = scope.spawn(|| loop {
                if let Ok(text) = std::fs::read_to_string(&z) {
                    break text;
                }
            });
            assert_eq!(drive.rename("s", "z", ITSELF, false), 0, "{kind} 第 {turn} 回");
            assert_eq!(reader.join().unwrap(), "whole", "{kind} 第 {turn} 回");
        });
        assert_eq!((drive.names(), drive.is("z")), (vec!["E".into(), "z".into()], "=whole".into()), "{kind}");
        drive.rm("z");
    }
    for turn in 0..60u64 {
        put(drive, "s", "whole");
        let s = drive.open("s", DELETE, 0).unwrap();
        let done = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(std::time::Duration::from_micros(turn * 50));
                let _ = std::fs::remove_file(drive.root.join("s"));
            });
            drive.set(s, 10, &name_bytes("z", false))
        });
        drive.close(s);
        let left: &[&str] = if done == 0 { &["E", "z"] } else { &["E"] };
        assert_eq!(drive.names(), left, "{kind} 第 {turn} 回答 {done:08x}");
        if done == 0 {
            assert_eq!(drive.is("z"), "=whole", "{kind} 第 {turn} 回");
            drive.rm("z");
        }
    }
}

fn put(drive: &Drive, name: &str, text: &str) {
    std::fs::write(drive.root.join(name), text).unwrap();
}

/// x 清空了、号给了 y：各是各的
fn numbers_given_to_another(drive: &Drive, kind: &str) {
    let number = |name: &str| drive.root.join(name).symlink_metadata().unwrap().ino();
    put(drive, "y", "");
    put(drive, "x", "XXXX");
    let was = number("x");
    let (x, _) = drive.create("x", READ_WRITE, 5, 0).unwrap();
    // 分到同一处要试几次：exFAT 一格一格往后分，转一圈才回来
    let hit = (0..20_000).any(|_| {
        put(drive, "y", "YYYY");
        number("y") == was || {
            put(drive, "y", "");
            false
        }
    });
    assert!(hit, "{kind}：没撞上同一个号");
    drive.write(x, "more");
    let y = drive.open("y", DELETE | 0x80, 0).unwrap();
    assert_eq!((drive.name_of(x), drive.name_of(y)), (r"\x".into(), r"\y".into()), "{kind}");
    assert_eq!(drive.delete(y), 0, "{kind}");
    assert_eq!((drive.links(x), drive.links(y)), ((1, false), (0, true)), "{kind}");
    drive.close(y);
    assert_eq!((drive.is("x"), drive.is("y")), ("=more".into(), "没有".into()), "{kind}");
    drive.close(x);
    assert_eq!(drive.names(), ["x"], "{kind}");
    drive.rm("x");
}

/// 开着的时候号变了、在外面改了名、删了又放上新的
fn moved_and_taken(drive: &Drive, kind: &str) {
    // 建的时候是空的，写了东西号就换了：再开还是它
    let (made, _) = drive.create("a", READ_WRITE | DELETE, NEW, 0).unwrap();
    drive.write(made, "old");
    let again = drive.open("A", DELETE | 0x80, 0).unwrap();
    assert_eq!(drive.delete(again), 0, "{kind}");
    assert_eq!((drive.links(made), drive.open("a", READ, 0)), ((0, true), Err(PENDING)), "{kind}");
    assert_eq!(drive.set(made, 13, &[0]), 0, "{kind}");
    drive.close(again);
    // 换了条路径也认得
    for to in ["b", "B"] {
        let from = drive.names().pop().unwrap();
        drive.mv(&from, to);
        let again = drive.open(to, DELETE | 0x80, 0).unwrap();
        assert_eq!((drive.name_of(made), drive.name_of(again)), (format!(r"\{to}"), format!(r"\{to}")), "{kind}");
        assert_eq!((drive.delete(again), drive.links(made).1), (0, true), "{kind}");
        assert_eq!(drive.set(made, 13, &[0]), 0, "{kind}");
        drive.close(again);
    }
    // 开着的盖不掉
    put(drive, "c", "c");
    assert_eq!(drive.rename("c", "b", 0, true), DENIED, "{kind}");
    assert_eq!(drive.delete(made), 0, "{kind}");
    drive.close(made);
    assert_eq!(drive.names(), ["c"], "{kind}");
    // 删了又放上新的：不是它。这种盘上删了的文件链接数还是 1
    let c = drive.open("c", DELETE | 0x80, ON_CLOSE).unwrap();
    drive.rm("c");
    put(drive, "c", "new");
    assert_eq!((drive.links(c), drive.delete(c)), ((0, true), DELETED), "{kind}");
    assert_eq!(drive.set(c, 10, &name_bytes("n", false)), DENIED, "{kind}");
    let new = drive.open("c", DELETE | 0x80, 0).unwrap();
    assert_eq!(drive.links(new), (1, false), "{kind}");
    drive.close(c);
    drive.close(new);
    assert_eq!((drive.names(), drive.is("c")), (vec!["c".to_string()], "=new".into()), "{kind}");
    drive.rm("c");
}

/// 改名：文件、文件夹，改成还没有的、已经有了的、只改大小写
fn renamed_there(drive: &Drive, kind: &str) {
    put(drive, "a", "old");
    put(drive, "b", "other");
    std::fs::create_dir(drive.root.join("d")).unwrap();
    put(drive, "d/in", "in");
    let all = [("a", "n"), ("n", "N"), ("N", "n2"), ("n2", "N"), ("d", "e"), ("e", "E"), ("E", "e2"), ("e2", "E")];
    for (i, (from, to)) in all.into_iter().enumerate() {
        assert_eq!(drive.rename(from, to, 0, i % 3 == 0), 0, "{kind} {from} 改成 {to}");
        assert!(drive.names().iter().any(|name| name == to), "{kind} {to}");
    }
    assert_eq!(drive.names(), ["E", "N", "b"], "{kind}");
    assert_eq!((drive.is("N"), drive.is("E/in")), ("=old".into(), "=in".into()), "{kind}");
    assert_eq!((drive.rename("N", "b", 0, false), drive.rename("N", "E", 0, true)), (EXISTS, DENIED), "{kind}");
    assert_eq!((drive.rename("E", "b", 0, false), drive.is("b")), (EXISTS, "=other".into()), "{kind}");
    // 挪进别的文件夹、挪进自己里面
    assert_eq!(drive.rename("N", r"E\N", 0, false), 0, "{kind}");
    assert_ne!(drive.rename("E", r"E\x", 0, false), 0, "{kind}");
    assert_eq!(
        (drive.names(), drive.is("E/N"), drive.is("E/x")),
        (vec!["E".into(), "b".into()], "=old".into(), "没有".into())
    );
    assert_eq!(drive.rename("b", r"E\N", 0, true), 0, "{kind}");
    assert_eq!(drive.is("E/N"), "=other", "{kind}");
}

/// fclasses.c 的 set_10、11、65、72 给足结构但名字长度为零。四种操作都不能碰源和旁边的文件。
#[test]
fn files_edges_empty_target_keeps_both_names() {
    let drive = Drive::new("no-target");
    let file = drive.open("f.txt", READ_WRITE | DELETE, THERE).unwrap();
    for class in [10, 11, 65, 72] {
        let mut io = [0x5555u64; 2];
        let input = [0u64; 3];
        let status =
            drive.call("NtSetInformationFile", &[file, io.as_mut_ptr() as u64, input.as_ptr() as u64, 24, class]);
        assert_eq!((drive.is("f.txt"), drive.is("g.txt")), ("=target".into(), "=second!".into()));
        assert_eq!(std::fs::metadata(drive.root.join("f.txt")).unwrap().nlink(), 1);
        assert_eq!((status, io), (0xc000_000d, [0x5555; 2]), "第 {class} 类");
    }
    drive.close(file);
}

/// CreateFileW 文档的 CREATE_ALWAYS 加 FILE_ATTRIBUTE_NORMAL：已有的隐藏、系统文件不能清空。
#[test]
fn files_edges_normal_overwrite_preserves_hidden_and_system() {
    for attr in [2u32, 4, 6] {
        let drive = Drive::new("hidden-overwrite");
        let mut basic = [0u8; 40];
        basic[32..36].copy_from_slice(&attr.to_le_bytes());
        assert_eq!(drive.change("f.txt", WRITE_ATTRIBUTES, THERE, 4, &basic), 0);
        for name in ["f.txt", "lf"] {
            let result = drive.create(name, READ_WRITE, 5, NOT_FOLDER);
            assert_eq!(drive.is("f.txt"), "=target");
            assert_eq!(drive.is("lf"), "->f.txt");
            assert_eq!(drive.is("g.txt"), "=second!");
            assert_eq!(drive.attributes("f.txt"), Ok(attr));
            assert_eq!(result, Err(DENIED));
        }
        drive.close(drive.create("f.txt", READ_WRITE, 1, NOT_FOLDER).unwrap().0);
        assert_eq!(drive.is("f.txt"), "=target");
        drive.close(drive.create("g.txt", READ_WRITE, 5, NOT_FOLDER).unwrap().0);
        assert_eq!(drive.is("g.txt"), "=");
    }
}

/// 文档「CreateFileW」「Symbolic Link Effects on File Systems Functions」：
/// 带 FILE_FLAG_OPEN_REPARSE_POINT 覆盖的是链接自己，CREATE_ALWAYS 加 NORMAL 要看它自己的隐藏、系统位。
#[test]
fn files_edges_normal_overwrite_preserves_protected_links() -> std::io::Result<()> {
    let drive = Drive::new("protected-links");
    for (link, to) in [("lf", "f.txt"), ("lb", "nowhere.txt")] {
        let path = drive.root.join(link);
        let original = path.symlink_metadata()?.ino();
        for attr in [4u8, 2, 6] {
            let mut basic = [0u8; 40];
            basic[32] = attr;
            assert_eq!(drive.change(link, WRITE_ATTRIBUTES, ITSELF, 4, &basic), 0);
            let expected = Ok(0x400 | u32::from(attr));
            assert_eq!(drive.attributes(link), expected);
            let result = drive.create(link, READ_WRITE, 5, ITSELF | NOT_FOLDER);
            if let Ok((handle, _)) = result {
                drive.close(handle);
            }
            assert_eq!(drive.is(link), format!("->{to}"), "{link} 属性 {attr}，覆盖答 {result:?}");
            assert_eq!(path.symlink_metadata()?.ino(), original);
            assert_eq!(drive.attributes(link), expected);
            assert_eq!(result, Err(DENIED));
            assert_eq!(drive.is("f.txt"), "=target");
            assert_eq!(drive.is("nowhere.txt"), "没有");
        }
    }
    Ok(())
}

/// ADR 0251、0255：链接自身的系统位也在记录里。记录读坏时，从第二个名字覆盖也要留下两个名字。
#[test]
fn files_edges_normal_overwrite_keeps_a_link_with_a_short_record() -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    let drive = Drive::new("short-link-record");
    assert_eq!(drive.hard_link("lf", "alias", ITSELF, false), 0);
    let link = std::fs::File::options().read(true).custom_flags(libc::O_SYMLINK).open(drive.root.join("lf"))?;
    let original = link.metadata()?.ino();
    let key = c"io.github.lexzeon.keainie.ntbasic";
    let short = [1u8; 71];
    // 安全：open(2) 的 O_SYMLINK 打开的是临时盘上的链接本身。名字以零结尾，长度取自切片。
    let rc = unsafe { libc::fsetxattr(link.as_raw_fd(), key.as_ptr(), short.as_ptr().cast(), short.len(), 0, 0) };
    assert_eq!(rc, 0);
    drop(link);
    assert_eq!(drive.create("alias", READ_WRITE, 5, ITSELF | NOT_FOLDER), Err(DENIED));
    for name in ["lf", "alias"] {
        assert_eq!(drive.is(name), "->f.txt");
        assert_eq!(drive.root.join(name).symlink_metadata()?.ino(), original);
    }
    assert_eq!(drive.is("f.txt"), "=target");
    Ok(())
}

/// CreateFileW 的 FILE_FLAG_OPEN_REPARSE_POINT。只有另一端有系统位时照常覆盖，不能把两份属性合在一起检查。
#[test]
fn files_edges_normal_overwrite_checks_only_the_opened_end() {
    let drive = Drive::new("overwrite-end");
    let mut basic = [0u8; 40];
    basic[32] = 4;
    assert_eq!(drive.change("lf", WRITE_ATTRIBUTES, ITSELF, 4, &basic), 0);
    assert_eq!(drive.create("lf", READ_WRITE, 5, NOT_FOLDER).map(|(h, _)| drive.close(h)), Ok(()));
    assert_eq!(drive.is("lf"), "->f.txt");
    assert_eq!(drive.attributes("lf"), Ok(0x404));
    assert_eq!(drive.is("f.txt"), "=");

    assert_eq!(drive.change("g.txt", WRITE_ATTRIBUTES, THERE, 4, &basic), 0);
    assert!(symlink("g.txt", drive.root.join("lg")).is_ok());
    assert_eq!(drive.create("lg", READ_WRITE, 5, ITSELF | NOT_FOLDER).map(|(h, _)| drive.close(h)), Ok(()));
    assert_eq!(drive.is("lg"), "=");
    assert_eq!(drive.is("g.txt"), "=second!");
    assert_eq!(drive.attributes("g.txt"), Ok(4));
}

/// CreateFileW 的普通覆盖不能清空系统文件。ADR 0251 的系统位记在 Mac 扩展属性里，
/// 模拟拷回来的记录不完整或版本不同。即使先查过属性，也不能把读不懂当成没有。
#[test]
fn files_edges_normal_overwrite_needs_readable_attributes() -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let drive = Drive::new("overwrite-record");
    let path = drive.root.join("f.txt");
    std::fs::hard_link(&path, drive.root.join("copy"))?;
    let mut basic = [0u8; 40];
    basic[32] = 4;
    assert_eq!(drive.change("f.txt", WRITE_ATTRIBUTES, THERE, 4, &basic), 0);
    let file = std::fs::File::open(&path)?;
    let fd = file.as_raw_fd();
    let key = c"io.github.lexzeon.keainie.ntbasic";
    let get = || {
        let mut bytes = [0u8; 73];
        // 安全：只读本题打开的文件，名字以零结尾，缓冲区在调用期间有效。
        let size = unsafe { libc::fgetxattr(fd, key.as_ptr(), bytes.as_mut_ptr().cast(), bytes.len(), 0, 0) };
        (bytes, size)
    };
    let (record, size) = get();
    assert_eq!(size, 72);
    let set = |bytes: &[u8]| {
        // 安全：同上，写入长度取自切片。
        assert_eq!(unsafe { libc::fsetxattr(fd, key.as_ptr(), bytes.as_ptr().cast(), bytes.len(), 0, 0) }, 0);
    };
    let mut newer = record;
    newer[0] = 2;
    for bytes in [&record[..71], &record[..], &newer[..72]] {
        set(bytes);
        let read = drive.open("copy", READ, THERE).map_err(|s| std::io::Error::other(format!("打开读 {s:08x}")))?;
        drive.close(read);
        assert!(drive.attributes("copy").is_ok());
        for name in ["copy", "lf", "f.txt"] {
            let result = drive.create(name, READ_WRITE, 5, NOT_FOLDER);
            assert_eq!(drive.is("f.txt"), "=target", "{name}，记录长 {}，覆盖答 {result:?}", bytes.len());
            assert_eq!(result, Err(DENIED));
            assert_eq!(drive.is("copy"), "=target");
            assert_eq!(drive.is("lf"), "->f.txt");
            assert_eq!(drive.is("g.txt"), "=second!");
        }
        let (after, size) = get();
        assert_eq!(size, bytes.len() as isize);
        assert_eq!(&after[..bytes.len()], bytes);
    }
    set(&record[..72]);
    assert_eq!(drive.attributes("copy"), Ok(4));
    assert_eq!(drive.create("copy", READ_WRITE, 5, NOT_FOLDER), Err(DENIED));
    assert_eq!(drive.is("f.txt"), "=target");
    Ok(())
}

/// 文档「File Streams」、ADR 0402：冒号后面是流，建在文件自己身上。同名的 Mac 文件不当成流读写、删掉或换掉。
#[test]
fn files_edges_streams_are_not_mac_siblings() {
    let drive = Drive::new("stream-names");
    let other = "f.txt:notes";
    std::fs::write(drive.root.join(other), "neighbour").unwrap();
    assert!(drive.open(other, READ, THERE).is_err());
    let (stream, information) = drive.create(other, READ_WRITE, 5, NOT_FOLDER).unwrap();
    // FILE_CREATED
    assert_eq!((information, drive.is(other).as_str()), (2, "=neighbour"));
    drive.close(stream);
    drive.close(drive.open(other, READ, THERE).unwrap());
    assert_ne!(drive.rename("g.txt", other, ITSELF, true), 0);
    assert_ne!(drive.hard_link("g.txt", other, ITSELF, true), 0);
    for class in [10, 11, 65, 72] {
        let mut target = vec![0u8; 20];
        target[0] = 1;
        target[16..20].copy_from_slice(&(2 * other.len() as u32).to_le_bytes());
        target.extend(other.encode_utf16().flat_map(u16::to_le_bytes));
        assert_ne!(drive.change("g.txt", DELETE, ITSELF, class, &target), 0);
    }
    assert_eq!(drive.change(other, DELETE, ITSELF, 13, &[1]), 0);
    assert!(drive.open(other, READ, THERE).is_err());
    assert_eq!(drive.is(other), "=neighbour");
    assert_eq!(drive.is("f.txt"), "=target");
    assert_eq!(drive.is("g.txt"), "=second!");
}

/// ADR 0367：访达里能起带「/」的名字，在 Mac 接口里是冒号。列给程序的名字要能照着打开、改名、删掉，
/// 不然连装着它的文件夹也删不掉。列出来的、句柄答的、按名字找的是同一个写法。
#[test]
fn names_with_a_colon_can_be_used_as_listed() {
    let drive = Drive::new("colon-names");
    let at = |name: &str| drive.root.join("q").join(name);
    std::fs::create_dir_all(at("5:6")).unwrap();
    for (name, text) in [("3:4.txt", "first"), ("5:6/a:b:c", "inner"), ("é:1", "wide"), ("plain", "p")] {
        std::fs::write(at(name), text).unwrap();
    }
    let listed = |folder: &str| {
        let handle = drive.open(folder, READ, FOLDER).unwrap();
        let all = drive.list(handle);
        drive.close(handle);
        all.into_iter().map(|one| one.0).filter(|name| name != "." && name != "..").collect::<Vec<_>>()
    };
    let mut refused = Vec::new();
    let mut todo = vec!["q".to_owned()];
    let mut all = Vec::new();
    while let Some(folder) = todo.pop() {
        for name in listed(&folder) {
            let path = format!(r"{folder}\{name}");
            let folder = drive.attributes(&path).map(|bits| bits & 0x10 != 0);
            match drive.open(&path, READ, THERE) {
                Ok(handle) => {
                    assert_eq!(drive.name_of(handle), format!(r"\{path}"));
                    drive.close(handle);
                }
                Err(status) => refused.push(format!("打开 {path:?} 答 {status:08X}")),
            }
            if folder == Ok(true) {
                todo.push(path.clone());
            }
            all.push(path);
        }
    }
    // 改名：只给一段的、写全的都行，Mac 上还是冒号
    if let Some(name) = all.iter().find(|name| name.ends_with("4.txt")).cloned() {
        let to = name.replace("4.txt", "5.txt");
        let last = to.rsplit('\\').next().unwrap();
        let mut target = vec![0u8; 20];
        target[16..20].copy_from_slice(&(2 * last.encode_utf16().count() as u32).to_le_bytes());
        target.extend(last.encode_utf16().flat_map(u16::to_le_bytes));
        for (from, to, status) in [
            (&name, &to, drive.change(&name, DELETE, ITSELF, 10, &target)),
            (&to, &name, drive.rename(&to, &name, ITSELF, false)),
        ] {
            if status != 0 {
                refused.push(format!("{from:?} 改成 {to:?} 答 {status:08X}"));
            }
        }
        assert_eq!(drive.is("q/3:4.txt"), "=first");
    }
    for path in all.iter().rev().map(String::as_str).chain(["q"]) {
        let status = drive.change(path, DELETE, ITSELF, 13, &[1]);
        if status != 0 {
            refused.push(format!("删 {path:?} 答 {status:08X}"));
        }
    }
    assert_eq!((refused, drive.is("q").as_str()), (Vec::new(), "没有"));
}

/// 文档「File Streams」：::$DATA 就是文件自己（ads.c 的 default_write），不能被旁边恰好叫这个名字的文件截走。
#[test]
fn files_edges_default_stream_uses_the_original() {
    let drive = Drive::new("stream-open");
    let stream = "f.txt::$DATA";
    std::fs::write(drive.root.join(stream), "neighbour").unwrap();
    let original = drive.open("f.txt", READ, THERE).unwrap();
    let id = drive.query(original, 6, 8);
    for handle in [drive.open(stream, READ, THERE).unwrap(), drive.create(stream, READ, 1, NOT_FOLDER).unwrap().0] {
        assert_eq!(drive.query(handle, 6, 8), id);
        drive.close(handle);
    }
    drive.close(original);
    assert!(drive.open("..::$DATA", READ, THERE).is_err());
    assert!(drive.open("d::$DATA", READ, THERE).is_err());
    assert_eq!(drive.is("f.txt"), "=target");
    drive.close(drive.create(stream, READ_WRITE, 5, NOT_FOLDER).unwrap().0);
    assert_eq!(drive.is(stream), "=neighbour");
    assert_eq!(drive.is("f.txt"), "=");
}

/// q_share.h 的 NtOpenFile/share_dir_*，Server 2022、2025 两种位数相同。
/// 第二次既查自己要的权限，也查自己允许共享的权限。第一次关了以后再试都能开。
#[test]
fn folder_sharing_matches_windows() -> Result<(), u32> {
    use base_nt::file::{DELETE as REMOVE, FILE_LIST_DIRECTORY as LIST};
    const ADD: u32 = 2; // FILE_ADD_FILE
    const BUSY: u32 = 0xc000_0043;
    let drive = Drive::new("share-dir");
    let open = |access, share| drive.open_shared("d2", access | SYNCHRONIZE, FOLDER, share);
    let mut differences = Vec::new();
    for (a, first, b, second, expected) in [
        (LIST, 0, LIST, 7, BUSY),
        (LIST, 1, LIST, 7, 0),
        (LIST, 7, LIST, 0, BUSY),
        (LIST, 7, LIST, 7, 0),
        (LIST, 1, ADD, 7, BUSY),
        (LIST, 7, ADD, 7, 0),
        (ADD, 7, LIST, 1, BUSY),
        (ADD, 7, LIST, 7, 0),
        (LIST, 3, REMOVE, 7, BUSY),
        (LIST, 7, REMOVE, 7, 0),
        (LIST, 0, 0, 0, 0),
        (0, 0, LIST, 0, 0),
    ] {
        let held = open(a, first)?;
        let status = open(b, second).map(|h| drive.close(h)).err().unwrap_or(0);
        drive.close(held);
        drive.close(open(b, second)?);
        if status != expected {
            differences.push((a, first, b, second, status, expected));
        }
    }
    assert!(differences.is_empty(), "两次权限和共享、实答、真机：{differences:x?}");
    Ok(())
}

/// NtCreateFile 的 ShareAccess、share_dir_list_none。新建的目录也要记，第二次开不用指定类型。
#[test]
fn folder_sharing_starts_at_creation() -> Result<(), u32> {
    let drive = Drive::new("share-new");
    let (held, _) = drive.create("new", SYNCHRONIZE | 1, NEW, FOLDER)?;
    let again = || drive.open_shared("NEW", SYNCHRONIZE | 1, THERE, 0);
    assert_eq!(again(), Err(0xc000_0043));
    drive.close(held);
    drive.close(again()?);
    Ok(())
}

/// two-files/posix.c 的 folder_open3 和 q_share.h 的 share_kept_by_duplicate。
/// 经链接打开目录，不许删除的副本还在时，关时删不能拿到句柄，也不该留下删除记号。
#[test]
fn folder_sharing_lasts_until_the_last_handle_closes() -> Result<(), u32> {
    let drive = Drive::new("share-copy");
    let held = drive.open_shared("le", SYNCHRONIZE | 1, FOLDER, 3)?;
    let mut copy = 0u64;
    let args = [u64::MAX, held, u64::MAX, &raw mut copy as u64, 0, 0, 2];
    assert_eq!(drive.call("NtDuplicateObject", &args), 0);
    drive.close(held);
    assert_eq!(drive.open("d2", DELETE, FOLDER | ON_CLOSE), Err(0xc000_0043));
    let (child, _) = drive.create(r"d2\new", READ_WRITE | DELETE, NEW, NOT_FOLDER | ON_CLOSE)?;
    drive.close(child);
    drive.close(copy);
    drive.close(drive.open("d2", DELETE, FOLDER | ON_CLOSE)?);
    assert!(!drive.root.join("d2").exists());
    Ok(())
}

/// 文档「Maximum Path Length Limitation」、q_share.h 的 share_read_then_overwrite 和
/// q_fileinfo.h 的 rename_case_only：NT 路径超过 260 个字符也要先查共享，只改大小写时保留内容。
#[test]
fn files_edges_deep_path_keeps_sharing_and_case() {
    let drive = Drive::new("long-path");
    let (a, b) = ("a".repeat(150), "b".repeat(150));
    let folder = drive.root.join(&a).join(&b);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("doc"), "original").unwrap();
    std::fs::write(folder.join("other"), "other").unwrap();
    let path = format!(r"{a}\{b}\doc");
    let upper = format!(r"{a}\{b}\DOC");
    let held = drive.open_shared(&path, READ, THERE, 1).unwrap();
    assert_eq!(drive.create(&upper, READ_WRITE, 4, NOT_FOLDER), Err(0xc000_0043));
    assert_eq!(std::fs::read(folder.join("doc")).unwrap(), b"original");
    drive.close(held);
    assert_eq!(drive.rename(&path, &upper, ITSELF, false), 0);
    assert!(std::fs::read_dir(&folder).unwrap().flatten().any(|e| e.file_name() == "DOC"));
    assert_eq!(std::fs::read(folder.join("DOC")).unwrap(), b"original");
    assert_eq!(std::fs::read(folder.join("other")).unwrap(), b"other");
}

/// [MS-FSCC] FileNormalizedNameInformation 用 FILE_NAME_INFORMATION 给卷内路径。
/// 真机 fclasses.c 的 query_48、bad_handle_48：不到 8 字节先拒，放不下时只写完整的 UTF-16 单元。
#[test]
fn normalized_name_lengths_and_bad_handle() -> Result<(), u32> {
    let drive = Drive::new("normalized-room");
    // 两份真机 query_48 都在 98 字节处转为成功，造同样长的路径，避免依赖本机临时目录名。
    let path = format!(r"d\{}.txt", "a".repeat(40));
    let (file, _) = drive.create(&path, READ_WRITE, NEW, NOT_FOLDER)?;
    let wide: Vec<u8> = format!(r"\{path}").encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut expected = (wide.len() as u32).to_le_bytes().to_vec();
    expected.extend(wide);
    assert_eq!(expected.len(), 98);
    for handle in [file, 0x7770] {
        for room in 0..=120 {
            let (status, io, out) = drive.normalized(handle, room);
            if room < 8 || handle != file {
                assert_eq!(status, if room < 8 { 0xc000_0004 } else { 0xc000_0008 });
                assert_eq!(io, [0x5555; 2]);
                assert_eq!(out, [0xa5; 600]);
            } else {
                let written = (room & !1).min(expected.len());
                assert_eq!(status, if room < expected.len() { 0x8000_0005 } else { 0 });
                assert_eq!(io, [u64::from(status), written as u64]);
                assert_eq!(out[..written], expected[..written]);
                assert!(out[written..].iter().all(|&b| b == 0xa5));
            }
        }
    }
    drive.close(file);
    Ok(())
}

/// 微软「GetFinalPathNameByHandleW」的规范路径、[MS-FSCC] FileNormalizedNameInformation：
/// 普通打开跟到链接那头，按盘上的拼写答，不带盘符或 Mac 父目录。
#[test]
fn normalized_name_under_links() -> Result<(), u32> {
    let drive = Drive::new("normalized-links");
    let (made, _) = drive.create(r"d\草稿📄.txt", READ_WRITE, NEW, NOT_FOLDER)?;
    drive.close(made);
    for (path, flags, want) in [
        ("ll", NOT_FOLDER, r"\f.txt"),
        ("ld", FOLDER, r"\d"),
        (r"ld\IN.TXT", NOT_FOLDER, r"\d\in.txt"),
        (r"ld\草稿📄.txt", NOT_FOLDER, r"\d\草稿📄.txt"),
    ] {
        let handle = drive.open(path, READ, flags)?;
        let bytes = drive.query(handle, 48, 256);
        drive.close(handle);
        let wide: Vec<u8> = want.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(word(&bytes, 0) as usize, wide.len(), "{path}");
        assert_eq!(bytes[4..4 + wide.len()], wide, "{path}");
    }
    Ok(())
}

/// ADR 0075、0254：打开后改挂盘符，原来的文件已没有卷内路径，不能把 Mac 路径或单独的文件名当成规范名。
#[test]
fn normalized_name_needs_a_mapped_drive() -> Result<(), u32> {
    let drive = Drive::new("normalized-away");
    let file = drive.open(r"d\in.txt", READ, THERE)?;
    drive.calls.drives.set(b'D', drive.root.join("d2"));
    let (status, io, out) = drive.normalized(file, 600);
    assert_ne!(status, 0);
    assert_eq!((io, out), ([0x5555; 2], [0xa5; 600]));
    assert_eq!(drive.name_of(file), r"\in.txt");
    drive.close(file);
    Ok(())
}

/// ADR 0254：原名换了文件，不能拿第 9 类记下的旧名字当成仍能通到原件的路径。
#[test]
fn normalized_name_does_not_reuse_a_stale_path() -> Result<(), u32> {
    let drive = Drive::new("normalized-gone");
    let file = drive.open("f.txt", READ | DELETE, THERE)?;
    drive.rm("f.txt");
    drive.mv("g.txt", "f.txt");
    let (status, io, out) = drive.normalized(file, 600);
    assert_ne!(status, 0);
    assert_eq!((io, out), ([0x5555; 2], [0xa5; 600]));
    drive.close(file);
    assert_eq!(drive.is("f.txt"), "=second!");
    Ok(())
}

/// q_pipename.c 的 Pipe/normalized_name：同一个管道第 9 类有名字，第 48 类拒绝，两块内存都不动。
#[test]
fn normalized_name_is_not_a_pipe_name() {
    let drive = Drive::new("normalized-pipe");
    let path = named(r"\??\pipe\KeainieName.A\b");
    let (mut pipe, mut io, timeout) = (0u64, [0u64; 2], -500_000i64);
    let at = [&raw mut pipe as u64, READ_WRITE.into(), path.attributes.as_ptr() as u64, io.as_mut_ptr() as u64];
    let args = [at[0], at[1], at[2], at[3], 3, 3, SYNC.into(), 0, 0, 0, 2, 512, 512, &raw const timeout as u64];
    assert_eq!(drive.call("NtCreateNamedPipeFile", &args), 0);
    assert_eq!(drive.name_of(pipe), r"\KeainieName.A\b");
    assert_eq!(drive.normalized(pipe, 600), (0xc000_000d, [0x5555; 2], [0xa5; 600]));
    drive.close(pipe);
}

/// 两份 fclasses 的 query_54、bad_handle_54 和微软 FILE_STANDARD_LINK_INFORMATION。
/// Information 是 12。只比有定义的字段和写入范围，不给两个补齐字节指定值。
fn standard_link(drive: &Drive, handle: u64, room: usize, expected: Result<(u32, bool), u32>) {
    link_counts(drive, handle, room, expected.map(|(links, folder)| (links, links, false, folder)));
}

/// 还能用的、一共的、经这个句柄的名字待删、是不是文件夹。前两样和第 5 类对得上
fn link_counts(drive: &Drive, handle: u64, room: usize, expected: Result<(u32, u32, bool, bool), u32>) {
    let (mut io, mut out) = ([0x5555u64; 2], [0xa5u8; 128]);
    let args = [handle, io.as_mut_ptr() as u64, out.as_mut_ptr() as u64, room as u64, 54];
    let status = drive.call("NtQueryInformationFile", &args);
    match expected {
        Err(error) => assert_eq!((status, io, out), (error, [0x5555; 2], [0xa5; 128]), "给 {room} 字节"),
        Ok((usable, total, pending, folder)) => {
            assert_eq!((status, io), (0, [0, 12]), "给 {room} 字节，答 {status:08X}");
            assert_eq!((word(&out, 0), word(&out, 4)), (usable, total));
            assert_eq!((out[8], out[9]), (u8::from(pending), u8::from(folder)));
            assert!(out[12..].iter().all(|&b| b == 0xa5));
            assert_eq!(drive.links(handle), (usable, pending));
        }
    }
}

#[test]
fn standard_link_lengths() {
    let drive = Drive::with("standard-link-lengths", "a", &[]);
    let file = drive.open("a", READ_WRITE | DELETE, THERE).unwrap();
    for room in 0..=120 {
        standard_link(&drive, file, room, if room < 12 { Err(0xc000_0004) } else { Ok((1, false)) });
    }
    drive.close(file);
    for room in 0..=9 {
        standard_link(&drive, file, room, Err(0xc000_0004));
    }
    standard_link(&drive, file, 12, Err(0xc000_0008));
}

/// CreateHardLinkW、link_then_rename。改名不改链接数，旧名再用时按打开的文件查。
#[test]
fn standard_link_follows_the_handle() {
    let drive = Drive::with("standard-link-names", "a", &[]);
    let first = drive.open("a", READ, THERE).unwrap();
    assert_eq!(drive.hard_link("a", "b", THERE, false), 0);
    let second = drive.open("b", READ, THERE).unwrap();
    assert_eq!(drive.rename("a", "c", THERE, false), 0);
    put(&drive, "a", "new");
    let new = drive.open("a", READ, THERE).unwrap();
    standard_link(&drive, new, 12, Ok((1, false)));
    for handle in [first, second] {
        standard_link(&drive, handle, 12, Ok((2, false)));
    }
    drive.also("c", "fourth");
    standard_link(&drive, first, 16, Ok((3, false)));
    drive.rm("fourth");
    drive.close(second);
    drive.rm("b");
    standard_link(&drive, first, 12, Ok((1, false)));
    drive.close(first);
    drive.close(new);
    assert_eq!((drive.is("c"), drive.is("a")), ("=old".into(), "=new".into()));
}

/// 第 5 类 standard_dir 和文档 Hard Links and Junctions。目录里的子项不算它的硬链接。
#[test]
fn standard_link_directory() {
    let drive = Drive::new("standard-link-folder");
    let dir = drive.open("d", READ, FOLDER).unwrap();
    standard_link(&drive, dir, 12, Ok((1, true)));
    std::fs::create_dir(drive.root.join("d/child")).unwrap();
    standard_link(&drive, dir, 32, Ok((1, true)));
    drive.close(dir);
}

/// 真 Windows 的 LinkCount/pending_*、posix_*、cancel、left、last_pending（linkcount/windows-2025.txt）：
/// 设了删除的名字从还能用的里扣掉，一共的不扣；关掉以后才都扣。文件夹待删、外面删光了的没问过
#[test]
fn standard_link_counts_pending_names() {
    let drive = Drive::with("standard-link-pending", "a", &["b"]);
    let a = drive.open("a", DELETE, THERE).unwrap();
    let b = drive.open("b", DELETE, THERE).unwrap();
    for flag in [1, 3] {
        assert_eq!(drive.set(a, 64, &[flag, 0, 0, 0]), 0);
        link_counts(&drive, a, 12, Ok((1, 2, true, false)));
        link_counts(&drive, b, 12, Ok((1, 2, false, false)));
        assert_eq!(drive.set(a, 13, &[0]), 0);
        for handle in [a, b] {
            standard_link(&drive, handle, 12, Ok((2, false)));
        }
    }
    assert_eq!(drive.delete(a), 0);
    drive.close(a);
    standard_link(&drive, b, 12, Ok((1, false)));
    assert_eq!(drive.is("b"), "=old");
    assert_eq!(drive.set(b, 13, &[1]), 0);
    link_counts(&drive, b, 12, Ok((0, 1, true, false)));
    assert_eq!(drive.set(b, 13, &[0]), 0);
    drive.rm("b");
    put(&drive, "b", "new");
    assert_eq!(drive.links(b), (0, true));
    standard_link(&drive, b, 12, Err(0xc000_0002));
    drive.close(b);
    assert_eq!(drive.is("b"), "=new");
}

/// 只准同步、只准读内容的句柄也答（真 Windows 的 LinkCount/sync、data）；链接本身也答（infoaccess.c）。文件夹待删的没问过，不猜。
/// 跟到目标的查目标（Symbolic Link Effects on File Systems Functions）
#[test]
fn standard_link_needs_no_access_and_answers_links() {
    let drive = Drive::new("standard-link-skip");
    drive.also("f.txt", "other");
    for access in [SYNCHRONIZE, SYNCHRONIZE | 1] {
        let handle = drive.open("f.txt", access, THERE).unwrap();
        standard_link(&drive, handle, 12, Ok((2, false)));
        drive.close(handle);
    }
    for (name, folder) in [("lf", false), ("ld", true)] {
        let handle = drive.open(name, READ, ITSELF).unwrap();
        standard_link(&drive, handle, 12, Ok((1, folder)));
        drive.close(handle);
    }
    std::fs::create_dir(drive.root.join("empty")).unwrap();
    let folder = drive.open("empty", READ | DELETE, FOLDER).unwrap();
    assert_eq!(drive.set(folder, 13, &[1]), 0);
    standard_link(&drive, folder, 12, Err(0xc000_0002));
    assert_eq!(drive.set(folder, 13, &[0]), 0);
    drive.close(folder);
    let target = drive.open("lf", READ, THERE).unwrap();
    standard_link(&drive, target, 12, Ok((2, false)));
    drive.close(target);
}

/// 两份 fclasses 的 query_51、bad_handle_51 和 FileIsRemoteDeviceInformation。
/// 成功只改一个字节，长度不足或句柄无效仍留着原来的 Information。
fn remote_device(drive: &Drive, file: u64, room: usize, expected: Result<bool, u32>) {
    let (mut io, mut out) = ([0x5555u64; 2], [0xa5u8; 128]);
    let args = [file, io.as_mut_ptr() as u64, out.as_mut_ptr() as u64, room as u64, 51];
    let status = drive.call("NtQueryInformationFile", &args);
    let mut bytes = [0xa5; 128];
    let (code, block) = match expected {
        Ok(remote) => {
            bytes[0] = u8::from(remote);
            (0, [0, 1])
        }
        Err(error) => (error, [0x5555; 2]),
    };
    assert_eq!((status, io), (code, block), "给 {room} 字节，答 {status:08X}");
    assert_eq!(out, bytes);
}

#[test]
fn remote_device_lengths() {
    let drive = Drive::with("remote-lengths", "a", &[]);
    let file = drive.open("a", READ_WRITE | DELETE, THERE).unwrap();
    remote_device(&drive, file, 0, Err(0xc000_0004));
    for room in 1..=120 {
        remote_device(&drive, file, room, Ok(false));
    }
    drive.close(file);
    remote_device(&drive, file, 0, Err(0xc000_0004));
    for room in 1..=9 {
        remote_device(&drive, file, room, Err(0xc000_0008));
    }
}

/// Apple fstatfs(2) 问打开的文件。换盘符、删掉原名之后也能问，不必找回路径。
#[test]
fn remote_device_follows_the_open_file() {
    let drive = Drive::new("remote-open");
    let file = drive.open("lf", READ, THERE).unwrap();
    let dir = drive.open("d", READ, FOLDER).unwrap();
    drive.rm("f.txt");
    drive.calls.drives.set(b'D', drive.root.join("d2"));
    for handle in [file, dir] {
        remote_device(&drive, handle, 1, Ok(false));
        drive.close(handle);
    }
}

/// infoaccess.c 的第 51 类：链接本身也答，没有读属性权限的拒绝。
#[test]
fn remote_device_wants_read_attributes() {
    let drive = Drive::new("remote-skip");
    let denied = Err(0xc000_0022);
    for (name, access, options, want) in [
        ("lf", READ, ITSELF, Ok(false)),
        ("ld", READ, ITSELF, Ok(false)),
        ("f.txt", SYNCHRONIZE, THERE, denied),
        ("f.txt", SYNCHRONIZE | 1, THERE, denied),
        ("lf", SYNCHRONIZE, ITSELF, denied),
    ] {
        let handle = drive.open(name, access, options).unwrap();
        remote_device(&drive, handle, 1, want);
        drive.close(handle);
    }
}

/// ADR 0164、[MS-FSCC] FileFsDeviceInformation。D 盘根仍报本地固定盘。
/// 第 51 类查挂在下面的文件时，要看挂上来的卷。
fn check_mounted_device(drive: &Drive, folder: PathBuf, remote: bool) {
    drive.calls.drives.mount_read_only(b'D', r"d2\mount", folder);
    let root = drive.open("", READ, FOLDER).unwrap();
    let (mut io, mut out) = ([0x5555u64; 2], [0u32; 2]);
    let args = [root, io.as_mut_ptr() as u64, out.as_mut_ptr() as u64, 8, 4];
    assert_eq!(drive.call("NtQueryVolumeInformationFile", &args), 0);
    assert_eq!((io, out), ([0, 8], [8, 0x2_0020]));
    remote_device(drive, root, 1, Ok(false));
    drive.close(root);
    for (name, options) in [(r"d2\mount", FOLDER), (r"d2\mount\in.txt", NOT_FOLDER)] {
        let handle = drive.open(name, READ, options).unwrap();
        remote_device(drive, handle, 8, Ok(remote));
        drive.close(handle);
    }
}

#[test]
fn remote_device_local_mount() {
    let drive = Drive::new("remote-local");
    check_mounted_device(&drive, drive.root.join("d"), false);
}

#[test]
#[ignore = "手动指定已挂载的网络测试目录，内有 in.txt"]
fn remote_device_network_mount() -> Result<(), std::env::VarError> {
    let folder = std::env::var("KEAINIE_TEST_REMOTE_DIR")?;
    let drive = Drive::new("remote-network");
    check_mounted_device(&drive, folder.into(), true);
    Ok(())
}
