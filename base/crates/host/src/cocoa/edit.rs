// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple NSString、NSTextInputClient。两个系统的选择范围都用 UTF-16 的位置。
use super::*;
use crate::mac_input::{deliver, MacInput};
use base_nt::queue::Replacement;

type Commit = extern "C" fn(u32, Id, Id, usize, usize);
type Input = unsafe extern "C" fn(u32, u32, u16, u32, *const u16, usize, usize, *const u8);
unsafe extern "C" {
    fn keainie_stage_ime(
        hwnd: u32,
        himc: u32,
        kind: u32,
        text: *const u16,
        len: usize,
        pos: usize,
        attrs: *const u8,
        action: Input,
    );
    pub(super) fn keainie_edit_leave();
    pub(super) fn keainie_edit_cancel();
    pub(super) fn keainie_edit_click(event: Id);
    fn keainie_discard(hwnd: u32);
    fn keainie_editor(
        window: Id,
        hwnd: u32,
        text: *const u16,
        count: usize,
        start: usize,
        end: usize,
        x: f64,
        y: f64,
        commit: Commit,
        himc: u32,
        standard: bool,
        width: f64,
        height: f64,
        action: Input,
    );
    pub(super) fn keainie_edit_key(event: Id, up: bool) -> bool;
}

pub(crate) struct Focus {
    pub window: Arc<Window>,
    pub hwnd: u32,
    pub himc: u32,
    pub standard: bool,
    pub width: i32,
    pub height: i32,
    pub text: Vec<u16>,
    pub start: usize,
    pub end: usize,
    pub caret: (i32, i32),
}

pub(crate) fn update(focus: Option<Focus>) {
    // 持有窗口直到主线程用完，调用时不持窗口表的锁。
    crate::main_thread::later(move || unsafe {
        if let Some(f) = focus {
            let Some(r) = runtime() else { return };
            let point = global_point(f.caret.0 as f64, f.caret.1 as f64);
            keainie_editor(
                f.window.window(),
                f.hwnd,
                f.text.as_ptr(),
                f.text.len(),
                f.start,
                f.end,
                point.x,
                main_screen_height(r) - point.y,
                commit,
                f.himc,
                f.standard,
                f64::from(f.width) / pixels_per_point(),
                f64::from(f.height) / pixels_per_point(),
                input,
            );
        } else {
            keainie_editor(std::ptr::null_mut(), 0, std::ptr::null(), 0, 0, 0, 0., 0., commit, 0, false, 0., 0., input);
        }
    });
}

extern "C" fn commit(hwnd: u32, before: Id, after: Id, start: usize, len: usize) {
    let Some(r) = runtime() else { return };
    let read = |s| unsafe { pasteboard::text_of(r, s) }.map(|s| s.encode_utf16().collect::<Vec<_>>());
    if let (Some(old), Some(new)) = (read(before), read(after)) {
        if let Some(edit) = replacement(hwnd, old, new, start, len) {
            deliver(MacInput::Edit(edit));
        }
    }
}

// 用系统实际提交的前后文。相同的字连着出现时先按选区分，标记文字跨出原选区时再向两边扩。
// 先找 UTF-16 边界，不能把共同的高代理留在旧串里。
fn replacement(hwnd: u32, old: Vec<u16>, new: Vec<u16>, start: usize, len: usize) -> Option<Replacement> {
    let end = start.checked_add(len)?;
    if end > old.len() || new.len() > 1_048_576 || new.contains(&0) {
        return None;
    }
    let mut left = old.iter().zip(&new).take(start).take_while(|(a, b)| a == b).count();
    let mut right = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take((old.len() - end).min(new.len() - left))
        .take_while(|(a, b)| a == b)
        .count();
    let low = |x: &u16| (0xdc00..=0xdfff).contains(x);
    if left > 0 && old.get(left).is_some_and(low) {
        left -= 1;
    }
    if right > 0 && old.get(old.len() - right).is_some_and(low) {
        right -= 1;
    }
    let text = new.get(left..new.len() - right)?.to_vec();
    String::from_utf16(&text).ok()?;
    Some(Replacement { hwnd, start: left, end: old.len() - right, before: old, text })
}

