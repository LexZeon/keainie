// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0350。微软 OPENFILENAME、FILEOPENDIALOGOPTIONS。Windows 线程取消息，
//! Mac 主线程只交选择结果。两次请求之间不留指向程序内存的指针。
use super::{clipboard, file_drop::paths, Calls, Host, ThisProcess};
use crate::cocoa::panels::{self, Choice, Request};
use crate::files::{self, Drives};
use base_nt::Memory;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

pub(super) const MESSAGE: u32 = 0x4b50_4e4c;
const OPEN: u32 = 1;
const SAVE: u32 = 2;
const FOLDER: u32 = 3;
const MULTI: u32 = 4;
const OVERWRITE: u32 = 8;
const STRICT: u32 = 128;
const WRITABLE: u32 = 256;
const MUST_EXIST: u32 = 16;
const LIMIT: usize = 1048576;
const PATH_LIMIT: usize = 32768;

fn folder(drives: &Drives, name: &str) -> Option<String> {
    if !paths::windows_can_open(name) {
        return None;
    }
    let file = clipboard::dos_path(name.encode_utf16())?;
    let found = files::find(drives, &file).ok()?;
    (found.folder && !found.read_only).then(|| found.path.into_os_string().into_string().ok())?
}

// 微软「Naming Files, Paths, and Namespaces」。文件名不能把附属输入框变成路径。
// 只接能用后缀表达的过滤器，复杂的通配交还 Windows。
fn parse(drives: &Drives, flags: u32, index: u32, units: &[u16]) -> Option<Request> {
    let mut parts = units.strip_suffix(&[0])?.split(|x| *x == 0).map(String::from_utf16);
    let title = parts.next()?.ok()?;
    let mut dir = parts.next()?.ok()?;
    let filename = parts.next()?.ok()?;
    let ext = parts.next()?.ok()?;
    let prompt = parts.next()?.ok()?;
    let name = if let Some((parent, leaf)) = filename.rsplit_once('\\') {
        if !paths::windows_can_open(&filename) {
            return None;
        }
        dir = format!("{parent}\\");
        leaf.to_owned()
    } else {
        filename
    };
    if flags & !511 != 0
        || flags & 3 == 0
        || (flags & 3 == SAVE && flags & MULTI != 0)
        || (!name.is_empty() && !paths::valid(&name))
        || (!ext.is_empty() && !paths::valid(&ext))
    {
        return None;
    }
    let initial = if dir.is_empty() { dir } else { folder(drives, &dir)? };
    let mut filters = vec![];
    while let Some(label) = parts.next() {
        let mut extensions = vec![];
        let mut all = false;
        for part in parts.next()?.ok()?.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            if matches!(part, "*" | "*.*") {
                all = true;
                continue;
            }
            let suffix = part.strip_prefix("*.")?;
            if !paths::valid(suffix) {
                return None;
            }
            extensions.push(suffix.to_string());
        }
        if filters.len() >= 256 || (!all && extensions.is_empty()) {
            return None;
        }
        filters.push((label.ok()?, if all { String::new() } else { extensions.join(";") }));
    }
    let index = if filters.is_empty() { 0 } else { index.clamp(1, filters.len() as u32) };
    Some(Request { flags, index, title, initial, name, ext, prompt, drive: folder(drives, r"C:\")?, filters })
}

// ADR 0327。另存的新文件还没有文件号。只让已有的父目录参与同一套预检和提交，
// 绝不为了查盘符创建空文件。别名、包和云端状态还由 NSURL 查一次。
fn selected(drives: &Drives, flags: u32, choice: &Choice) -> Option<Vec<String>> {
    let files = &choice.paths;
    if files.len() > 1 && flags & MULTI == 0 {
        return None;
    }
    let kind = flags & 3;
    for path in files {
        if !path.is_absolute() || path.parent()?.canonicalize().ok()? != path.parent()? {
            return None;
        }
        // ADR 0340、0350。所选目录本身可能成为盘根，交给程序的目录名由 Plan 分盘后查。
        // 打开和另存的文件名一定会出现在盘内，建盘前就要查。
        if kind != FOLDER && !paths::valid(path.file_name()?.to_str()?) {
            return None;
        }
        match path.symlink_metadata() {
            Ok(m) if (kind == FOLDER && m.is_dir()) || (kind != FOLDER && m.is_file()) => {
                if flags & WRITABLE != 0 && m.permissions().readonly() {
                    return None;
                }
            }
            Err(e) if kind == SAVE && flags & MUST_EXIST == 0 && e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return None,
        }
        if path.ancestors().any(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|s| ["app", "pages"].iter().any(|ext| s.eq_ignore_ascii_case(ext)))
                && p.is_dir()
        }) {
            return None;
        }
    }
    // ADR 0350。打开文件和选目录与拖入一样，建盘前查已有盘，建盘后再逐项顺查。
    if kind != SAVE {
        let plan = paths::Plan::for_panel(drives, files, choice.originals())?;
        return (plan.names.iter().all(|n| n.encode_utf16().count() < PATH_LIMIT) && plan.commit(drives))
            .then_some(plan.names);
    }
    // NtQueryAttributesFile/other_case_sensitive。另存为还要认只读挂载和不存在的末段。
    // 分大小写的卷上 Windows 可能把新名字认成已有的文件。核对最终落点，不试写。
    let path = files.first()?;
    let original = paths::Original::Folder(choice.originals().first()?.shared());
    let plan = paths::Plan::for_panel(drives, &[path.parent()?.to_path_buf()], &[original])?;
    let name = format!("{}\\{}", plan.names.first()?.trim_end_matches('\\'), path.file_name()?.to_str()?);
    if name.encode_utf16().count() >= PATH_LIMIT
        || !paths::windows_can_open(&name)
        || !choice.unchanged()
        || !plan.map_drives(drives)
        || drives.windows_path(path)? != name
    {
        return None;
    }
    let dos = clipboard::dos_path(name.encode_utf16())?;
    match files::locate_itself(drives, &dos).ok()? {
        files::Place::Found(found) if !found.symlink && !found.read_only => {
            if found.path.canonicalize().ok()? != path.canonicalize().ok()? {
                return None;
            }
        }
        files::Place::Missing { folder, name, dangling: false, read_only: false, .. }
            if flags & MUST_EXIST == 0 && folder.canonicalize().ok()?.join(name.as_str()) == *path => {}
        _ => return None,
    }
    choice.unchanged().then_some(vec![name])
}

