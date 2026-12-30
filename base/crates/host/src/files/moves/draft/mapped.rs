// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 RC/saving_together、改名规矩 2，Apple mmap(2)、pread(2)。
//! 映射开在查旧稿以前，等最后核对过才改一字节。收尾后再撤映射，全程不调 msync。
use super::*;
use std::os::unix::fs::FileExt;

struct View {
    base: *mut u8,
    len: usize,
    edit: Option<(&'static str, usize)>,
}

thread_local! {
    static VIEW: Cell<Option<View>> = const { Cell::new(None) };
}

impl View {
    fn new(file: &File, len: usize, when: &'static str, offset: usize) -> io::Result<Self> {
        // 安全：本题自己建的非空普通文件，覆盖只换名字，直到撤映射都不截短。
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if base == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { base: base.cast(), len, edit: Some((when, offset)) })
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // 安全：只撤自己拿到的那一段。
        unsafe { libc::munmap(self.base.cast(), self.len) };
    }
}

pub(in crate::files) fn step(at: &str) {
    let Some(mut view) = VIEW.take() else { return };
    if let Some((when, offset)) = view.edit {
        if when == at && offset < view.len {
            // 安全：偏移在仍开着的本线程映射内。没有借出指向映射的引用。
            unsafe { view.base.add(offset).write_volatile(9) };
            view.edit = None;
        }
    }
    VIEW.set(Some(view));
}

fn run(way: Way, when: &'static str, len: usize, offset: usize, alias: bool, moved: bool) -> io::Result<bool> {
    let root = tests::empty_folder(if moved { "mapped-moved" } else { "mapped-writer" });
    let [dst, away, neighbor] = ["dst", "moved", "other"].map(|n| root.join(n));
    fs::create_dir(&dst)?;
    fs::create_dir(&neighbor)?;
    fs::write(neighbor.join("稿.pdf"), "neighbor")?;
    let from = dst.join("from");
    let doc = dst.join("稿.pdf");
    let link = dst.join("alias");
    fs::write(&from, "ours")?;
    fs::write(dst.join("稿 (2).pdf"), "busy")?;
    let mut bytes = vec![1; len];
    fs::write(&doc, &bytes)?;
    if alias {
        fs::hard_link(&doc, &link)?;
    }
    let writer = File::options().read(true).write(true).open(&doc)?;
    VIEW.set(Some(View::new(&writer, len, when, offset)?));
    let old = Target::of(Metadata::direct(&doc)?);
    if moved {
        parent_tests::MOVE.set(Some(dst.clone()));
    }
    let done = deliver(way, &from, &doc, old);
    let view = VIEW.take().ok_or(io::ErrorKind::InvalidData)?;
    let refused = when == "查完共享";
    let copy = !refused && !alias;
    bytes[offset] = 9;
    let mut current = vec![0; len];
    writer.read_exact_at(&mut current, 0)?;
    let (dir, other) = if moved { (&away, &dst) } else { (&dst, &neighbor) };
    let [doc, busy, saved, link] = ["稿.pdf", "稿 (2).pdf", "稿 (3).pdf", "alias"].map(|n| dir.join(n));
    let wanted: &[u8] = if refused {
        &bytes
    } else if way == Way::Print {
        b"private"
    } else {
        b"ours"
    };
    let ok = done? != refused
        && view.edit.is_none()
        && current == bytes
        && fs::read(&doc)? == wanted
        && (Metadata::direct(&doc)?.file() == old.file) == refused
        && fs::read(&busy)? == b"busy"
        && fs::read(&saved).ok().as_deref() == copy.then_some(bytes.as_slice())
        && (!copy || Metadata::direct(&saved)?.file() != old.file)
        && fs::read(&link).ok().as_deref() == alias.then_some(bytes.as_slice())
        && fs::read(other.join("稿.pdf"))? == b"neighbor"
        && other.read_dir()?.count() == 1
        && dir.read_dir()?.count()
            == 2 + usize::from(copy) + usize::from(alias) + usize::from(matches!(way, Way::Link | Way::Print));
    if !ok {
        eprintln!(
            "{way:?} {when} {len} 字节偏移 {offset} 另名={alias} 旧句柄={} 副本={}",
            current[offset],
            saved.exists()
        );
    }
    drop((view, writer));
    fs::remove_dir_all(root)?;
    Ok(ok)
}

#[test]
fn unflushed() -> io::Result<()> {
    let mut wrong = [0; 4];
    let mut count = 0;
    for (errors, way) in wrong.iter_mut().zip([Way::Rename, Way::Fresh, Way::Link, Way::Print]) {
        for when in ["覆盖前", "覆盖后", "查完共享"] {
            if when == "查完共享" && way != Way::Print {
                continue;
            }
            for (len, offset) in [(1, 0), (8193, 4096), (65536, 65535)] {
                for alias in [false, true] {
                    for unsupported in [false, true] {
                        CLONE_ERROR.set(unsupported.then_some(libc::ENOTSUP));
                        let ok = run(way, when, len, offset, alias, false);
                        CLONE_ERROR.set(None);
                        *errors += usize::from(!ok?);
                        count += 1;
                    }
                }
            }
        }
    }
    eprintln!("未刷映射共 {count} 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 4]);
    Ok(())
}

// Swap/rename_across、hard_link。复核后换走目标目录，放锁后比正文、克隆和抄正文都只认原目录。
#[test]
fn moved_folder() -> io::Result<()> {
    let mut count = 0;
    for way in [Way::Rename, Way::Fresh, Way::Link, Way::Print] {
        for when in ["覆盖前", "覆盖后"] {
            for unsupported in [false, true] {
                CLONE_ERROR.set(unsupported.then_some(libc::ENOTSUP));
                let ok = run(way, when, 16385, 16384, false, true);
                CLONE_ERROR.set(None);
                assert!(ok?);
                count += 1;
            }
        }
    }
    eprintln!("换目录 {count} 组");
    Ok(())
}

// ADR 0353。拖入稿沿用同一份映射夹具，清理完再撤映射。
pub(in crate::files) fn arm(file: &File, len: usize, when: &'static str, offset: usize) -> io::Result<()> {
    VIEW.set(Some(View::new(file, len, when, offset)?));
    Ok(())
}

pub(in crate::files) fn changed() -> bool {
    VIEW.take().is_some_and(|view| view.edit.is_none())
}

mod early;

// Apple mmap(2)、pread(2)。跨过原上限，改在每块交界两侧、正文中间或最后一字节。
// 有的卷不能克隆，按抄正文的路径再核一遍留稿。
#[test]
fn multi_block_cover() -> io::Result<()> {
    let mut wrong = [0; 4];
    for (errors, way) in wrong.iter_mut().zip([Way::Rename, Way::Fresh, Way::Link, Way::Print]) {
        for (len, offset) in [(65537, 65536), (131072, 65535), (196609, 131072), (1048576, 1048575)] {
            for (when, fallback) in [("覆盖前", false), ("覆盖后", true)] {
                CLONE_ERROR.set(fallback.then_some(libc::ENOTSUP));
                let answer = run(way, when, len, offset, false, fallback);
                CLONE_ERROR.set(None);
                *errors += usize::from(!answer?);
            }
        }
    }
    eprintln!("分块覆盖四路各 8 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 4]);
    Ok(())
}
