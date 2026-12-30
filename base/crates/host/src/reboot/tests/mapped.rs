// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 reboot.c 的删除、改名和覆盖，ADR 0321 第 3、4 条。
//! Apple mmap(2)、pread(2)：先建共享映射，写好进度才改一个字节。全程不刷回。
use super::*;
use std::fs;

const DELETE: &str = r"\??\C:\temp||\??\C:\last|||";
const RENAME: &str = r"\??\C:\temp|\??\C:\new|\??\C:\last|||";
const COVER: &str = r"\??\C:\temp|!\??\C:\app|\??\C:\last|||";

struct View(*mut u8, usize);

impl View {
    fn new(path: &Path, len: usize) -> io::Result<Self> {
        let file = File::options().read(true).write(true).open(path)?;
        // 安全：本题独有的非空普通文件，只改名字或删名字，不截短。
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(ptr.cast(), len))
    }

    fn edit(&mut self, offset: usize) {
        assert!(offset < self.1);
        // 安全：本线程还开着映射，偏移在映射内，没有借出引用。
        unsafe { self.0.add(offset).write_volatile(b'Z') };
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // 安全：撤掉自己建的这一段。
        unsafe { libc::munmap(self.0.cast(), self.1) };
    }
}

fn change(list: &str, name: &str, resume: bool, size: usize, offset: usize, alias: bool) -> io::Result<bool> {
    let folder = Folder::new("reboot-view");
    let (c, drives) = (folder.c(), folder.drives());
    put(&c, &[("temp", "新版"), ("app", "旧版"), ("last", "后续")]);
    let path = c.join(name);
    let mut bytes = vec![b'A'; size];
    fs::write(&path, &bytes)?;
    let via = if alias {
        fs::hard_link(&path, c.join("alias"))?;
        c.join("alias")
    } else {
        path.clone()
    };
    let mut view = View::new(&via, size)?;
    folder.register(&drives, list)?;
    let mut before = tree(&c);
    before.remove("last");
    bytes[offset] = b'Z';
    let mut edit = || -> io::Result<()> {
        view.edit(offset);
        assert_eq!(fs::read(&path)?, bytes);
        let text = fs::read_to_string(&path)?;
        before.insert(name.into(), text.clone());
        if alias {
            before.insert("alias".into(), text);
        }
        Ok(())
    };
    if resume {
        folder.interrupt(&drives, At::Noted(0))?;
        edit()?;
        assert!(folder.resume(&drives, false)?);
    } else {
        assert!(folder.reopen(|registry, _| {
            settle_until(registry, &drives, &folder.0, true, &mut |at| {
                if at == At::Noted(0) {
                    edit()?;
                }
                Ok(())
            })
        })?);
    }
    folder.check_finished()?;
    Ok(tree(&c) == before)
}

#[test]
fn edits_through_a_live_mapping() -> io::Result<()> {
    let mut wrong = [0; 4];
    for (n, (list, name)) in
        [(DELETE, "temp"), (RENAME, "temp"), (COVER, "temp"), (COVER, "app")].into_iter().enumerate()
    {
        for resume in [false, true] {
            for (size, offset, alias) in
                [(1, 0, false), (4097, 4096, true), (65536, 32768, false), (65536, 65535, false)]
            {
                wrong[n] += usize::from(!change(list, name, resume, size, offset, alias)?);
            }
        }
    }
    eprintln!("删、改名、覆盖源、覆盖目标各 8 组，错 {wrong:?}");
    assert_eq!(wrong, [0; 4]);
    Ok(())
}

#[test]
#[ignore = "手动量双端核对和重开进度"]
fn cost_of_cover() -> io::Result<()> {
    for size in [16, 65536, 65537] {
        let mut samples = Vec::new();
        for _ in 0..9 {
            let folder = Folder::new("reboot-view-cost");
            let (c, drives, reg) = (folder.c(), folder.drives(), registry());
            let mut list = String::new();
            for i in 0..8 {
                fs::write(c.join(format!("temp{i}")), vec![1; size])?;
                fs::write(c.join(format!("app{i}")), vec![2; size])?;
                list.push_str(&format!(r"\??\C:\temp{i}|!\??\C:\app{i}|"));
            }
            list.push('|');
            ask(&reg, &folder, &drives, &list);
            let start = std::time::Instant::now();
            assert!(settle_until(&reg, &drives, &folder.0, true, &mut |_| Ok(()))?);
            samples.push(start.elapsed().as_micros());
            assert_eq!(fs::read_dir(&c)?.count(), 8);
            for i in 0..8 {
                assert_eq!(fs::read(c.join(format!("app{i}")))?, vec![1; size]);
            }
        }
        samples.sort_unstable();
        eprintln!("覆盖 8 对各 {size} 字节中位 {} 微秒", samples[4]);
    }
    Ok(())
}