struct Pending {
    request: Request,
    answer: Receiver<Option<Choice>>,
    ticket: Option<panels::Ticket>,
}

thread_local! {
    static CURRENT: RefCell<Option<Pending>> = const { RefCell::new(None) };
    static SCRIPT: RefCell<Option<std::vec::IntoIter<String>>> = const { RefCell::new(None) };
}

// ADR 0336、0350。TerminateThread 会直接跳出，主线程还可能一直停在 park，
// 等不到 kp_show 再查一次，也不能指望线程局部变量析构。
#[cfg(target_arch = "x86_64")]
pub(super) fn thread_leaves() {
    if let Some(ticket) = CURRENT.take().and_then(|pending| pending.ticket) {
        ticket.cancel();
    }
}

// 替身每行一次选择，制表符分项，可在行首给从 1 起的过滤器编号。用完一律取消。
fn scripted(req: &Request, line: &str) -> Option<Choice> {
    let mut parts = line.trim_start_matches('+').split('\t').peekable();
    let index = if let Ok(i) = parts.peek()?.parse::<u32>() {
        parts.next();
        i
    } else {
        req.index
    };
    let mut paths = vec![];
    for name in parts {
        let mut path = PathBuf::from(name);
        if !path.is_absolute() {
            return None;
        }
        if req.flags & 3 == SAVE && path.extension().is_none() && !req.ext.is_empty() {
            path.set_extension(&req.ext);
        }
        if req.flags & OVERWRITE != 0 && req.flags & 3 == SAVE && path.exists() && !line.starts_with('+') {
            return None;
        }
        paths.push(path);
    }
    Choice::new(index, paths)
}

fn begin(request: Request) -> Option<Pending> {
    let (tx, answer) = std::sync::mpsc::channel();
    let ticket = if let Some(script) = std::env::var_os("KEAINIE_BASE_PANEL_TEST") {
        let choice = SCRIPT
            .with_borrow_mut(|slot| {
                slot.get_or_insert_with(|| {
                    script.to_string_lossy().lines().map(str::to_owned).collect::<Vec<_>>().into_iter()
                })
                .next()
            })
            .and_then(|line| scripted(&request, &line));
        tx.send(choice).ok()?;
        None
    } else {
        if cfg!(test) || std::env::var_os("KEAINIE_BASE_HEADLESS").is_some() {
            return None;
        }
        Some(panels::start(request.clone(), tx)?)
    };
    Some(Pending { request, answer, ticket })
}

