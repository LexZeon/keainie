// SPDX-License-Identifier: LGPL-2.1-or-later
//! 微软「Printing and Print Spooler Functions」、[MS-EMFSPOOL]。Wine 的 gdi32 逐页写 EMF，
//! 等 EndDocPrinter 收齐了才打开输出。AbortPrinter、关句柄丢掉作业，绝不把半份交给队列。
//! 和 winspool.drv 的私有接口见补丁 0330。两种位数都是 6 个 64 位数，指针只按程序内存读。
mod device;
use crate::files::Output;
use base_nt::Memory;
pub(crate) use device::Page;
use device::{devices, wide, Device, Mode};
use std::collections::BTreeMap;
use std::ffi::{c_char, c_void, CStr, CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};

pub const HANDLE: u64 = 0x4b505246;
const MAX: usize = 256 * 1024 * 1024;
struct Printer {
    index: usize,
    mode: Mode,
    job: Option<Job>,
    output: Option<Vec<u8>>,
}
struct Job {
    stream: bool,
    raw: bool,
    path: Option<Output>,
    bytes: Vec<u8>,
    failed: bool,
    page: bool,
    pages: Vec<Mode>,
}
static OPEN: Mutex<BTreeMap<u32, Printer>> = Mutex::new(BTreeMap::new());
static NEXT: AtomicU32 = AtomicU32::new(65536);

unsafe extern "C" {
    fn keainie_save_pdf() -> *mut c_char;
    fn keainie_submit(
        name: *const c_char,
        raw: bool,
        bytes: *const u8,
        n: usize,
        count: i32,
        options: *const [*const c_char; 2],
    ) -> bool;
    fn keainie_pdf(bytes: *const u8, n: usize, pages: *const Page, count: usize, out: &mut *mut u8) -> usize;
}

fn choose() -> Option<PathBuf> {
    if std::env::var_os("KEAINIE_BASE_HEADLESS").is_some() || !crate::main_thread::can_use_cocoa() {
        return None;
    }
    crate::main_thread::on_main(|| unsafe {
        let path = keainie_save_pdf();
        if path.is_null() {
            return None;
        }
        let file = PathBuf::from(OsStr::from_bytes(CStr::from_ptr(path).to_bytes()));
        libc::free(path.cast());
        Some(file)
    })
}

fn mode(memory: &impl Memory, device: &Device, at: u64) -> Option<Mode> {
    let caps = device.caps();
    if at == 0 {
        return Some(caps.default);
    }
    let mut bytes = [0u8; 100];
    if !memory.read(at, &mut bytes[..76]) {
        return None;
    }
    let n = usize::from(u16::from_le_bytes([bytes[68], bytes[69]])).min(bytes.len());
    if n < 76 || !memory.read(at, &mut bytes[..n]) {
        return None;
    }
    caps.merge(&bytes[..n])
}

pub(crate) fn page(memory: &impl Memory, index: usize, at: u64) -> Option<Page> {
    let d = devices().get(index)?;
    d.caps().page(mode(memory, d, at)?)
}

// CUPS Command-Line Printing and Options、IPP Job Template Attributes。方向是已排好版的 PDF 页方向。
fn options(d: &Device, m: Mode) -> Option<Vec<(&'static str, String)>> {
    let caps = d.caps();
    let sides = match m.sides {
        2 => "two-sided-long-edge",
        3 => "two-sided-short-edge",
        _ => "one-sided",
    };
    let mut opts = vec![
        ("media", caps.paper(m)?.media.clone()),
        ("copies", m.copies.to_string()),
        ("orientation-requested", if m.orientation == 2 { "4" } else { "3" }.into()),
    ];
    if caps.duplex {
        opts.push(("sides", sides.into()))
    }
    if caps.color {
        opts.push(("print-color-mode", if m.color == 2 { "color" } else { "monochrome" }.into()))
    }
    Some(opts)
}