#[test]
fn selection_and_composition_are_utf16() {
    let units = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let old = units("a😀中b");
    let r = replacement(1, old.clone(), units("a👩🏽‍💻b"), 1, 3);
    assert_eq!(r.map(|e| (e.start, e.end, e.text)), Some((1, 4, units("👩🏽‍💻"))));
    let r = replacement(1, old.clone(), units("a😃中b"), 3, 0);
    assert_eq!(r.map(|e| (e.start, e.end, e.text)), Some((1, 3, units("😃"))));
    let r = replacement(1, units("哈哈哈"), units("哈哈哈哈"), 1, 0);
    assert_eq!(r.map(|e| (e.start, e.end)), Some((1, 1)));
    let r = replacement(1, units("前旧的尾"), units("前听写的字尾"), 1, 2);
    assert_eq!(r.map(|e| (e.start, e.end, e.text)), Some((1, 3, units("听写的字"))));
    let r = replacement(1, units("a👩🏽‍💻b"), units("ab"), 1, 7);
    assert_eq!(r.map(|e| (e.start, e.end, e.text)), Some((1, 8, vec![])));
    assert!(replacement(1, vec![], vec![0xd800], 0, 0).is_none());
    assert!(replacement(1, vec![], vec![0], 0, 0).is_none());
    assert!(replacement(1, old, vec![], usize::MAX, 1).is_none());
}

pub(crate) fn discard(hwnd: u32) {
    if !headless() {
        crate::main_thread::later(move || unsafe { keainie_discard(hwnd) });
    }
}

pub(crate) fn stage(hwnd: u32, himc: u32, kind: &str, text: &str, pos: usize, attrs: &[u8]) {
    // 无窗口时没装 AppKit。NSString 只需 Foundation，不创建 NSApplication。
    static FOUNDATION: OnceLock<bool> = OnceLock::new();
    if !FOUNDATION.get_or_init(|| unsafe {
        !libc::dlopen(c"/System/Library/Frameworks/Foundation.framework/Foundation".as_ptr(), libc::RTLD_NOW).is_null()
    }) {
        return;
    }
    let s: Vec<_> = text.encode_utf16().collect();
    let kind = match kind {
        "compose" => 0,
        "commit" => 1,
        _ => 2,
    };
    // 安全：只在调用期间借用字串，台子不建视图。
    unsafe {
        keainie_stage_ime(
            hwnd,
            himc,
            kind,
            s.as_ptr(),
            s.len(),
            pos.min(s.len()),
            if attrs.len() == s.len() && !attrs.is_empty() { attrs.as_ptr() } else { std::ptr::null() },
            input,
        )
    }
}

// Apple「NSTextInputContext.handleEvent」：只在主线程收这一键的变化。
// 不在调用输入法期间借用容器。听写和台子没有物理键，直接交给输入线程。
thread_local! {
    static PENDING: std::cell::Cell<Option<base_nt::imc::Stroke>> = const { std::cell::Cell::new(None) };
}

unsafe extern "C" fn input(
    hwnd: u32,
    himc: u32,
    code: u16,
    kind: u32,
    text: *const u16,
    len: usize,
    pos: usize,
    attrs: *const u8,
) {
    use base_nt::imc::{Change, Stroke};
    let mut stroke = if code < 128 { PENDING.take().filter(|s| s.hwnd == hwnd && s.himc == himc) } else { None }
        .unwrap_or_else(|| Stroke { hwnd, himc, changes: Vec::new() });
    if kind == 3 {
        deliver(MacInput::Ime(stroke, Some((code, pos != 0))));
        return;
    }
    if len > 1_048_576 || text.is_null() {
        return;
    }
    // 安全：edit.m 给的数组有 len 个 UTF-16 单元，回去前抄走。
    let s = unsafe { std::slice::from_raw_parts(text, len) }.to_vec();
    if s.contains(&0) || String::from_utf16(&s).is_err() {
        return;
    }
    let change = match kind {
        // 安全：和字串等长，回调结束前复制，不留 AppKit 的指针。
        0 if !attrs.is_null() => Change::Segmented(s, pos, unsafe { std::slice::from_raw_parts(attrs, len) }.into()),
        0 => Change::Mark(s, pos),
        1 => Change::Commit(s),
        _ => Change::Cancel,
    };
    stroke.changes.push(change);
    if code < 128 {
        PENDING.set(Some(stroke));
    } else {
        deliver(MacInput::Ime(stroke, None));
    }
}

#[test]
fn one_key_can_commit_and_start_again() {
    use base_nt::imc::{Change, Stroke};
    let word = [0x4f60];
    let next = [0x0068, 0x0061];
    // 安全：两次回调里的数组都在本栈帧上。没到一次按键的末尾，不该提前交给输入线程。
    unsafe {
        input(3, 5, 7, 1, word.as_ptr(), word.len(), 0, std::ptr::null());
        input(3, 5, 7, 0, next.as_ptr(), next.len(), 1, std::ptr::null());
    }
    assert_eq!(
        PENDING.take(),
        Some(Stroke { hwnd: 3, himc: 5, changes: vec![Change::Commit(word.to_vec()), Change::Mark(next.to_vec(), 1)] })
    );
}
