// SPDX-License-Identifier: LGPL-2.1-or-later
//! 文档「RegisterDragDrop」「IDropTarget」、Wine 的 ole32/ole2.c 和 user32/clipboard.c。
//! AppKit 要同步答光标，但只有取消息的 Windows 线程能回到 user32。用一条线程串起同一进程的
//! 拖放（user32 只存一个 dnd_data_object），交给登记窗口的线程做。主线程照常接摆窗口的活。

pub(crate) mod content;
pub(in crate::calls) mod outgoing;
pub(super) mod paths;
pub(super) use paths::windows_can_open;
pub(crate) use paths::Original;

use super::*;
use crate::callback::user_callback;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

thread_local! {
    // NSDraggingInfo 回调这时的 NSEvent.modifierFlags。只对收件线程、这次回调有效。
    static MODIFIERS: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

// ADR 0272。没人临时提供修饰键时，GetAsyncKeyState 省掉一次线程局部变量查询。
// 只需看得见本线程自己的加减，别的线程即使也在拖放，键值仍只从本线程取。
static OVERRIDES: AtomicUsize = AtomicUsize::new(0);

fn with_modifiers<R>(keys: Option<u32>, call: impl FnOnce() -> R) -> R {
    let before = MODIFIERS.replace(keys);
    if keys.is_some() {
        OVERRIDES.fetch_add(1, Ordering::Relaxed);
    }
    let result = call();
    MODIFIERS.set(before);
    if keys.is_some() {
        OVERRIDES.fetch_sub(1, Ordering::Relaxed);
    }
    result
}

pub(super) fn modifier(vk: u8) -> Option<u16> {
    // 文档「IDropTarget::DragOver」的 grfKeyState；Option 对应 VK_MENU（ADR 0272）。
    let mask = match vk {
        0x10 => 4,
        0x11 => 8,
        0x12 => 32,
        _ => return None,
    };
    if OVERRIDES.load(Ordering::Relaxed) == 0 {
        return None;
    }
    Some(if MODIFIERS.get()? & mask != 0 { 0x8000 } else { 0 })
}

#[derive(Clone)]
pub(crate) struct Files {
    pub at: (i32, i32),
    pub paths: Vec<PathBuf>,
    pub content: Option<Arc<content::Content>>,
    pub window: Option<usize>,
    pub allowed: u32,
    pub keys: Option<u32>,
    pub release: bool,
}

struct Request {
    files: Option<Files>,
    answer: mpsc::Sender<u32>,
    until: Instant,
}

type Begin = Box<dyn Fn(mpsc::Receiver<Request>) + Send + Sync>;
static BEGIN: OnceLock<Begin> = OnceLock::new();

#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
pub(crate) fn start<H: Host<File = crate::files::MacFile>, P: ThisProcess>(calls: &Arc<Calls<H, P>>)
where
    Calls<H, P>: Send + Sync + 'static,
{
    let weak = Arc::downgrade(calls);
    let _ = BEGIN.set(Box::new(move |incoming| {
        let mut last = None;
        for request in incoming {
            let Some(calls) = weak.upgrade() else { break };
            let effect = calls.route_drag(&mut last, request.files, request.until);
            let _ = request.answer.send(effect);
        }
    }));
}

/// None 是拖走。台子和 AppKit 都在这里等，超时不许放。
pub(crate) fn ask(files: Option<Files>) -> u32 {
    static SEND: OnceLock<Option<mpsc::Sender<Request>>> = OnceLock::new();
    let Some(begin) = BEGIN.get() else { return 0 };
    let Some(send) = SEND.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("keainie-drag".into()).spawn(move || begin(rx)).ok().map(|_| tx)
    }) else {
        return 0;
    };
    let until = Instant::now() + Duration::from_secs(2);
    let (answer, rx) = mpsc::channel();
    let _ = send.send(Request { files, answer, until });
    loop {
        match rx.recv_timeout(Duration::from_millis(2)) {
            Ok(effect) => return effect,
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < until => crate::main_thread::serve_drag(),
            _ => return 0,
        }
    }
}

#[derive(Default)]
pub(super) struct Bridge {
    next: AtomicU64,
    pending: Mutex<Option<Job>>,
}

