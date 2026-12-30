// SPDX-License-Identifier: LGPL-2.1-or-later
//! 摆好的映像，几个底座进程共用一份。
//!
//! 能挪的 64 位 exe、dll 在每个进程里都放在同一处（[`crate::homes`]），照文件头摆好、改好重定位以后的样子也就一个字节不差。
//! 以前每个进程各摆一份：读整个文件、改重定位、写进自己的临时文件。VS Code 的 exe 有 227 MB，一份要 70 到 90 毫秒，
//! 开十个进程就写十份。现在头一个用到的摆好，放在底座文件夹的 `images-1/<这次开机>/<哪个文件>-<放在哪>`，
//! 后来的直接映射同一个文件：内存里只有一份，也不用再读、再改。真 Windows 也是几个进程共用映像的页。
//!
//! 文件只读着打开，谁写都会出错、改不到别人的；程序写自己的映像走写时复制，和一个进程里的两个视图一样。先在临时名字上摆好
//! 再改名，别人看不到摆到一半的。改过内容、换过的文件是另一个名字。机器突然没电时盘上可能是没写完的，所以按开机分文件夹，
//! 重启以后不认以前的。没有别的底座进程时收拾：按本版命名的映像，清掉以前开机的、总共超过 [`MOST`] 的。

use base_nt::Status;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

/// 底座文件夹里的哪个文件夹。摆法变了就换一个数，不认旧版本摆的
const FOLDER: &str = "images-1";

/// 留着的一共最多多大
const MOST: u64 = 1 << 30;

/// 这次开机的文件夹名：系统每次开机新起的一个号。开机时间不行，校一次时就变
pub(crate) fn this_boot() -> Option<String> {
    crate::calls::procinfo::sysctl_text(c"kern.bootsessionuuid").filter(|id| id.len() >= 16 && !id.contains('/'))
}

/// 这次开机的文件夹，建好了的
fn folder() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    let find = || {
        let folder = crate::base_folder_from(|name| std::env::var_os(name))?.join(FOLDER).join(this_boot()?);
        // ADR 0320、Apple open(2)。不能顺着换进来的 images-1 链接在别处建开机目录。
        for dir in [folder.parent()?, &folder] {
            match std::fs::DirBuilder::new().mode(0o700).create(dir) {
                Ok(()) => {}
                Err(e)
                    if e.kind() == io::ErrorKind::AlreadyExists
                        && crate::files::Metadata::direct(dir).ok()?.is_dir() => {}
                Err(_) => return None,
            }
        }
        Some(folder)
    };
    FOUND.get_or_init(find).as_deref()
}

pub(crate) fn open(
    identity: &[i64],
    home: u64,
    size: u64,
    fill: impl FnOnce(&mut [u8]) -> Result<bool, Status>,
) -> Result<Option<File>, Status> {
    folder().map_or(Ok(None), |folder| open_in(folder, identity, home, size, fill))
}