type Options = Vec<(&'static str, String)>;
fn submit(name: &CStr, raw: bool, bytes: &[u8], opts: Options) -> bool {
    if cfg!(test) || std::env::var_os("KEAINIE_BASE_PRINT_TEST").is_some() {
        return false;
    }
    let Ok(strings) = opts
        .into_iter()
        .map(|(k, v)| Ok([CString::new(k)?, CString::new(v)?]))
        .collect::<Result<Vec<_>, std::ffi::NulError>>()
    else {
        return false;
    };
    let ptrs: Vec<_> = strings.iter().map(|[k, v]| [k.as_ptr(), v.as_ptr()]).collect();
    // cups_option_t 的两个字符串和正文都活到同步提交结束。
    unsafe { keainie_submit(name.as_ptr(), raw, bytes.as_ptr(), bytes.len(), ptrs.len() as i32, ptrs.as_ptr()) }
}

#[cfg(test)]
fn save(path: PathBuf, write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>) -> std::io::Result<()> {
    Output::new(path)?.save(write)
}

// Apple NSFilePromiseProviderDelegate：写完才交给访达，目的名被别人先占了就失败。
pub(crate) fn promise(
    path: PathBuf,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    Output::vacant(path)?.save(write)
}

fn finish(d: &Device, m: Mode, mut job: Job, send: impl FnOnce(&CStr, bool, &[u8], Options) -> bool) -> Option<()> {
    // CreateDocumentPackageTargetForPrintJob 指定了 IStream 时没有队列或文件可交。
    if job.stream || job.failed || job.bytes.is_empty() {
        return None;
    }
    let m = job.pages.first().copied().unwrap_or(m);
    let path = job.path.take();
    let deliver = |data: &[u8]| {
        if let Some(path) = path {
            return path.save(|f| std::io::Write::write_all(f, data)).ok();
        }
        let opts = if job.raw { vec![] } else { options(d, m)? };
        send(d.queue.as_ref()?, job.raw, data, opts).then_some(())
    };
    if job.raw {
        return deliver(&job.bytes);
    }
    render_pdf(d, &job, deliver)
}

fn render_pdf(d: &Device, job: &Job, deliver: impl FnOnce(&[u8]) -> Option<()>) -> Option<()> {
    if job.failed || job.bytes.is_empty() || job.raw {
        return None;
    }
    // 微软 ResetDC：两页之间能换设置。纸、方向和颜色按 StartPage 时的快照，CUPS 的整份作业选项用首页。
    let pages: Vec<_> = job.pages.iter().map(|&mode| d.caps().page(mode)).collect::<Option<_>>()?;
    if pages.is_empty() || job.page {
        return None;
    }
    let mut ptr = std::ptr::null_mut();
    // Mac 那一侧成功时交出 malloc 的整份 PDF。写或交队列失败也放回。
    unsafe {
        let n = keainie_pdf(job.bytes.as_ptr(), job.bytes.len(), pages.as_ptr(), pages.len(), &mut ptr);
        if ptr.is_null() {
            return None;
        }
        let result = deliver(std::slice::from_raw_parts(ptr, n));
        libc::free(ptr.cast::<c_void>());
        result
    }
}

fn open() -> std::sync::MutexGuard<'static, BTreeMap<u32, Printer>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

// DOC_INFO_1.pOutputFile 优先。指定了路径却打不开绝不退回队列。只有用户选「存成 PDF」且没给文件时才问。
fn destination(file: Option<PathBuf>, pdf: bool, ask: impl FnOnce() -> Option<PathBuf>) -> Option<Option<PathBuf>> {
    if file.is_none() && pdf {
        Some(Some(ask()?))
    } else {
        Some(file)
    }
}

pub fn call(memory: &impl Memory, drives: &crate::files::Drives, code: u32, args: u64) -> Option<u32> {
    dispatch(memory, drives, code, args, devices(), submit, choose)
}

fn dispatch(
    memory: &impl Memory,
    drives: &crate::files::Drives,
    code: u32,
    args: u64,
    list: &[Device],
    send: impl FnOnce(&CStr, bool, &[u8], Options) -> bool,
    ask: impl FnOnce() -> Option<PathBuf>,
) -> Option<u32> {
    let mut buf = [0u8; 48];
    if !memory.read(args, &mut buf) {
        return None;
    }
    let mut a = [0; 6];
    for (v, b) in a.iter_mut().zip(buf.as_chunks::<8>().0) {
        *v = u64::from_le_bytes(*b)
    }
    let [key, x, y, z, _, _] = a;
    let index = key as usize;
    let handle = key as u32;
    // 与 keainie.c 的 enum operation 一一对应。零保留给失败，索引答给程序时加一。
    match code {
        0 => Some(list.len() as u32),
        1 => {
            // NAME
            let d = list.get(index)?;
            let mut name = [0; 512];
            wide(&d.name, &mut name);
            memory.write(x, &name).then_some(1 + u32::from(d.preferred))
        }
        2 => {
            // MODE
            let d = list.get(index)?;
            let caps = d.caps();
            let m = mode(memory, list.get(index)?, x)?;
            if y != 0 && !memory.write(y, &caps.encode(&d.name, m)?) {
                return None;
            }
            Some(1 + u32::from(caps.duplex) * 2 + u32::from(caps.color) * 4)
        }
        3 => {
            // PAPER
            let papers = &list.get(index)?.caps().papers;
            if y != 0 {
                let p = papers.get(x as usize)?;
                let mut data = [0; 134];
                wide(&p.label, &mut data[..128]);
                for (b, n) in data[128..].as_chunks_mut::<2>().0.iter_mut().zip([
                    p.id,
                    ((p.size[0] + 5) / 10) as u16,
                    ((p.size[1] + 5) / 10) as u16,
                ]) {
                    b.copy_from_slice(&n.to_le_bytes())
                }
                // 补丁 0334 的 EnumFormsW 要 IPP 原始尺寸和四边留白，不能用舍入后的纸张大小。
                if z != 0 && !memory.write(z, p.size.map(i32::to_le_bytes).as_flattened()) {
                    return None;
                }
                if !memory.write(y, &data) {
                    return None;
                }
            }
            Some(papers.len() as u32)
        }
        4 => {
            // OPEN
            let mode = mode(memory, list.get(index)?, x)?;
            let h = NEXT.fetch_add(1, Ordering::Relaxed);
            if h == 0 {
                return None;
            }
            open().insert(h, Printer { index, mode, job: None, output: None });
            Some(h)
        }
        5 => Some(open().get(&handle)?.index as u32 + 1),
        6 => open().remove(&handle).map(|_| 1),
        7 | 14 => {
            // START
            let id = open().get(&handle)?.index;
            let file = if y == 0 {
                None
            } else {
                if !(1..=32767).contains(&z) {
                    return None;
                }
                let mut path = vec![0u8; z as usize * 2];
                if !memory.read(y, &mut path) {
                    return None;
                }
                let path: Vec<_> = path.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
                Some(crate::files::unix_file_name(drives, &path, 5).1?)
            };
            // 0480 的独立入口。旧底座不认识它时必须失败，不能误交队列。
            let path = if code == 14 {
                if x != 0 || file.is_some() {
                    return None;
                }
                None
            } else {
                let Some(path) = destination(file, id == 0 || x == 2, ask) else { return Some(u32::MAX) };
                path
            };
            let path = path.map(Output::new).transpose().ok()?;
            let mut all = open();
            let printer = all.get_mut(&handle)?;
            if printer.job.is_some() {
                return None;
            }
            printer.output = None;
            printer.job = Some(Job {
                stream: code == 14,
                raw: x == 1,
                path,
                bytes: vec![],
                failed: false,
                page: false,
                pages: vec![],
            });
            Some(NEXT.fetch_add(1, Ordering::Relaxed))
        }
        8 => {
            // WRITE
            let mut all = open();
            let job = all.get_mut(&handle)?.job.as_mut()?;
            if job.failed {
                return None;
            }
            let start = job.bytes.len();
            job.failed = true;
            if y as usize > MAX - start {
                return None;
            }
            job.bytes.try_reserve(y as usize).ok()?;
            job.bytes.resize(start + y as usize, 0);
            if y != 0 && !memory.read(x, &mut job.bytes[start..]) {
                return None;
            }
            job.failed = false;
            Some(1)
        }
        10 => {
            // 微软 AbortPrinter。0481 的 publish 在结束作业后还可能申请不到接 PDF 的内存。
            // 作业和待取的成品都要丢，留到放锁后再还内存。
            let (job, output) = {
                let mut all = open();
                let printer = all.get_mut(&handle)?;
                (printer.job.take(), printer.output.take())
            };
            (job.is_some() || output.is_some()).then_some(1)
        }
        9 | 15 => {
            // END
            let (id, m, job) = {
                let mut all = open();
                let printer = all.get_mut(&handle)?;
                (printer.index, printer.mode, printer.job.take()?)
            };
            if code == 15 && job.stream {
                let mut pdf = Vec::new();
                render_pdf(list.get(id)?, &job, |bytes| {
                    if bytes.len() > MAX || pdf.try_reserve_exact(bytes.len()).is_err() {
                        return None;
                    }
                    pdf.extend_from_slice(bytes);
                    Some(())
                })?;
                let size = pdf.len() as u32;
                open().get_mut(&handle)?.output = Some(pdf);
                return Some(size);
            }
            if code == 9 && !job.stream {
                finish(list.get(id)?, m, job, send)?
            } else {
                return None;
            }
            Some(1)
        }
        16 => {
            // IStream::Write 在 PE 侧，取出成品后才调用它，不持有作业锁。
            let pdf = open().get_mut(&handle)?.output.take()?;
            (y == pdf.len() as u64 && memory.write(x, &pdf)).then_some(1)
        }
        11 => {
            // PAGE
            let mut all = open();
            let printer = all.get_mut(&handle)?;
            let job = printer.job.as_mut()?;
            if job.page == (x != 0) {
                return None;
            }
            if x != 0 && !job.raw {
                if job.pages.len() >= 65536 {
                    job.failed = true;
                    return None;
                }
                let mut mode = printer.mode;
                if y != 0 || z != 0 {
                    if !(1..=1_000_000).contains(&y) || !(1..=1_000_000).contains(&z) {
                        job.failed = true;
                        return None;
                    }
                    mode.sheet = Some([y as i32, z as i32]);
                }
                job.pages.push(mode);
            }
            job.page = x != 0;
            Some(1)
        }
        12 => {
            // RESET
            let id = open().get(&handle)?.index;
            let m = mode(memory, list.get(id)?, x)?;
            open().get_mut(&handle)?.mode = m;
            Some(1)
        }
        // 补丁 0395，真 Windows print.c 的 form_*。只给虚拟设备，程序的两个缓冲区分别放名称和尺寸。
        13 if index == 0 => {
            let forms = device::pdf_forms();
            if y == 0 {
                return Some(forms.len() as u32);
            }
            let form = forms.get(x as usize)?;
            let mut name = [0; 128];
            wide(&form.label, &mut name);
            (memory.write(y, &name) && memory.write(z, form.size.map(i32::to_le_bytes).as_flattened()))
                .then_some(form.flags)
        }
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // DOC_INFO_1、EndDocPrinter。用替身选址，在开始作业和交付之间动文件。
    pub(crate) fn print_while(
        path: &std::path::Path,
        change: impl FnOnce() -> std::io::Result<()>,
    ) -> std::io::Result<Option<u32>> {
        let memory = crate::memory::ProgramMemory::new();
        let drives = crate::files::Drives::default();
        let list = device::catalog(false, |_, _| {});
        let call = |code, key, x, y| {
            let args: [u64; 6] = [key, x, y, 0, 0, 0];
            dispatch(&memory, &drives, code, args.as_ptr() as u64, &list, |_, _, _, _| false, || Some(path.to_owned()))
        };
        let h = u64::from(call(4, 0, 0, 0).ok_or(std::io::ErrorKind::Other)?);
        assert!(call(7, h, 1, 0).is_some());
        change()?;
        assert_eq!(call(8, h, b"private".as_ptr() as u64, 7), Some(1));
        let end = call(9, h, 0, 0);
        assert_eq!(call(6, h, 0, 0), Some(1));
        Ok(end)
    }

    #[test]
    fn print_folder_replaced_before_end() -> std::io::Result<()> {
        use std::fs;
        let root = std::env::temp_dir().join(format!("print-start-{}", std::process::id()));
        let dir = root.join("chosen");
        let moved = root.join("moved");
        fs::create_dir(&root)?;
        fs::create_dir(&dir)?;
        let path = dir.join("out.pdf");
        let end = print_while(&path, || {
            fs::rename(&dir, &moved)?;
            fs::create_dir(&dir)
        })?;
        let counts = (fs::read_dir(&dir)?.count(), fs::read_dir(&moved)?.count());
        fs::remove_dir_all(root)?;
        assert_eq!(counts, (0, 0));
        assert_eq!(end, None);
        Ok(())
    }

    // Apple openat(2)、renameatx_np(2)。写完前把父目录换成指向原处的链接，也不能继续覆盖。
    #[test]
    fn print_folder_linked_during_replace() -> std::io::Result<()> {
        use std::fs;
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("print-link-{}", std::process::id()));
        let dir = root.join("chosen");
        let moved = root.join("moved");
        fs::create_dir(&root)?;
        fs::create_dir(&dir)?;
        let path = dir.join("out.pdf");
        fs::write(&path, b"old")?;
        let result = save(path, |f| {
            f.write_all(b"new")?;
            fs::rename(&dir, &moved)?;
            std::os::unix::fs::symlink(&moved, &dir)
        });
        let kept = fs::read(moved.join("out.pdf"))?;
        let count = fs::read_dir(&moved)?.count();
        fs::remove_dir_all(root)?;
        assert!(result.is_err());
        assert_eq!(kept, b"old");
        assert_eq!(count, 1);
        Ok(())
    }

    // Apple NSFilePromiseProviderDelegate、unlinkat(2)。写到一半换目录，失败也只收原目录的稿。
    #[test]
    fn print_folder_moved_during_promise() -> std::io::Result<()> {
        use std::fs;
        use std::io::Write;
        for interrupted in [false, true] {
            let root = std::env::temp_dir().join(format!("print-promise-{}", std::process::id()));
            let dir = root.join("chosen");
            let moved = root.join("moved");
            fs::create_dir(&root)?;
            fs::create_dir(&dir)?;
            let mut other = None;
            let result = promise(dir.join("out.txt"), |f| {
                use std::os::unix::fs::MetadataExt;
                assert_eq!(f.metadata()?.mode() & 0o077, 0);
                f.write_all(b"partial")?;
                let name = fs::read_dir(&dir)?.next().ok_or(std::io::ErrorKind::NotFound)??.file_name();
                fs::rename(&dir, &moved)?;
                fs::create_dir(&dir)?;
                fs::write(dir.join(&name), b"other")?;
                other = Some(dir.join(name));
                if interrupted {
                    return Err(std::io::ErrorKind::Interrupted.into());
                }
                Ok(())
            });
            let kept = fs::read(other.ok_or(std::io::ErrorKind::NotFound)?)?;
            let counts = (fs::read_dir(&dir)?.count(), fs::read_dir(&moved)?.count());
            fs::remove_dir_all(root)?;
            assert!(result.is_err());
            assert_eq!(kept, b"other");
            assert_eq!(counts, (1, 0));
        }
        Ok(())
    }

    // Apple rename(2)、unlink(2)。写到一半临时稿被换走，不能发布或清掉同名的新文件。
    #[test]
    fn print_draft_changed() -> std::io::Result<()> {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("print-draft-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("out.pdf");
        for failed in [true, false] {
            let result = save(path.clone(), |_| {
                let draft = fs::read_dir(&dir)?.next().ok_or(std::io::ErrorKind::NotFound)??.path();
                fs::remove_file(&draft)?;
                fs::write(&draft, b"other")?;
                if failed {
                    return Err(std::io::ErrorKind::Interrupted.into());
                }
                Ok(())
            });
            assert!(result.is_err() && !path.exists() && fs::read_dir(&dir)?.count() == 1);
            for item in fs::read_dir(&dir)? {
                let draft = item?.path();
                assert_eq!(fs::read(&draft)?, b"other");
                fs::remove_file(draft)?;
            }
        }
        fs::remove_dir(dir)
    }

    // EndDocPrinter：选完输出路径到结束作业之间，不能覆盖后来出现的文件。
    #[test]
    fn print_target_during_job() -> std::io::Result<()> {
        let path = std::env::temp_dir().join(format!("print-job-{}.pdf", std::process::id()));
        let end = print_while(&path, || std::fs::write(&path, b"other"))?;
        assert_eq!(std::fs::read(&path)?, b"other");
        assert_eq!(end, None);
        std::fs::remove_file(path)
    }

    // 微软 CreateFileW 的 FILE_SHARE_DELETE。写临时稿期间有人放进同名文件，也不能把它当成旧稿。
    #[test]
    fn print_target_changed() -> std::io::Result<()> {
        use std::fs;
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("print-change-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("out.pdf");
        for old in [false, true] {
            if old {
                fs::write(&path, b"old")?;
            }
            let result = save(path.clone(), |f| {
                f.write_all(b"pdf")?;
                fs::write(dir.join("next"), b"other")?;
                fs::rename(dir.join("next"), &path)
            });
            assert_eq!(fs::read(&path)?, b"other");
            assert!(result.is_err());
            fs::remove_file(&path)?;
        }
        fs::remove_dir(dir)
    }

    #[test]
    fn print_target_in_use() -> Result<(), String> {
        use crate::files::{find_itself, open_existing, Drives};
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("print-busy-{}", std::process::id()));
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let drives = Drives::default();
        drives.set(b'C', dir.clone());
        let path = dir.join("out.pdf");
        std::fs::write(&path, b"old").map_err(|e| e.to_string())?;
        let name = base_nt::dos::FilePath {
            drive: b'C',
            parts: vec!["out.pdf".encode_utf16().collect()],
            must_be_folder: false,
        };
        let found = find_itself(&drives, &name).map_err(|e| format!("{e:?}"))?;
        let how = base_nt::file::Open {
            access: 0x12_0089,
            keeps_position: true,
            want: base_nt::file::Want::File,
            share: 1,
            mode: 0x20,
        };
        let held = open_existing(&found, how, false, false).map_err(|e| format!("{e:?}"))?.ok_or("没有打开")?;
        assert!(save(path.clone(), |f| f.write_all(b"pdf")).is_err());
        assert_eq!(std::fs::read(&path).map_err(|e| e.to_string())?, b"old");
        drop(held);
        save(path, |f| f.write_all(b"pdf")).map_err(|e| e.to_string())?;
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
    }

    // NSFilePromiseProviderDelegate：不能把半份交给访达。
    #[test]
    fn promise_never_exposes_half_a_file() -> std::io::Result<()> {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("given-file-{}", std::process::id()));
        promise(path.clone(), |f| {
            f.write_all(b"hello")?;
            assert!(!path.exists());
            Ok(())
        })?;
        assert!(promise(path.clone(), |f| f.write_all(b"bad")).is_err());
        assert_eq!(std::fs::read(&path)?, b"hello");
        std::fs::remove_file(path)
    }

    // 上层文件夹是个链接的（桌面挪到外接盘再链回来）照样存得进去，落在真位置上。
    #[test]
    fn a_folder_behind_a_link_is_fine() -> std::io::Result<()> {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("linked-folder-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("real"))?;
        std::os::unix::fs::symlink(dir.join("real"), dir.join("Desktop"))?;
        promise(dir.join("Desktop/a.txt"), |f| f.write_all(b"one"))?;
        save(dir.join("Desktop/b.pdf"), |f| f.write_all(b"two"))?;
        assert_eq!(std::fs::read(dir.join("real/a.txt"))?, b"one");
        assert_eq!(std::fs::read(dir.join("real/b.pdf"))?, b"two");
        std::fs::remove_dir_all(dir)
    }

    // EndDocPrinter：写到一半失败时，旧文件完整，新文件不出现。
    #[test]
    fn review_incomplete_output() -> std::io::Result<()> {
        use std::io::{Error, Write};
        let dir = std::env::temp_dir().join(format!("print-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let path = dir.join("out.pdf");
        let fail = |f: &mut std::fs::File| {
            f.write_all(b"%PDF")?;
            Err(Error::other("模拟写到一半失败"))
        };
        std::fs::write(&path, b"old")?;
        assert!(save(path.clone(), fail).is_err());
        assert_eq!(std::fs::read(&path)?, b"old");
        save(path.clone(), |f| f.write_all(b"new"))?;
        assert_eq!(std::fs::read(&path)?, b"new");
        std::fs::remove_file(&path)?;
        assert!(save(path, fail).is_err());
        std::fs::remove_dir(dir)
    }

    // [MS-EMF] Header、EOF 和 [MS-EMFSPOOL] EMRI_METAFILE_EXT。只在内存里画一张白纸。
    fn blank() -> Vec<u8> {
        let mut data = vec![0; 148];
        for (at, n) in [
            (0, 0x10000u32),
            (4, 16),
            (16, 12),
            (20, 108),
            (24, 1),
            (28, 88),
            (64, 0x464d4520),
            (68, 0x10000),
            (72, 108),
            (76, 2),
            (80, 1),
            (112, 14),
            (116, 20),
            (128, 20),
            (132, 13),
            (136, 8),
            (140, 116),
        ] {
            data[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        data
    }

    // 微软 CreateDocumentPackageTargetForPrintJob 的 jobOutputStream 排除面板和队列。
    #[test]
    fn package_stream() -> std::io::Result<()> {
        let memory = crate::memory::ProgramMemory::new();
        let drives = crate::files::Drives::default();
        let list = device::catalog(false, |_, _| {});
        let touched = std::cell::Cell::new(false);
        let call = |code, key, x, y, z| {
            let args: [u64; 6] = [key, x, y, z, 0, 0];
            dispatch(
                &memory,
                &drives,
                code,
                args.as_ptr() as u64,
                &list,
                |_, _, _, _| {
                    touched.set(true);
                    false
                },
                || {
                    touched.set(true);
                    None
                },
            )
        };
        let h = u64::from(call(4, 0, 0, 0, 0).ok_or(std::io::ErrorKind::Other)?);
        for (end, abort) in [(10, false), (9, false), (15, false), (15, true)] {
            assert!(call(14, h, 0, 0, 0).is_some());
            assert_eq!(call(11, h, 1, 25400, 12700), Some(1));
            let data = blank();
            assert_eq!(call(8, h, data.as_ptr() as u64, data.len() as u64, 0), Some(1));
            assert_eq!(call(11, h, 0, 0, 0), Some(1));
            let n = call(end, h, 0, 0, 0);
            if end == 15 {
                let n = n.ok_or(std::io::ErrorKind::Other)? as usize;
                // 0481 的 publish 在 malloc 失败时调用 AbortPrinter，此后不再取成品。
                let mut pdf = vec![0u8; n];
                if abort {
                    assert_eq!(call(10, h, 0, 0, 0), Some(1));
                    assert_eq!(call(16, h, pdf.as_mut_ptr() as u64, n as u64, 0), None);
                } else {
                    assert_eq!(call(16, h, pdf.as_mut_ptr() as u64, n as u64, 0), Some(1));
                    assert!(pdf.starts_with(b"%PDF"));
                }
            } else {
                assert_eq!(n, (end == 10).then_some(1));
            }
            assert_eq!(call(16, h, 0, 0, 0), None);
        }
        // 0480、0481：整份页数、单次写入超限都不能交出半份。失败也能取消。
        assert!(call(14, h, 0, 0, 0).is_some());
        for _ in 0..65536 {
            assert_eq!(call(11, h, 1, 25400, 12700), Some(1));
            assert_eq!(call(11, h, 0, 0, 0), Some(1));
        }
        assert_eq!(call(11, h, 1, 25400, 12700), None);
        assert_eq!(call(10, h, 0, 0, 0), Some(1));
        assert!(call(14, h, 0, 0, 0).is_some());
        assert_eq!(call(8, h, 0, MAX as u64 + 1, 0), None);
        assert_eq!(call(10, h, 0, 0, 0), Some(1));
        // 第二页在页尾被截断，转换器不能交出第一页。
        assert!(call(14, h, 0, 0, 0).is_some());
        let data = blank();
        for (width, height, chunk) in [(25400, 12700, &data[..]), (12700, 25400, &data[16..data.len() - 1])] {
            assert_eq!(call(11, h, 1, width, height), Some(1));
            assert_eq!(call(8, h, chunk.as_ptr() as u64, chunk.len() as u64, 0), Some(1));
            assert_eq!(call(11, h, 0, 0, 0), Some(1));
        }
        assert_eq!(call(15, h, 0, 0, 0), None);
        assert_eq!(call(16, h, 0, 0, 0), None);
        assert!(!touched.get());
        assert_eq!(call(6, h, 0, 0, 0), Some(1));
        Ok(())
    }

    fn converted(data: &[u8]) -> bool {
        let d = device::fake_queue();
        let m = d.caps().default;
        let job = Job {
            stream: false,
            raw: false,
            path: None,
            bytes: data.into(),
            failed: false,
            page: false,
            pages: vec![m],
        };
        finish(&d, m, job, |_, _, pdf, _| pdf.starts_with(b"%PDF")).is_some()
    }

    // Apple getrusage：单独跑，量空白页和一张 2048 方图的进程峰值，单位字节。
    #[test]
    #[ignore]
    fn review_pdf_memory() {
        let peak = || unsafe {
            let mut usage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &mut usage);
            usage.ru_maxrss
        };
        let d = device::fake_queue();
        let m = d.caps().default;
        let run = |data: Vec<u8>, pages: usize| {
            let job = Job {
                stream: false,
                raw: false,
                path: None,
                bytes: data,
                failed: false,
                page: false,
                pages: vec![m; pages],
            };
            assert!(finish(&d, m, job, |_, _, pdf, _| {
                println!("pages={pages} pdf={} peak={}", pdf.len(), peak());
                true
            })
            .is_some());
        };
        run(blank(), 1);
        let mut data = blank();
        for _ in 1..512 {
            data.extend_from_slice(&blank()[16..]);
        }
        run(data, 512);
        let mut data = blank();
        let size = 2048 * 2048 * 4;
        let mut image = vec![0u8; 120 + size];
        for (at, n) in [
            (0, 81),
            (4, 120 + size),
            (40, 2048),
            (44, 2048),
            (48, 80),
            (52, 40),
            (56, 120),
            (60, size),
            (68, 0xcc0020),
            (72, 2048),
            (76, 2048),
            (80, 40),
            (84, 2048),
            (88, 2048),
            (92, 0x200001),
        ] {
            image[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes());
        }
        let mut seed = 77u32;
        for b in &mut image[120..] {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (seed >> 24) as u8;
        }
        data.splice(112..112, image);
        for at in [20, 72, 140 + size + 120] {
            let n = if at == 20 || at == 72 { 108 } else { 116 };
            data[at..at + 4].copy_from_slice(&((n + size + 120) as u32).to_le_bytes());
        }
        data[76] = 3;
        run(data, 1);
    }

    #[test]
    fn review_emf_counts() {
        let mut data = blank();
        assert!(converted(&data));
        data[76] = 3;
        assert!(!converted(&data));
    }

    #[test]
    fn review_page_backlink() {
        let mut data = blank();
        data[147] = 1;
        assert!(!converted(&data));
    }

    #[test]
    fn review_emf_offsets() {
        let mut data = blank();
        data[84] = 2;
        data[88] = 4;
        assert!(!converted(&data));
    }

    #[test]
    fn review_palette_offset() {
        let mut data = blank();
        data[120] = 1;
        data[124] = 8;
        assert!(!converted(&data));
    }

    #[test]
    pub(crate) fn spool_calls() {
        // 假队列从 OpenPrinter 到 EndDocPrinter 都走同一份调用表。失败或取消后一字节也不能送。
        let memory = crate::memory::ProgramMemory::new();
        let drives = crate::files::Drives::default();
        let mut list = device::catalog(false, |_, _| {});
        list.push(device::fake_queue());
        let sent = std::cell::Cell::new(0);
        let f = |code, key, x, y| {
            let args: [u64; 6] = [key, x, y, 0, 0, 0];
            dispatch(
                &memory,
                &drives,
                code,
                args.as_ptr() as u64,
                &list,
                |queue, raw, bytes, opts| {
                    assert!(OPEN.try_lock().is_ok());
                    assert_eq!(queue, c"test");
                    assert!(raw && opts.is_empty());
                    assert_eq!(bytes, [0, 27, 255, 0, 27]);
                    sent.set(sent.get() + 1);
                    true
                },
                || None,
            )
        };
        assert_eq!(f(0, 0, 0, 0), Some(2));
        let pdf = u64::from(f(4, 0, 0, 0).unwrap());
        assert_eq!(f(7, pdf, 0, 0), Some(u32::MAX));
        assert_eq!(f(9, pdf, 0, 0), None);
        assert_eq!(f(6, pdf, 0, 0), Some(1));
        let h = u64::from(f(4, 1, 0, 0).unwrap());
        let data = [0u8, 27, 255];
        let at = data.as_ptr() as u64;
        assert_eq!(f(8, h, at, 3), None);
        // EndDocPrinter：有数据、没开始任何一页，不能送队列。
        assert!(f(7, h, 0, 0).is_some());
        assert_eq!(f(8, h, at, 3), Some(1));
        assert_eq!(f(9, h, 0, 0), None);
        assert_eq!(sent.get(), 0);
        assert!(f(7, h, 1, 0).is_some());
        assert_eq!(f(8, h, at, 3), Some(1));
        assert_eq!(f(10, h, 0, 0), Some(1));
        assert_eq!(sent.get(), 0);
        assert!(f(7, h, 1, 0).is_some());
        assert_eq!(f(8, h, at, MAX as u64 + 1), None);
        assert_eq!(f(8, h, at, 3), None);
        assert_eq!(f(9, h, 0, 0), None);
        assert_eq!(sent.get(), 0);
        assert!(f(7, h, 1, 0).is_some());
        assert_eq!(f(8, h, at, 3), Some(1));
        assert_eq!(f(8, h, at, 2), Some(1));
        assert_eq!(f(9, h, 0, 0), Some(1));
        assert_eq!(f(9, h, 0, 0), None);
        assert_eq!(sent.get(), 1);
        assert_eq!(f(6, h, 0, 0), Some(1));
    }
    #[test]
    fn cancel_and_raw() {
        assert_eq!(destination(None, true, || None), None);
        let file = PathBuf::from("one.pdf");
        assert_eq!(destination(Some(file.clone()), true, || None), Some(Some(file)));
        let d = device::fake_queue();
        let mut m = d.caps().default;
        m.copies = 3;
        m.sides = 3;
        m.orientation = 2;
        let opts = options(&d, m).unwrap();
        for (k, v) in [
            ("copies", "3"),
            ("sides", "two-sided-short-edge"),
            ("media", "iso_a4_210x297mm"),
            ("orientation-requested", "4"),
        ] {
            assert!(opts.contains(&(k, v.into())))
        }
        let job = Job {
            stream: false,
            raw: true,
            path: None,
            bytes: vec![0, 27, 255],
            failed: false,
            page: false,
            pages: vec![],
        };
        assert_eq!(
            finish(&d, m, job, |n, raw, b, opts| raw && n == c"test" && b == [0, 27, 255] && opts.is_empty()),
            Some(())
        )
    }
}
