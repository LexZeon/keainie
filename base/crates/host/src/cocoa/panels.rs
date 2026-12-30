// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple NSSavePanel.beginWithCompletionHandler。排队以后 Windows 线程可以继续取消息。
//! 结束通知记下宿主路径和选中的原件，查盘符、写程序内存仍在原线程。
use crate::calls::file_drop::Original;
use crate::texts::say;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::PathBuf;
use std::sync::{atomic::AtomicBool, Arc};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc::Sender,
};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(crate) struct Request {
    pub flags: u32,
    pub index: u32,
    pub title: String,
    pub initial: String,
    pub name: String,
    pub ext: String,
    pub prompt: String,
    pub drive: String,
    pub filters: Vec<(String, String)>,
}

pub(crate) struct Choice {
    pub index: u32,
    pub paths: Vec<PathBuf>,
    originals: Vec<Original>,
}

impl Choice {
    // ADR 0350。面板答完到程序取结果之间还会派消息。多选逐件记，不能只认路径。
    pub(crate) fn new(index: u32, paths: Vec<PathBuf>) -> Option<Self> {
        if !(1..=1024).contains(&paths.len()) {
            return None;
        }
        let originals = paths.iter().map(|p| Original::for_panel(p)).collect::<Option<_>>()?;
        Some(Self { index, paths, originals })
    }

    pub(crate) fn unchanged(&self) -> bool {
        self.paths.iter().map(|p| Original::for_panel(p)).eq(self.originals.iter().copied().map(Some))
    }

    pub(crate) fn originals(&self) -> &[Original] {
        &self.originals
    }
}

type Answer = Sender<Option<Choice>>;
type Done = unsafe extern "C" fn(*mut c_void, u32, *const *const c_char, usize);
unsafe extern "C" {
    pub(super) fn keainie_panel_active() -> bool;
    fn keainie_panel(
        token: u64,
        flags: u32,
        index: u32,
        strings: *const *const c_char,
        count: usize,
        rtl: bool,
        done: Done,
        context: *mut c_void,
    );
    fn keainie_cancel_panel(token: u64);
}

unsafe extern "C" fn done(context: *mut c_void, index: u32, names: *const *const c_char, count: usize) {
    // 安全：begin 的完成块只调一次。字符串归 NSURL，回去前抄完。
    let send = unsafe { Box::from_raw(context.cast::<Answer>()) };
    let choice = if names.is_null() || !(1..=1024).contains(&count) {
        None
    } else {
        let names = unsafe { std::slice::from_raw_parts(names, count) };
        names
            .iter()
            .map(|&p| {
                if p.is_null() {
                    return None;
                }
                Some(PathBuf::from(unsafe { CStr::from_ptr(p) }.to_str().ok()?))
            })
            .collect::<Option<_>>()
            .and_then(|paths| Choice::new(index, paths))
    };
    let _ = send.send(choice);
}

// ADR 0350。只给还在等主线程接单的请求限时，用户挑文件的时间不限。
pub(crate) struct Ticket {
    token: u64,
    waiting: Arc<AtomicBool>,
    until: Instant,
}

impl Ticket {
    pub(crate) fn expired(&self) -> bool {
        Instant::now() >= self.until && self.waiting.swap(false, Ordering::AcqRel)
    }
    pub(crate) fn cancel(self) {
        self.waiting.store(false, Ordering::Release);
        crate::main_thread::later(move || {
            // 安全：只取消同一次选择。旧主人消失不影响下一次。
            unsafe { keainie_cancel_panel(self.token) }
        });
    }
}

pub(crate) fn start(req: Request, send: Answer) -> Option<Ticket> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    let count = req.filters.len();
    let mut strings = vec![
        req.title,
        req.initial,
        req.name,
        req.ext,
        req.prompt,
        req.drive,
        say!("base.panel.drive"),
        say!("base.panel.save"),
        say!("base.panel.name"),
        say!("base.panel.share"),
        say!("base.panel.unavailable"),
    ];
    strings.extend(req.filters.into_iter().flat_map(|(name, ext)| [name, ext]));
    let strings = strings.into_iter().map(CString::new).collect::<Result<Vec<_>, _>>().ok()?;
    let waiting = Arc::new(AtomicBool::new(true));
    let ticket = Ticket { token, waiting: waiting.clone(), until: Instant::now() + Duration::from_secs(5) };
    crate::main_thread::later(move || {
        if !waiting.swap(false, Ordering::AcqRel) {
            return;
        }
        super::on_main(move |r| {
            let pointers: Vec<_> = strings.iter().map(|s| s.as_ptr()).collect();
            // 安全：主线程。字符串在返回前转成 NSString。只有答复通道留给完成块。
            unsafe {
                super::launch(r, false);
                keainie_panel(
                    token,
                    req.flags,
                    req.index,
                    pointers.as_ptr(),
                    count,
                    crate::texts::rtl(),
                    done,
                    Box::into_raw(Box::new(send)).cast(),
                );
            }
        });
    })
    .then_some(ticket)
}

// Apple NSSavePanel.beginWithCompletionHandler。直接调完成通知，不打开面板。
// 排队后才换稿，接收端不能把后来占名的文件当成答复时的原件。
#[test]
fn queued_panel_answer() -> Result<(), Box<dyn std::error::Error>> {
    use std::fs;
    use std::os::unix::ffi::OsStrExt;

    let root = std::env::temp_dir().canonicalize()?.join(format!("panel-queue-{}", std::process::id()));
    fs::create_dir(&root)?;
    let path = root.join("稿.txt");
    let name = CString::new(path.as_os_str().as_bytes())?;
    let (tx, rx) = std::sync::mpsc::channel::<Option<Choice>>();
    // 安全：和 start 一样，通知接手发送端。字符串和指针数组在返回前一直有效。
    unsafe { done(Box::into_raw(Box::new(tx)).cast(), 2, [name.as_ptr()].as_ptr(), 1) };
    fs::write(&path, b"late")?;
    let choice = rx.recv()?.ok_or("没收到面板答复")?;
    let changed = !choice.unchanged();
    fs::remove_dir_all(root)?;
    assert_eq!(choice.index, 2);
    assert_eq!(choice.paths, [path]);
    assert!(changed);
    Ok(())
}

// 不用打开系统窗口就能核对 panels.m 真正交给 NSView 的位置。
#[test]
fn mirrored_controls() {
    #[repr(C)]
    struct Row {
        drive_x: f64,
        drive_width: f64,
        types_x: f64,
        types_width: f64,
    }
    unsafe extern "C" {
        fn keainie_panel_row(rtl: bool, fitting: f64) -> Row;
    }
    for (fitting, width) in [(68., 140.), (181.5, 182.), (500., 240.)] {
        // 安全：只算坐标，按值返回四个 double。
        let [left, right] = unsafe { [false, true].map(|rtl| keainie_panel_row(rtl, fitting)) };
        assert_eq!((left.drive_x, right.types_x), (0., 0.));
        assert_eq!((left.drive_width, right.drive_width), (width, width));
        assert_eq!(left.types_width, right.types_width);
        assert_eq!(left.types_x + left.types_width, 440.);
        assert_eq!(right.drive_x + right.drive_width, 440.);
        assert_eq!(left.types_x - left.drive_width, 5.);
        assert_eq!(right.drive_x - right.types_width, 5.);
    }
}