fn finish(drives: &Drives, req: &Request, choice: Choice) -> Option<(u32, Vec<u8>)> {
    if !req.filters.is_empty() {
        let (_, filter) = req.filters.get(choice.index.checked_sub(1)? as usize)?;
        if !filter.is_empty() && (req.flags & 3 == OPEN || req.flags & STRICT != 0) {
            for file in &choice.paths {
                let name = file.file_name()?.to_str()?.to_lowercase();
                if !filter.split(';').any(|s| name.ends_with(&format!(".{}", s.to_lowercase()))) {
                    return None;
                }
            }
        }
    }
    let names = selected(drives, req.flags, &choice)?;
    let mut bytes = vec![];
    for name in names {
        bytes.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    bytes.extend([0, 0]);
    Some((choice.index, bytes))
}

impl<H: Host<File = files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn file_panel(&self, at: u64, size: u64) -> Option<()> {
        let mut h = [0u8; 40];
        if size != 40 || !self.memory.read(at, &mut h) {
            return None;
        }
        let word = |n: usize| u32::from_le_bytes(h.as_chunks::<4>().0[n]);
        let ptr = |n: usize| u64::from_le_bytes(h.as_chunks::<8>().0[n]);
        let reply = at.checked_add(4)?;
        let status = |n: u32| self.memory.write(reply, &n.to_le_bytes()).then_some(());
        match word(0) {
            0 => {
                // 无窗口且没有替身，连初始目录也不查。
                if (cfg!(test) || std::env::var_os("KEAINIE_BASE_HEADLESS").is_some())
                    && std::env::var_os("KEAINIE_BASE_PANEL_TEST").is_none()
                {
                    return None;
                }
                if CURRENT.with_borrow(Option::is_some) || word(4) as usize > LIMIT {
                    return None;
                }
                let data = self.program_bytes(ptr(3), word(4) as usize * 2)?;
                let units: Vec<_> = data.as_chunks::<2>().0.iter().map(|v| u16::from_le_bytes(*v)).collect();
                let req = parse(&self.drives, word(2), word(3), &units)?;
                let pending = begin(req)?;
                if status(1).is_none() {
                    if let Some(ticket) = pending.ticket {
                        ticket.cancel();
                    }
                    return None;
                }
                CURRENT.set(Some(pending));
                Some(())
            }
            1 | 2 => {
                let pending = CURRENT.take()?;
                if word(0) == 2 || pending.ticket.as_ref().is_some_and(panels::Ticket::expired) {
                    if let Some(ticket) = pending.ticket {
                        ticket.cancel();
                    }
                    return status(2);
                }
                match pending.answer.try_recv() {
                    Err(TryRecvError::Empty) => {
                        CURRENT.set(Some(pending));
                        status(1)
                    }
                    Ok(Some(choice)) => {
                        let Some((index, bytes)) = finish(&self.drives, &pending.request, choice) else {
                            return status(2);
                        };
                        if bytes.len() / 2 > word(5) as usize
                            || !self.memory.write(ptr(4), &bytes)
                            || !self.memory.write(at.checked_add(12)?, &index.to_le_bytes())
                        {
                            return status(2);
                        }
                        status(3)
                    }
                    _ => status(2),
                }
            }
            _ => None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::objects::tests::{Alone, TestHost};
    use paths::fixture;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;
    use std::{fs, os::unix::fs::symlink};

    fn select_now(drives: &Drives, flags: u32, paths: &[PathBuf]) -> Option<Vec<String>> {
        selected(drives, flags, &Choice::new(1, paths.to_vec())?)
    }

    #[test]
    fn panel_paths() -> std::io::Result<()> {
        let c = std::env::temp_dir().join(format!("panel-{}", std::process::id()));
        fs::create_dir(&c)?;
        let c = c.canonicalize()?;
        let drives = Drives::default();
        drives.set(b'C', c.clone());
        let dir = c.join("中文😀");
        fs::create_dir(&dir)?;
        let new = dir.join("a.txt");
        assert_eq!(select_now(&drives, 2, std::slice::from_ref(&new)), Some(vec![r"C:\中文😀\a.txt".into()]));
        assert!(!new.exists());
        assert!(select_now(&drives, 1, std::slice::from_ref(&new)).is_none());
        fs::write(&new, [])?;
        assert_eq!(select_now(&drives, 3, std::slice::from_ref(&dir)), Some(vec![r"C:\中文😀".into()]));
        let link = c.join("link");
        symlink(&new, &link)?;
        assert!(select_now(&drives, 1, &[link]).is_none());
        assert!(select_now(&drives, 1, &[new.clone(), new.clone()]).is_none());
        assert!(select_now(&drives, 5, &[new.clone(), new]).is_some());
        fs::remove_dir_all(c)
    }

    fn input(dir: &str, name: &str) -> Vec<u16> {
        ["标题", dir, name, "txt", "", "文稿", "*.txt;*.CSV", "全部", "*.*"]
            .iter()
            .flat_map(|s| s.encode_utf16().chain([0]))
            .collect()
    }

    // ADR 0350、Apple NSSavePanel.beginWithCompletionHandler。面板已答，程序仍在派消息。
    // 保存新稿和确认覆盖都只认答复时的对象，不能把同名的另一份交给程序覆盖。
    #[test]
    fn save_while_answer_waits() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("panel-save-{}", std::process::id()));
        fs::create_dir(&root)?;
        let drives = Drives::default();
        drives.set(b'C', root.clone());
        let req = parse(&drives, SAVE | OVERWRITE, 1, &input("", "")).ok_or("保存")?;
        let file = root.join("稿.txt");
        let take = |choice| finish(&drives, &req, choice).is_some();
        let new = scripted(&req, root.join("稿").to_str().ok_or("路径")?).ok_or("新建")?;
        fs::write(&file, b"first")?;
        let occupied = take(new);
        let confirmed = format!("+{}", file.display());
        let replace = scripted(&req, &confirmed).ok_or("替换")?;
        let removed = scripted(&req, &confirmed).ok_or("移走")?;
        fs::rename(&file, root.join("old"))?;
        let gone = take(removed);
        fs::write(&file, b"other")?;
        let changed = take(replace);
        let again = take(scripted(&req, &confirmed).ok_or("重选")?);
        let kept = fs::read(&file)?;
        fs::remove_dir_all(root)?;
        assert_eq!((occupied, gone, changed, again), (false, false, false, true));
        assert_eq!(kept, b"other");
        Ok(())
    }

    // Apple stat(2)、rename(2)。多选中只换最后一份也要整批取消。
    #[test]
    fn open_while_answer_waits() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("panel-open-{}", std::process::id()));
        let dir = root.join("资料");
        fs::create_dir_all(&dir)?;
        let drives = Drives::default();
        drives.set(b'C', root.clone());
        let open = parse(&drives, OPEN | MULTI, 1, &input("", "")).ok_or("打开")?;
        let folder = parse(&drives, FOLDER, 1, &input("", "")).ok_or("目录")?;
        let first = dir.join("a.txt");
        let last = dir.join("b.txt");
        fs::write(&first, b"first")?;
        fs::write(&last, b"last")?;
        let batch = format!("{}\t{}", first.display(), last.display());
        let edited = scripted(&open, &batch).ok_or("编辑")?;
        let changed = scripted(&open, &batch).ok_or("换稿")?;
        fs::write(&first, b"edit")?;
        let edited = finish(&drives, &open, edited).is_some();
        fs::rename(&last, root.join("old"))?;
        fs::write(&last, b"mine")?;
        let changed = finish(&drives, &open, changed).is_some();
        let selected_dir = scripted(&folder, dir.to_str().ok_or("路径")?).ok_or("选目录")?;
        let save = parse(&drives, SAVE, 1, &input("", "")).ok_or("保存")?;
        let new = scripted(&save, dir.join("new").to_str().ok_or("路径")?).ok_or("新建")?;
        fs::rename(&dir, root.join("moved"))?;
        fs::create_dir(&dir)?;
        let swapped = finish(&drives, &folder, selected_dir).is_some();
        let redirected = finish(&drives, &save, new).is_some();
        fs::remove_dir_all(root)?;
        assert_eq!((edited, changed, swapped, redirected), (true, false, false, false));
        Ok(())
    }

    // ADR 0350、NtQueryAttributesFile/other_case_sensitive。盘内挂载会遮住同名的 Mac 目录。
    #[test]
    fn panel_must_reach_the_selected_file() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().canonicalize()?.join(format!("panel-shadow-{}", std::process::id()));
        fs::create_dir(&root)?;
        let picked = root.join("c/windows/system32");
        let other = root.join("system");
        fs::create_dir_all(&picked)?;
        fs::create_dir(&other)?;
        let drives = Drives::default();
        drives.set(b'C', root.join("c"));
        drives.mount_read_only(b'C', r"windows\system32", other.clone());
        let new = picked.join("note.txt");
        fs::write(other.join("note.txt"), b"old")?;
        let save = parse(&drives, SAVE | OVERWRITE, 1, &input("", "")).ok_or("保存")?;
        let choice = scripted(&save, new.to_str().ok_or("路径")?).ok_or("替身")?;
        let answer = finish(&drives, &save, choice);
        fs::write(&new, b"picked")?;
        // ADR 0350。挂载挡住的项在准备盘符时就得认出来，不能等同批别的目录都共享完。
        let actual = other.join("note.txt");
        let prepared = [&new, &picked, &actual, &other].map(|p| {
            paths::Original::for_panel(p)
                .and_then(|o| paths::Plan::for_panel(&drives, std::slice::from_ref(p), &[o]))
                .is_some()
        });
        let mounted = select_now(&drives, OPEN, std::slice::from_ref(&actual));
        let readonly = select_now(&drives, SAVE, &[actual]);
        let open = select_now(&drives, OPEN, &[new]);
        fs::remove_dir_all(root)?;
        assert_eq!((answer, open, readonly), (None, None, None));
        assert_eq!(mounted, Some(vec![r"C:\windows\system32\note.txt".into()]));
        assert_eq!(prepared, [false, false, true, true]);
        Ok(())
    }

    type TestCalls = Calls<TestHost, Alone>;

    fn send(calls: &TestCalls, h: &mut [u64; 5]) -> u32 {
        use crate::calls::Arguments;
        calls.post_message(&Arguments::over(&[0, MESSAGE.into(), h.as_mut_ptr() as u64, 40])).0
    }

    // Apple NSSavePanel.beginWithCompletionHandler。让完成通知先停在发送端，不靠计时碰运气。
    fn waiting(calls: &TestCalls) -> Result<std::sync::mpsc::Sender<Option<Choice>>, &'static str> {
        let request = parse(&calls.drives, OPEN, 1, &input("", "")).ok_or("打开")?;
        let (send, answer) = std::sync::mpsc::channel();
        CURRENT.set(Some(Pending { request, answer, ticket: None }));
        Ok(send)
    }

    // ADR 0350。主人取消时主线程还没交出选择。旧面板晚到的答复不能交给下一次请求。
    #[test]
    fn cancel_before_completion() -> Result<(), Box<dyn std::error::Error>> {
        let calls = TestCalls::new(Alone, crate::pages::MacPages::without_low());
        calls.drives.set(b'C', std::env::temp_dir());
        let old = waiting(&calls)?;
        let mut h = [1, 0, 0, 0, 0];
        assert_eq!(send(&calls, &mut h), 1);
        assert_eq!(h[0] >> 32, 1);
        h[0] = 2;
        assert_eq!(send(&calls, &mut h), 1);
        assert_eq!(h[0] >> 32, 2);
        assert!(CURRENT.with_borrow(Option::is_none));
        let next = waiting(&calls)?;
        assert!(old.send(None).is_err());
        h[0] = 1;
        assert_eq!(send(&calls, &mut h), 1);
        assert_eq!(h[0] >> 32, 1);
        drop(next);
        assert_eq!(send(&calls, &mut h), 1);
        assert_eq!(h[0] >> 32, 2);
        assert!(CURRENT.with_borrow(Option::is_none));
        Ok(())
    }

    // ADR 0336、0350。调用方被终止时不会再经过 kp_show 的取消分支。
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn leaving_discards_an_uncollected_choice() -> Result<(), Box<dyn std::error::Error>> {
        let calls = TestCalls::new(Alone, crate::pages::MacPages::without_low());
        calls.drives.set(b'C', std::env::temp_dir());
        let send = waiting(&calls)?;
        calls.thread_leaves();
        assert!(CURRENT.take().is_none());
        assert!(send.send(None).is_err());
        Ok(())
    }

    #[test]
    fn filter_initial_default_and_long_name() -> Result<(), Box<dyn std::error::Error>> {
        let c = std::env::temp_dir().join(format!("panel-filter-{}", std::process::id()));
        fs::create_dir(&c)?;
        let c = c.canonicalize()?;
        let drives = Drives::default();
        drives.set(b'C', c.clone());
        let dir = c.join("资料");
        fs::create_dir(&dir)?;
        let req = parse(&drives, 1, 1, &input("", r"C:\资料\报表.csv")).ok_or("参数")?;
        assert_eq!(req.name, "报表.csv");
        assert_eq!(req.title, "标题");
        assert_eq!(PathBuf::from(&req.initial), dir);
        assert!(parse(&drives, 1, 1, &input("::{virtual}", "")).is_none());
        assert!(parse(&drives, 1, 1, &input("", r"..\x")).is_none());
        assert!(parse(&drives, 1, 1, &[0, 0, 0, 0, 0, 0]).is_none());
        let file = dir.join("报表.csv");
        fs::write(&file, [])?;
        let pick = |req: &Request, line: &str| finish(&drives, req, scripted(req, line)?);
        assert!(pick(&req, file.to_str().ok_or("路径")?).is_some());
        let other = dir.join("无后缀");
        fs::write(&other, [])?;
        assert!(pick(&req, other.to_str().ok_or("路径")?).is_none());
        assert!(pick(&req, &format!("2\t{}", other.display())).is_some());
        let save = parse(&drives, 10, 1, &input(r"C:\资料", "新建")).ok_or("保存")?;
        let path = dir.join("新建");
        let (_, out) = pick(&save, path.to_str().ok_or("路径")?).ok_or("后缀")?;
        assert_eq!(out, "C:\\资料\\新建.txt\0\0".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
        fs::write(path.with_extension("txt"), [])?;
        assert!(pick(&save, path.to_str().ok_or("路径")?).is_none());
        assert!(pick(&save, &format!("+{}", path.display())).is_some());
        assert!(select_now(&drives, 18, &[dir.join("不存在")]).is_none());
        for suffix in ["app", "pages"] {
            let package = dir.join(format!("包.{suffix}"));
            fs::create_dir(&package)?;
            assert!(select_now(&drives, 3, &[package]).is_none());
        }
        let long = dir.join("a".repeat(160)).join("b".repeat(155));
        fs::create_dir_all(&long)?;
        let file = long.join("😀.txt");
        fs::write(&file, [])?;
        assert!(pick(&req, file.to_str().ok_or("路径")?).is_some_and(|(_, out)| out.len() > 600));
        fs::remove_dir_all(c)?;
        Ok(())
    }

    // ADR 0350。只量已有盘里核对选择的时间，不等界面。
    #[test]
    #[ignore = "手动量面板选择"]
    fn panel_selection_cost() -> std::io::Result<()> {
        let c = std::env::temp_dir().canonicalize()?.join(format!("panel-cost-{}", std::process::id()));
        fs::create_dir(&c)?;
        let drives = Drives::default();
        drives.set(b'C', c.clone());
        let batch = [c.join("a.txt"), c.join("图.txt")];
        for file in &batch {
            fs::write(file, [])?;
        }
        for (flags, paths) in [(OPEN | MULTI, &batch[..]), (SAVE, &batch[..1])] {
            let mut samples = [0; 7];
            for sample in &mut samples {
                let start = std::time::Instant::now();
                for _ in 0..500 {
                    assert!(select_now(&drives, flags, paths).is_some());
                }
                *sample = start.elapsed().as_nanos() / 500;
            }
            samples.sort_unstable();
            println!("面板 {flags}（纳秒）{samples:?}");
        }
        fs::remove_dir_all(c)
    }

    #[test]
    fn no_panel_without_script() {
        if std::env::var_os("KEAINIE_BASE_PANEL_TEST").is_some() {
            return;
        }
        let req = Request {
            flags: OPEN,
            index: 0,
            title: String::new(),
            initial: String::new(),
            name: String::new(),
            ext: String::new(),
            prompt: String::new(),
            drive: String::new(),
            filters: vec![],
        };
        assert!(begin(req).is_none());
    }

    // ADR 0350、补丁 0435。替身已回报后，主人仍能放弃结果。选好后才发现缓冲不够，
    // 盘符要留着。两种情况都不能把名字或新过滤器编号写回程序。
    enum Reply {
        Abort,
        Cancel,
        Short(&'static str),
        Pick(u32, &'static str),
    }

    // 把替身输入和要查的结果排在一起。后面只列本次应增加的盘，旧盘（包括断链）每步都查。
    struct Step {
        line: String,
        flags: u32,
        reply: Reply,
        add: Option<(&'static str, &'static str)>,
    }

    fn steps(root: &std::path::Path) -> Vec<Step> {
        use Reply::*;
        let root = root.display();
        let file = format!("{root}/picked/a.txt");
        let doc = format!("{root}/saved/原稿😀");
        let save = SAVE | OVERWRITE;
        let original = r"U:\原稿😀.txt";
        vec![
            Step { line: file.clone(), flags: OPEN, reply: Abort, add: None },
            // ADR 0350。挂载遮住的原件不能选，混选的另一项也不能分盘。换成挂载里的文件就能交付。
            Step {
                line: format!("{file}\t{root}/managed/base/drive_c/docs/a.txt"),
                flags: OPEN | MULTI,
                reply: Cancel,
                add: None,
            },
            Step {
                line: format!("{root}/managed/base/drive_c/docs\t{root}/elsewhere/目录"),
                flags: FOLDER | MULTI,
                reply: Cancel,
                add: None,
            },
            // 第二项已不存在，不能只交第一项，或先把它的目录共享出去。
            Step { line: format!("{file}\t{root}/picked/missing.txt"), flags: OPEN | MULTI, reply: Cancel, add: None },
            Step {
                line: format!("{file}\t{root}/mounted/a.txt"),
                flags: OPEN | MULTI,
                reply: Pick(1, "X:\\a.txt\0C:\\docs\\a.txt"),
                add: Some(("x:", "picked")),
            },
            Step {
                line: format!("{file}\t{root}/picked/中文😀.csv"),
                flags: OPEN | MULTI,
                reply: Pick(1, "X:\\a.txt\0X:\\中文😀.csv"),
                add: None,
            },
            Step {
                line: format!("{root}/elsewhere/目录"),
                flags: FOLDER,
                reply: Pick(1, r"W:\"),
                add: Some(("w:", "elsewhere/目录")),
            },
            Step { line: format!("{root}/new/新"), flags: SAVE | MUST_EXIST, reply: Cancel, add: None },
            Step {
                line: format!("{root}/new/新"),
                flags: SAVE,
                reply: Pick(1, r"V:\新.txt"),
                add: Some(("v:", "new")),
            },
            // 先补 .txt 才看得见同名原稿。拒绝替换、同意后主人取消，都不能共享 saved。
            Step { line: format!("2\t{doc}"), flags: save, reply: Cancel, add: None },
            Step { line: format!("+2\t{doc}"), flags: save, reply: Abort, add: None },
            Step { line: format!("+2\t{doc}"), flags: save, reply: Short(original), add: Some(("u:", "saved")) },
            Step { line: format!("+2\t{doc}"), flags: save, reply: Pick(2, original), add: None },
            // ADR 0327、0350。后选的工程目录已包含第一项，沿用同一盘，返回仍按原顺序。
            Step {
                line: format!("{root}/project/子目录\t{root}/project"),
                flags: FOLDER | MULTI,
                reply: Pick(1, "T:\\子目录\0T:\\"),
                add: Some(("t:", "project")),
            },
            // ADR 0340、0350。文件名会交给程序，选作盘根的目录名不会。另存时不试写。
            Step { line: format!("{root}/打开?/坏?.txt"), flags: OPEN, reply: Cancel, add: None },
            Step { line: format!("{root}/保存:/坏?"), flags: SAVE, reply: Cancel, add: None },
            Step {
                line: format!("{root}/打开?/稿.txt"),
                flags: OPEN,
                reply: Pick(1, r"S:\稿.txt"),
                add: Some(("s:", "打开?")),
            },
            Step {
                line: format!("{root}/保存:/新稿"),
                flags: SAVE,
                reply: Pick(1, r"R:\新稿.txt"),
                add: Some(("r:", "保存:")),
            },
            Step {
                line: format!("{root}/素材*"), flags: FOLDER, reply: Pick(1, r"Q:\"), add: Some(("q:", "素材*"))
            },
            Step { line: format!("{root}/素材*"), flags: FOLDER, reply: Pick(1, r"Q:\"), add: None },
            Step { line: "cancel".into(), flags: OPEN, reply: Cancel, add: None },
        ]
    }

    // 按 0435 的 40 字节头走 PostMessageW。实际给足空间并预填非零值，能看出少写一个零、
    // 短答写了一半、或把 UTF-16 单元数当成字节数。再次取结果不能重放上一次选择。
    fn ask(calls: &TestCalls, step: &Step) {
        let units = input("", "");
        let mut out = [0xa55au16; 128];
        let mut expected = out;
        let mut capacity = out.len();
        let (status, index) = match step.reply {
            Reply::Pick(index, paths) => {
                let text: Vec<_> = paths.encode_utf16().chain([0, 0]).collect();
                capacity = text.len();
                expected[..capacity].copy_from_slice(&text);
                (3, index)
            }
            Reply::Short(path) => {
                capacity = path.encode_utf16().count() + 1;
                (2, 1)
            }
            Reply::Abort | Reply::Cancel => (2, 1),
        };
        let mut h = [
            0u64,
            u64::from(step.flags) | (1 << 32),
            units.len() as u64 | ((capacity as u64) << 32),
            units.as_ptr() as u64,
            out.as_mut_ptr() as u64,
        ];
        assert_eq!(send(calls, &mut h), 1);
        assert_eq!(h[0], 1 << 32);
        assert_eq!(out, [0xa55a; 128]);
        h[0] = if matches!(step.reply, Reply::Abort) { 2 } else { 1 };
        assert_eq!(send(calls, &mut h), 1);
        assert_eq!((h[0] >> 32, h[1] >> 32), (status, u64::from(index)), "{}", step.line);
        assert_eq!(out, expected, "{}", step.line);
        h[0] = 1;
        assert_eq!(send(calls, &mut h), 0);
    }

    // ADR 0327、0350、补丁 0435。已建的 Y 留下，X 刚被占，不再建 W。
    // 核对第一个答复没写路径和过滤器编号，重选才把完整的 UTF-16 文件表交回去。
    #[test]
    fn panel_write_conflict() -> fixture::Result {
        fn batch(root: &Path) -> String {
            let root = root.display();
            format!("2\t{root}/甲/一.txt\t{root}/乙/二.txt\t{root}/丙/三.txt")
        }
        fixture::run(
            "calls::panels::tests::panel_write_conflict",
            Some(|root| {
                let line = batch(root);
                format!("{line}\n{line}")
            }),
            |root, c, links| {
                let calls = TestCalls::new(Alone, crate::pages::MacPages::without_low());
                calls.drives.give(c.to_owned(), links.to_owned());
                for (dir, file) in [("甲", "一.txt"), ("乙", "二.txt"), ("丙", "三.txt"), ("别处", "二.txt")] {
                    fs::create_dir(root.join(dir))?;
                    fs::write(root.join(dir).join(file), dir)?;
                }
                let mut step = Step { line: batch(root), flags: OPEN | MULTI, reply: Reply::Cancel, add: None };
                fixture::reserve_at_write(b'X', &root.join("别处"));
                ask(&calls, &step);
                assert_eq!(fs::read_dir(links)?.count(), 2);
                assert_eq!(fs::read_link(links.join("y:"))?, root.join("甲"));
                assert_eq!(fs::read_link(links.join("x:"))?, root.join("别处"));
                let id = links.join("y:").symlink_metadata()?.ino();
                step.reply = Reply::Pick(2, "Y:\\一.txt\0W:\\二.txt\0V:\\三.txt");
                ask(&calls, &step);
                assert_eq!(fs::read_dir(links)?.count(), 4);
                assert_eq!(links.join("y:").symlink_metadata()?.ino(), id);
                for (name, dir) in [("y:", "甲"), ("x:", "别处"), ("w:", "乙"), ("v:", "丙")] {
                    assert_eq!(fs::read_link(links.join(name))?, root.join(dir));
                }
                assert_eq!(fs::read_to_string(links.join("x:/二.txt"))?, "别处");
                assert_eq!(fs::read_to_string(links.join("w:/二.txt"))?, "乙");
                println!("面板第二盘占号，首次取消，重选 Y W V，X 原件保留");
                Ok(())
            },
        )
    }

    #[test]
    fn panel_sequence() -> fixture::Result {
        fixture::run(
            "calls::panels::tests::panel_sequence",
            Some(|root| steps(root).into_iter().map(|step| step.line).collect::<Vec<_>>().join("\n")),
            sequence,
        )
    }

    fn sequence(root: &Path, c: &Path, links: &Path) -> fixture::Result {
        for dir in ["picked", "elsewhere", "elsewhere/目录", "new", "saved"] {
            fs::create_dir(root.join(dir))?;
        }
        fs::create_dir_all(root.join("project/子目录"))?;
        for dir in ["打开?", "保存:", "素材*"] {
            fs::create_dir(root.join(dir))?;
        }
        fs::write(root.join("打开?/坏?.txt"), b"bad")?;
        fs::write(root.join("打开?/稿.txt"), b"picked")?;
        fs::write(root.join("picked/a.txt"), b"a")?;
        fs::write(root.join("picked/中文😀.csv"), b"b")?;
        let original = root.join("saved/原稿😀.txt");
        fs::write(&original, b"original")?;
        symlink(root.join("gone"), links.join("y:"))?;
        let calls = TestCalls::new(Alone, crate::pages::MacPages::without_low());
        let mounted = root.join("mounted");
        for path in [c.join("docs"), mounted.clone()] {
            fs::create_dir(&path)?;
            fs::write(path.join("a.txt"), [])?;
        }
        calls.drives.give(c.to_owned(), links.to_owned());
        calls.drives.mount_read_only(b'C', "docs", mounted);
        let dir = root.join("picked");
        let folder = root.join("elsewhere/目录");
        // ADR 0350、Apple link(2)。第二件硬链接到同名新目录，两处都不能共享。
        let open = parse(&calls.drives, OPEN | MULTI, 1, &input("", "")).ok_or("打开")?;
        let first = folder.join("first.txt");
        fs::write(&first, b"first")?;
        let path = dir.join("a.txt");
        let batch = format!("{}\t{}", first.display(), path.display());
        let choice = scripted(&open, &batch).ok_or("选择")?;
        let save = parse(&calls.drives, SAVE | OVERWRITE, 1, &input("", "")).ok_or("保存")?;
        let new = dir.join("new.txt");
        let vacant = scripted(&save, new.to_str().ok_or("路径")?).ok_or("空名")?;
        fs::write(&new, b"mine")?;
        assert!(finish(&calls.drives, &save, vacant).is_none());
        assert_eq!(fs::read_dir(links)?.count(), 1);
        let old = root.join("old");
        fs::rename(&dir, &old)?;
        fs::create_dir(&dir)?;
        fs::hard_link(old.join("a.txt"), &path)?;
        fs::write(dir.join("private"), b"mine")?;
        let delivered = finish(&calls.drives, &open, choice).is_some();
        assert_eq!((delivered, fs::read_dir(links)?.count()), (false, 1));
        fs::rename(&dir, root.join("exchanged"))?;
        fs::rename(&old, &dir)?;

        let mut drives = vec![("y:", "gone")];
        for step in steps(root) {
            ask(&calls, &step);
            drives.extend(step.add);
            assert_eq!(fs::read_dir(links)?.count(), drives.len(), "{}", step.line);
            for (name, path) in &drives {
                assert_eq!(fs::read_link(links.join(name))?, root.join(path));
            }
            assert_eq!(fs::read(&original)?, b"original");
            assert_eq!(fs::read_dir(root.join("saved"))?.count(), 1);
            assert_eq!(fs::read_dir(root.join("new"))?.count(), 0);
            assert_eq!(fs::read_dir(root.join("保存:"))?.count(), 0);
        }
        Ok(())
    }
}
