// SPDX-License-Identifier: LGPL-2.1-or-later
//! AppKit NSDraggingInfo.draggingSequenceNumber、NSPasteboard、NSFilePromiseReceiver。
//! 不读通用剪贴板。移动过程中沿用同一份数据，离开或松手即放开。
use super::*;
use crate::calls::file_drop::{
    ask,
    content::{Content, Folder},
    Files,
};
use pasteboard::{each, string, text_of, FILE, HTML, PNG, RTF, TEXT, TIFF, URL};
use std::path::PathBuf;

unsafe extern "C" {
    fn keainie_drag_types(view: Id, types: Id);
    fn keainie_promised(board: Id) -> bool;
    fn keainie_receive(
        board: Id,
        dir: Id,
        token: *mut c_void,
        file: extern "C" fn(*mut c_void, *const c_char) -> bool,
        done: extern "C" fn(*mut c_void, bool),
    ) -> bool;
}

pub(super) unsafe fn register(r: &Runtime, view: Id) {
    let types = object(r, class(r, c"NSMutableArray"), c"array");
    for name in [FILE, PNG, TIFF, URL, TEXT, "public.utf16-plain-text", "public.utf16-external-plain-text", HTML, RTF] {
        with_object(r, types, c"addObject:", string(r, name));
    }
    keainie_drag_types(view, types);
}

#[derive(Clone)]
struct Item {
    paths: Vec<PathBuf>,
    content: Arc<Content>,
}

thread_local! {
    static CURRENT: std::cell::RefCell<Option<(i64, Item)>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn clear() {
    CURRENT.take();
}

// 安全：在主线程的 draggingEntered: 或 performDragOperation: 内。
unsafe fn read(r: &Runtime, board: Id) -> Option<Item> {
    let kinds = each(r, object(r, board, c"types")).into_iter().filter_map(|k| text_of(r, k)).collect::<Vec<_>>();
    let has = |kind: &str| kinds.iter().any(|k| k == kind);
    let paths = if has(FILE) { pasteboard::dragged(r, board) } else { vec![] };
    let mut content = Content::default();
    content.promise = paths.is_empty() && keainie_promised(board);
    if has(FILE) && paths.is_empty() && !content.promise {
        return None;
    }
    // 文件拖放不读源顺带给的图标。承诺只在松手以后要求兑现，避免取到缩略图。
    if paths.is_empty() {
        let text = |name| text_of(r, with_object(r, board, c"stringForType:", string(r, name)));
        if has(TEXT) || has("public.utf16-plain-text") || has("public.utf16-external-plain-text") {
            content.text = text(TEXT);
        }
        if has(URL) {
            content.url = text(URL);
        }
        if has(HTML) {
            content.html = pasteboard::read(r, board, HTML);
        }
        // Apple NSPasteboardTypeRTF。只取这次拖动的数据，访达文件附的预览不读。
        if has(RTF) {
            content.rtf = pasteboard::read(r, board, RTF).filter(|data| !data.is_empty());
        }
        if !content.promise {
            content.image = [PNG, TIFF].into_iter().filter(|kind| has(kind)).find_map(|kind| {
                let bytes = pasteboard::read(r, board, kind)?;
                (!bytes.is_empty()).then_some((kind == PNG, bytes))
            });
        }
    }
    Some(Item { paths, content: Arc::new(content) })
}

pub(super) unsafe fn send_item(r: &Runtime, info: Id, mut files: Files) -> u32 {
    let board = object(r, info, c"draggingPasteboard");
    let seq = send::<extern "C" fn(Id, Id) -> i64>(r)(info, sel(r, c"draggingSequenceNumber"));
    let saved = CURRENT.take().filter(|(n, _)| *n == seq).map(|(_, i)| i);
    let Some(item) = saved.or_else(|| read(r, board)) else { return ask(None) };
    if !files.release {
        CURRENT.replace(Some((seq, item.clone())));
    }
    let promise = item.content.promise;
    if item.paths.is_empty() {
        files.allowed &= 1;
    }
    files.paths = item.paths;
    files.content = Some(item.content);
    if !promise || !files.release {
        return ask(Some(files));
    }
    if ask(Some(files.clone())) == 0 {
        return 0;
    }
    let Some(folder) = Folder::reserve() else { return 0 };
    let Some(path) = folder.path().to_str() else { return 0 };
    let dir = string(r, path);
    let token: *mut Receipt = Box::into_raw(Box::new((files, folder)));
    if !keainie_receive(board, dir, token.cast(), received_file, received) {
        drop(Box::from_raw(token));
        return 0;
    }
    1
}

type Receipt = (Files, Folder);

extern "C" fn received_file(token: *mut c_void, name: *const c_char) -> bool {
    use std::os::unix::ffi::OsStrExt;
    if name.is_null() {
        return false;
    }
    // 安全：drag.m 在同一串行队列逐件调用，最后一件返回后才交还 token。
    // NSString.UTF8String 在本次回调内有效，立即复制。
    let (files, folder) = unsafe { &mut *token.cast::<Receipt>() };
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(unsafe { CStr::from_ptr(name) }.to_bytes()));
    if !folder.receive(&path) {
        return false;
    }
    files.paths.push(path);
    true
}

extern "C" fn received(token: *mut c_void, complete: bool) {
    // 安全：drag.m 接手后只回一次。接不齐也归还已登记的那几件。
    let (mut files, folder) = unsafe { *Box::from_raw(token.cast::<Receipt>()) };
    if !complete || files.paths.is_empty() {
        diagnostic!("底座：拖入的文件承诺没有全部兑现");
        return;
    }
    let _ = std::thread::Builder::new().name("keainie-receive".into()).spawn(move || {
        let Some(content) = files.content.take().and_then(|c| c.with_received(folder, &files.paths)) else { return };
        files.content = Some(Arc::new(content));
        if ask(Some(files)) == 0 {
            diagnostic!("底座：收到了承诺文件，原窗口已不接收");
        }
    });
}