struct Job {
    id: u64,
    work: Option<Work>,
    answer: mpsc::Sender<u32>,
    until: Instant,
}

#[derive(Clone, Copy, PartialEq)]
struct Target {
    thread: u64,
    hwnd: u32,
    registration: u64,
}

struct Work {
    target: Target,
    files: Files,
    plan: Arc<paths::Plan>,
    first: bool,
}

// Wine user_main.c 的 kernel_callback_table（0 起），win32u/clipboard.c 的 drag_drop_call。
// wow64 也从 64 位这一套开始，参数里 HWND 是 8 字节。
const ENTER: u32 = 20;
const LEAVE: u32 = 21;
const DRAG: u32 = 22;
const DROP: u32 = 23;
const POST: u32 = 24;
pub(super) const WM_DROPFILES: u32 = 0x0233;

/// Wine 的 User32DragDropPost（0070）：在收件线程 GlobalAlloc、PostMessageW，句柄由 DragFinish 放。
pub(super) fn post_files(hwnd: u64, data: &[u8]) -> bool {
    let Ok(size) = u32::try_from(data.len()) else { return false };
    let mut block = hwnd.to_le_bytes().to_vec();
    block.extend(size.to_le_bytes());
    block.extend(data);
    matches!(user_callback(POST, &block), Ok((0, _)))
}