fn open_in(
    folder: &Path,
    identity: &[i64],
    home: u64,
    size: u64,
    fill: impl FnOnce(&mut [u8]) -> Result<bool, Status>,
) -> Result<Option<File>, Status> {
    let name = identity.iter().map(|n| format!("{n:x}-")).collect::<String>() + &format!("{home:x}");
    let ready = folder.join(name);
    if let Some(file) = open_ready(&ready, size) {
        return Ok(Some(file));
    }
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let draft = folder.join(format!("{}-{}.new", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    // Apple open(2)、renameatx_np(2)。只用空名。即使进程号一样，也不认领以前的草稿。
    let mut options = File::options();
    options.read(true).write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW_ANY);
    let Ok(file) = options.open(&draft) else { return Ok(None) };
    let Ok(own) = file.metadata() else { return Ok(None) };
    let done = make(&file, size, fill);
    let publish = || {
        let dir = File::options().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW_ANY).open(folder)?;
        if crate::files::Metadata::direct(&draft)?.file() != (own.dev(), own.ino()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        crate::files::move_beside(dir.as_fd(), &draft, &ready)
    };
    if !matches!(done, Ok(true)) || publish().is_err() {
        crate::files::remains::discard_note(&draft, &own);
        if !done? {
            return Ok(None);
        }
    }
    // 另一进程抢先摆好时也可共用。名字被不合格的文件占着就退回本进程的映像。
    Ok(open_ready(&ready, size))
}

fn open_ready(path: &Path, size: u64) -> Option<File> {
    let file = File::options().read(true).custom_flags(libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK).open(path).ok()?;
    let found = file.metadata().ok()?;
    // 安全：geteuid 总是成功
    let mine = found.uid() == unsafe { libc::geteuid() } && found.is_file() && found.nlink() == 1;
    (mine && found.len() == size).then_some(file)
}

/// 在独占新建的文件上摆好。答 false：不能共用，或者文件写不下
fn make(file: &File, size: u64, fill: impl FnOnce(&mut [u8]) -> Result<bool, Status>) -> Result<bool, Status> {
    let (Ok(()), Ok(length)) = (file.set_len(size), usize::try_from(size)) else { return Ok(false) };
    let both = libc::PROT_READ | libc::PROT_WRITE;
    // 安全：系统另外挑一个地方；文件刚建好、够长，别人还不知道有它；用完就还
    unsafe {
        let at = libc::mmap(std::ptr::null_mut(), length, both, libc::MAP_SHARED, file.as_raw_fd(), 0);
        if at == libc::MAP_FAILED {
            return Ok(false);
        }
        let done = fill(std::slice::from_raw_parts_mut(at.cast(), length));
        libc::munmap(at, length);
        done
    }
}

/// 收拾 `base`（底座文件夹）里的：叫的人拿着独占的锁，这时没有别的底座进程
pub(crate) fn tidy(base: &Path) {
    if let Some(boot) = this_boot() {
        // 收拾不了不碍事，下次再来
        let _ = tidy_in(&base.join(FOLDER), &boot, MOST);
    }
}

// MacSource::identity 的七个数加装入地址。只收 open_in 写得出的十六进制名字。
fn image_name(name: &str) -> bool {
    let mut fields = name.split('-');
    (0..8).all(|_| {
        fields.next().is_some_and(|s| {
            (1..=16).contains(&s.len())
                && (s == "0" || !s.starts_with('0'))
                && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
    }) && fields.next().is_none()
}

fn draft_name(name: &str) -> bool {
    let number = |s: &str| s.parse::<u32>().is_ok_and(|n| n.to_string() == s);
    name.strip_suffix(".new").and_then(|s| s.split_once('-')).is_some_and(|(pid, id)| number(pid) && number(id))
}

fn tidy_in(images: &Path, boot: &str, most: u64) -> io::Result<()> {
    // ADR 0320、Apple stat(2)、unlinkat(2)。开机号之外的目录、目录里的其他文件都不收。
    if !crate::files::Metadata::direct(images)?.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(images)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let current = name == boot;
        if !current
            && !name.to_str().is_some_and(|s| {
                s.split('-').map(str::len).eq([8, 4, 4, 4, 12]) && s.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit())
            })
        {
            continue;
        }
        let folder = entry.path();
        let mut all = Vec::new();
        for item in std::fs::read_dir(&folder)? {
            let item = item?;
            let name = item.file_name();
            let Some(name) = name.to_str() else { continue };
            let path = item.path();
            let found = path.symlink_metadata()?;
            if !found.is_file() || found.nlink() != 1 {
                continue;
            }
            if draft_name(name) || (!current && image_name(name)) {
                crate::files::remains::discard_note(&path, &found);
            } else if current && image_name(name) {
                all.push((found.atime().max(found.mtime()), path, found));
            }
        }
        if !current {
            let _ = std::fs::remove_dir(folder);
            continue;
        }
        // 最近用过的留着
        all.sort_unstable_by_key(|(time, _, _)| std::cmp::Reverse(*time));
        let mut total = 0u64;
        for (_, path, found) in all {
            total = total.saturating_add(found.blocks().saturating_mul(512));
            if total > most {
                crate::files::remains::discard_note(&path, &found);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn folder_for(name: &str) -> PathBuf {
        let folder =
            crate::temp_dir().join(format!("keainie-prepared-{name}-{}-{}", std::process::id(), crate::test_number()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }
    fn content(file: File) -> Vec<u8> {
        let mut file = file;
        let mut all = Vec::new();
        file.read_to_end(&mut all).unwrap();
        all
    }

    /// 摆一次，后来的直接用；换了文件、换了地方的是另一份；摆不成的什么都不留
    #[test]
    fn one_is_made_and_everyone_uses_it() {
        let folder = folder_for("once");
        let fill = |memory: &mut [u8]| {
            memory[0x5000] = 7;
            Ok(true)
        };
        let made = open_in(&folder, &[1, 2], 0x10_0000, 0x8000, fill).unwrap().unwrap();
        let again = open_in(&folder, &[1, 2], 0x10_0000, 0x8000, |_| panic!("摆过了")).unwrap().unwrap();
        assert_eq!(made.metadata().unwrap().ino(), again.metadata().unwrap().ino());
        let bytes = content(again);
        assert_eq!((bytes.len(), bytes[0x5000], bytes[0x5001]), (0x8000, 7, 0));
        // 拿到的只能看
        assert!(made.set_len(0).is_err());
        for (identity, home, size) in [([1, 3], 0x10_0000, 0x8000), ([1, 2], 0x20_0000, 0x8000)] {
            let other = open_in(&folder, &identity, home, size, |_| Ok(true)).unwrap().unwrap();
            assert_eq!(content(other)[0x5000], 0);
        }
        assert!(open_in(&folder, &[9], 0, 0x1000, |_| Ok(false)).unwrap().is_none());
        assert_eq!(
            open_in(&folder, &[9], 0, 0x1000, |_| Err(Status::ACCESS_VIOLATION)).unwrap_err(),
            Status::ACCESS_VIOLATION
        );
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3, "没摆成的不留");
        // 大小不对的不认，也不盖。交回 image.rs 在本进程重摆。
        std::fs::write(folder.join("9-0"), b"short").unwrap();
        assert!(open_in(&folder, &[9], 0, 0x1000, fill_ones).unwrap().is_none());
        assert_eq!(std::fs::read(folder.join("9-0")).unwrap(), b"short");
        std::fs::remove_dir_all(&folder).unwrap();
    }
    fn fill_ones(memory: &mut [u8]) -> Result<bool, Status> {
        memory.fill(1);
        Ok(true)
    }

    // Apple lstat(2)、unlinkat(2)。旧开机目录里也可能混有文稿，不能递归删，更不能顺着链接清。
    #[test]
    fn review_image_cleanup() -> io::Result<()> {
        use std::fs;
        let root = folder_for("mixed");
        let images = root.join(FOLDER);
        let outside = root.join("外面");
        for dir in [&images, &outside] {
            fs::create_dir_all(dir.join("文稿"))?;
            fs::write(dir.join("文稿/原件"), b"keep")?;
            fs::write(dir.join("笔记.txt"), b"keep")?;
        }
        std::os::unix::fs::symlink(&outside, images.join("now"))?;
        let _ = tidy_in(&images, "now", 0);
        let alias = root.join("alias");
        std::os::unix::fs::symlink(&outside, &alias)?;
        let _ = tidy_in(&alias, "now", 0);
        fs::remove_file(images.join("now"))?;
        fs::create_dir(images.join("now"))?;
        fs::write(images.join("now/图.png"), b"keep")?;
        tidy_in(&images, "now", 0)?;
        let kept =
            [images.join("文稿/原件"), outside.join("文稿/原件"), outside.join("笔记.txt"), images.join("now/图.png")]
                .map(|p| fs::read(p).is_ok_and(|b| b == b"keep"));
        fs::remove_dir_all(root)?;
        assert_eq!(kept, [true; 4]);
        Ok(())
    }

    // Apple renameatx_np(2)：摆到一半，临时名字或成品名字被换成别人的，发布和收尾都得留原件。
    #[test]
    fn review_image_exchange() -> io::Result<()> {
        use std::fs;
        let folder = folder_for("exchange");
        let ready = folder.join("9-0");
        let file = open_in(&folder, &[9], 0, 4096, |_| {
            fs::write(&ready, b"keep").map_err(|_| Status::ACCESS_DENIED)?;
            Ok(true)
        })
        .map_err(|_| io::ErrorKind::InvalidData)?;
        let kept = file.is_none() && fs::read(&ready)? == b"keep";
        fs::remove_file(&ready)?;
        let _ = open_in(&folder, &[9], 0, 4096, |_| {
            let draft =
                fs::read_dir(&folder).ok().and_then(|mut i| i.next()?.ok()).ok_or(Status::ACCESS_DENIED)?.path();
            fs::remove_file(&draft).and_then(|()| fs::write(draft, b"keep")).map_err(|_| Status::ACCESS_DENIED)?;
            Ok(false)
        });
        let left = fs::read_dir(&folder)?.flatten().any(|e| fs::read(e.path()).is_ok_and(|b| b == b"keep"));
        fs::remove_dir_all(folder)?;
        assert_eq!([kept, left], [true; 2]);
        Ok(())
    }

    /// 收拾：以前开机的、摆到一半的都删；太多了留最近的
    #[test]
    fn old_boots_and_leftovers_are_removed() {
        let images = folder_for("tidy");
        for name in [
            "01234567-89AB-CDEF-0123-456789ABCDEF/1-0-0-0-0-0-0-0",
            "now/5-1.new",
            "now/1-0-0-0-0-0-0-0",
            "now/2-0-0-0-0-0-0-0",
            "now/3-0-0-0-0-0-0-0",
        ] {
            let path = images.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, vec![1; 0x10000]).unwrap();
        }
        let left = || {
            let mut names: Vec<_> = std::fs::read_dir(images.join("now"))
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        tidy_in(&images, "now", MOST).unwrap();
        assert!(!images.join("01234567-89AB-CDEF-0123-456789ABCDEF").exists());
        assert_eq!(left(), ["1-0-0-0-0-0-0-0", "2-0-0-0-0-0-0-0", "3-0-0-0-0-0-0-0"]);
        let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(1000);
        let times = std::fs::FileTimes::new().set_accessed(long_ago).set_modified(long_ago);
        File::options().write(true).open(images.join("now/2-0-0-0-0-0-0-0")).unwrap().set_times(times).unwrap();
        tidy_in(&images, "now", 0x20000).unwrap();
        assert_eq!(left(), ["1-0-0-0-0-0-0-0", "3-0-0-0-0-0-0-0"]);
        std::fs::remove_dir_all(&images).unwrap();
    }
}
