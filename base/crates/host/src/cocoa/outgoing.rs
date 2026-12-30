// SPDX-License-Identifier: LGPL-2.1-or-later
//! AppKit NSDraggingSession、NSDraggingSource、NSFilePromiseProviderDelegate。
//! 只在真实左键拖出本进程时接管。文件承诺的路径只从系统给的 NSURL 取。
use super::*;
use std::path::PathBuf;
use std::sync::mpsc;

#[derive(Default)]
pub(crate) struct Offer {
    pub paths: Vec<PathBuf>,
    pub names: Vec<(String, Option<u64>)>,
    pub data: Vec<(&'static str, Vec<u8>)>,
}
pub(crate) struct Writer {
    pub index: usize,
    pub file: std::fs::File,
    pub answer: mpsc::Sender<bool>,
}
pub(crate) enum Notice {
    Finished(bool),
    Write(Writer),
}

unsafe extern "C" {
    fn keainie_drag_event(event: Id);
    fn keainie_held() -> bool;
    fn keainie_begin(
        paths: Id,
        names: Id,
        formats: Id,
        token: *mut c_void,
        end: extern "C" fn(*mut c_void, bool, Point),
        write: extern "C" fn(*mut c_void, usize, *const c_char) -> bool,
        release: extern "C" fn(*mut c_void),
    ) -> bool;
    fn keainie_finish();
}

pub(super) unsafe fn event(event: Id) {
    keainie_drag_event(event)
}

unsafe fn ready(r: &Runtime) -> bool {
    if !keainie_held() {
        return false;
    }
    let at = send::<extern "C" fn(Id, Id) -> Point>(r)(class(r, c"NSEvent"), sel(r, c"mouseLocation"));
    !ours_at(r, at)
}

pub(crate) fn outside() -> bool {
    on_main(|r| unsafe { ready(r) }).unwrap_or(false)
}

pub(crate) fn begin(offer: Offer) -> Option<mpsc::Receiver<Notice>> {
    if offer.paths.is_empty() && offer.names.is_empty() && offer.data.is_empty() {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    // 安全：主线程上建的字典、数组由 drag.m 复制或持有；token 交给源，析构时归还。
    let began = on_main(move |r| unsafe {
        if !ready(r) {
            return false;
        }
        let array = || object(r, class(r, c"NSMutableArray"), c"array");
        let (paths, names) = (array(), array());
        for path in offer.paths {
            let Some(name) = path.to_str() else {
                return false;
            };
            with_object(r, paths, c"addObject:", pasteboard::string(r, name));
        }
        for (name, _) in offer.names {
            with_object(r, names, c"addObject:", pasteboard::string(r, &name));
        }
        let data = object(r, class(r, c"NSMutableDictionary"), c"dictionary");
        for (kind, bytes) in offer.data {
            send::<extern "C" fn(Id, Id, Id, Id)>(r)(
                data,
                sel(r, c"setObject:forKey:"),
                pasteboard::data_from(r, &bytes),
                pasteboard::string(r, kind),
            );
        }
        keainie_begin(paths, names, data, Box::into_raw(Box::new(tx)).cast(), ended, write, release)
    })?;
    began.then_some(rx)
}

pub(crate) fn finish() {
    // 安全：只从本次会话取走结束消息后调用。
    on_main(|_| unsafe { keainie_finish() });
}

type Sender = mpsc::Sender<Notice>;
extern "C" fn ended(token: *mut c_void, ok: bool, point: Point) {
    // NSDraggingSource 接管后，原事件循环收不到这次松手。
    if let Some(r) = runtime() {
        let (x, y) = unsafe { file_drop::point(r, point) };
        crate::mac_input::deliver(crate::mac_input::MacInput::Button {
            button: base_nt::input::Button::Left,
            up: true,
            x,
            y,
        });
    }
    let _ = unsafe { &*token.cast::<Sender>() }.send(Notice::Finished(ok));
}
extern "C" fn release(token: *mut c_void) {
    // 安全：源只在 dealloc 里交还一次。
    drop(unsafe { Box::from_raw(token.cast::<Sender>()) });
}

extern "C" fn write(token: *mut c_void, index: usize, path: *const c_char) -> bool {
    use std::os::unix::ffi::OsStrExt;
    if path.is_null() || crate::main_thread::is_main() {
        return false;
    }
    // 安全：系统的 fileSystemRepresentation 和源都有效到本次委托返回。
    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(unsafe { CStr::from_ptr(path) }.to_bytes()));
    crate::print::promise(path.to_owned(), |draft| {
        let file = draft.try_clone()?;
        let (answer, rx) = mpsc::channel();
        let sent = unsafe { &*token.cast::<Sender>() }.send(Notice::Write(Writer { index, file, answer }));
        if sent.is_ok() && rx.recv() == Ok(true) {
            Ok(())
        } else {
            Err(std::io::ErrorKind::Interrupted.into())
        }
    })
    .is_ok()
}