fn effect(id: u32, block: &[u8]) -> u32 {
    match user_callback(id, block) {
        Ok((0, bytes)) => bytes.as_ref().try_into().map(u32::from_le_bytes).unwrap_or(0),
        _ => 0,
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 文档「WM_DROPFILES」「DROPFILES」：进程间通道的线程不能回调，先验完整块，
    /// 只把字节排给目标线程。这里没有 Mac 路径，不改盘符，也不碰正在进行的访达拖放。
    pub(super) fn receive_files(&self, a: &Arguments) -> Status {
        let Some(hwnd) = self.windows.full(a.get(0)) else { return Status(0) };
        let Some(thread) = self.windows.with(hwnd.into(), |w| w.thread) else { return Status(0) };
        if !(20..=base_nt::remote::LARGEST).contains(&a.get(3)) {
            return Status(0);
        }
        let mut data = vec![0; a.get(3) as usize];
        if !self.memory.read(a.get(2), &mut data) {
            return Status(0);
        }
        let queued = self
            .queues
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(&thread)
            .is_some_and(|q| q.queue_drop(hwnd, data));
        if queued {
            self.notify_queue(thread);
        }
        Status(queued.into())
    }

    // Wine 的 RegisterDragDrop 把封送后的接口放在这个属性里。只查有没有，不碰程序的指针。
    // 文档「DragAcceptFiles」：WS_EX_ACCEPTFILES 是 0x10，沿途先记住最近的一扇。
    fn target(&self, files: &Files) -> Option<Target> {
        let (x, y) = files.at;
        let leaf = self.window_under(x, y)?;
        if !self.takes_mouse(leaf) {
            return None;
        }
        if let Some(mac) = files.window {
            let top = self.windows.root(leaf.into())?;
            if !self.cocoa.lock().unwrap_or_else(PoisonError::into_inner).get(&top)?.is(mac) {
                return None;
            }
        }
        let atom = self.atoms.find(&"WineMarshalledDropTarget".encode_utf16().collect::<Vec<_>>()).ok();
        let mut hwnd = leaf;
        let mut fallback = None;
        // 和 Windows::root 一样，窗口树变动时也只往上找 64 层。
        for _ in 0..64 {
            if hwnd == 0 {
                break;
            }
            let (thread, parent, registration, accept) = self.windows.with(hwnd.into(), |w| {
                let registration = w.props.iter().find(|p| Some(p.0) == atom).map_or(0, |p| p.1);
                (w.thread, w.parent, registration, w.ex_style & 0x10 != 0)
            })?;
            let t = Target { thread, hwnd, registration };
            if t.registration != 0 {
                return Some(t);
            }
            if accept && fallback.is_none() {
                fallback = Some(t)
            }
            hwnd = parent;
        }
        fallback
    }

    fn route_drag(&self, last: &mut Option<(Target, Arc<paths::Plan>)>, files: Option<Files>, until: Instant) -> u32 {
        let next = files.filter(|_| Instant::now() < until).and_then(|files| {
            let target = self.target(&files)?;
            let plan = if let Some(content) = &files.content {
                if content.promise && content.received.is_none() {
                    // NSFilePromiseReceiver 要在松手以后才知道真实文件名。先记住目标，
                    // 收到后再查，不能投给后来挪到这里的窗口。
                    if files.release {
                        content.target.get_or_init(|| target);
                    }
                    Some(Arc::new(paths::Plan::default()))
                } else {
                    if content.target.get().is_some_and(|t| *t != target) {
                        return None;
                    }
                    content.plan(&self.drives, &files.paths)
                }
            } else {
                paths::Plan::new(&self.drives, &files.paths).map(Arc::new)
            }
            .or_else(|| {
                if files.release {
                    diagnostic!("底座：拖入的文件不存在、名字不能用于 Windows 或没有可用盘符，整批不收");
                }
                None
            })?;
            Some(((target, plan), files))
        });
        let first = last.as_ref() != next.as_ref().map(|(t, _)| t);
        if first {
            if let Some((old, _)) = last.take() {
                self.send_drag(old.thread, None, until);
            }
        }
        let Some(((target, plan), files)) = next else { return 0 };
        let thread = target.thread;
        if files.content.as_ref().is_some_and(|c| c.promise && c.received.is_none()) {
            return files.allowed & 1;
        }
        let keep = target.registration != 0 && !files.release;
        let current = keep.then(|| (target, plan.clone()));
        let result = self.send_drag(thread, Some(Work { target, files, plan, first }), until);
        *last = if result.is_some() { current } else { None };
        result.unwrap_or_default()
    }

    fn send_drag(&self, thread: u64, work: Option<Work>, until: Instant) -> Option<u32> {
        let id = self.drag.next.fetch_add(1, Ordering::Relaxed);
        let (answer, rx) = mpsc::channel();
        let pending = || self.drag.pending.lock().unwrap_or_else(PoisonError::into_inner);
        *pending() = Some(Job { id, work, answer, until });
        self.push_event(thread, base_nt::queue::Event::Drag(id));
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(value) => Some(value),
            Err(_) => {
                // 没开始的撤回；已经进了程序的等它回来再接下一件，不能同时改 user32 的同一个对象。
                let taken = pending().take();
                if taken.is_none() {
                    let _ = rx.recv();
                }
                None
            }
        }
    }

    pub(super) fn drag_here(&self, id: u64) {
        let job = self.drag.pending.lock().unwrap_or_else(PoisonError::into_inner).take_if(|j| j.id == id);
        let Some(job) = job else { return };
        let value = match job.work {
            Some(w)
                if Instant::now() < job.until
                    && self.target(&w.files) == Some(w.target)
                    && self.owns(w.target.hwnd) =>
            {
                self.perform_drag(w, job.until)
            }
            _ => {
                let _ = user_callback(LEAVE, &[]);
                0
            }
        };
        let _ = job.answer.send(value);
    }

    fn perform_drag(&self, w: Work, until: Instant) -> u32 {
        let Work { target, files, plan, first } = w;
        // 进来的是后备像素，和鼠标一样到接收窗口才换（文档「WM_DROPFILES」「IDropTarget::DragEnter」的点跟窗口的 DPI 走）
        let (x, y) = self.window_point(target.hwnd, files.at);
        let hwnd = u64::from(target.hwnd);
        let Some(client) = self.windows.with(hwnd, |w| w.client) else { return 0 };
        let mut data = vec![];
        if !plan.names.is_empty() {
            data = base_nt::clipboard::convert::to_drop(&plan.names);
            position(&mut data, client, (x, y));
        }
        let content = files.content.as_deref();
        let mut saved = content.and_then(|c| c.received.clone());
        let mut commit = || {
            if !plan.commit(&self.drives) {
                return false;
            }
            if files.paths.is_empty() && !data.is_empty() {
                saved = content.and_then(content::Content::save);
                if saved.is_none() {
                    return false;
                }
            }
            // 真机 dragreal：只有 OLE 已经拿到的承诺副本允许提前换稿。
            saved.as_ref().is_none_or(|folder| {
                if target.registration != 0 && !files.paths.is_empty() {
                    folder.after_enter()
                } else {
                    folder.intact()
                }
            })
        };
        if target.registration == 0 {
            if data.is_empty() || files.allowed & 1 == 0 {
                return 0;
            }
            if !files.release {
                return 1;
            }
            if Instant::now() >= until || !commit() || !post_files(hwnd, &data) {
                return 0;
            }
            if let Some(folder) = saved {
                content::keep(folder);
            }
            return 1;
        }
        if first {
            let entry = content::entries(&data, content, |name| self.named_format(name));
            // IDropTarget::DragEnter 第一次交名字前，复查从接齐到排队期间有没有换稿。
            if entry.is_empty()
                || content.and_then(|c| c.received.as_ref()).is_some_and(|folder| !folder.intact())
                || !matches!(user_callback(ENTER, &entry), Ok((0, _)))
            {
                return 0;
            }
        }
        let mut block = [0; 24];
        block[..8].copy_from_slice(&hwnd.to_le_bytes());
        block[8..12].copy_from_slice(&x.to_le_bytes());
        block[12..16].copy_from_slice(&y.to_le_bytes());
        block[16..20].copy_from_slice(&files.allowed.to_le_bytes());
        // Wine 补丁 0070 通过 GetAsyncKeyState 问修饰键，台子直接看共用的键盘。
        let result = with_modifiers(files.keys, || {
            // Wine 的 drag_drop_drag 首次只问 DragEnter，下一次才记 DragOver 的效果。直接松手也要问齐。
            if first {
                effect(DRAG, &block);
            }
            let accepted = effect(DRAG, &block) & files.allowed;
            if !files.release {
                return accepted;
            }
            if accepted == 0 || Instant::now() >= until || self.target(&files) != Some(target) || !commit() {
                let _ = user_callback(LEAVE, &[]);
                return 0;
            }
            effect(DROP, &hwnd.to_le_bytes()) & files.allowed
        });
        if files.release && result != 0 {
            if let Some(folder) = saved {
                content::keep(folder);
            }
        }
        result
    }
}

fn position(data: &mut [u8], client: base_nt::metrics::Rect, (x, y): (i32, i32)) {
    // 文档「DROPFILES」：客户区外 fNC 为真，点从屏幕量；客户区里从接收窗口的客户区量。
    let outside = x < client.left || x >= client.right || y < client.top || y >= client.bottom;
    let (cx, cy) = if outside { (x, y) } else { (x.wrapping_sub(client.left), y.wrapping_sub(client.top)) };
    data[4..8].copy_from_slice(&cx.to_le_bytes());
    data[8..12].copy_from_slice(&cy.to_le_bytes());
    data[12] = u8::from(outside);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_or_screen() {
        let client = base_nt::metrics::Rect { left: -20, top: 40, right: 90, bottom: 60 };
        let mut data = base_nt::clipboard::convert::to_drop(&[r"C:".to_string()]);
        position(&mut data, client, (-9, 45));
        assert_eq!(&data[4..20], &[11, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        position(&mut data, client, (-9, 60));
        assert_eq!(&data[4..20], &[247, 255, 255, 255, 60, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
    }

    #[test]
    fn modifiers_are_local_to_the_drag() {
        assert_eq!(modifier(0x11), None);
        with_modifiers(Some(4 | 32), || {
            assert_eq!(modifier(0x10), Some(0x8000));
            assert_eq!(modifier(0x11), Some(0));
            assert_eq!(modifier(0x12), Some(0x8000));
            assert_eq!(modifier(0x41), None);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    assert_eq!(modifier(0x10), None);
                    with_modifiers(Some(8), || assert_eq!(modifier(0x11), Some(0x8000)));
                    assert_eq!(modifier(0x11), None);
                });
                with_modifiers(None, || assert_eq!(modifier(0x10), None));
                with_modifiers(Some(0), || assert_eq!(modifier(0x10), Some(0)));
            });
            assert_eq!(modifier(0x10), Some(0x8000));
        });
        assert_eq!(modifier(0x10), None);
    }
}
