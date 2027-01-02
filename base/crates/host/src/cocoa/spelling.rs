// SPDX-License-Identifier: LGPL-2.1-or-later
//! Mac 自己的拼写检查（公开的 NSSpellChecker.h，见 spelling.m）。用户在 Mac 上教过它的词，它照样认。
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::OnceLock;

unsafe extern "C" {
    fn keainie_spelling_languages(to: *mut c_void, each: extern "C" fn(*mut c_void, *const c_char));
    fn keainie_spelling_wrong(
        text: *const u16,
        length: usize,
        language: *const c_char,
        to: *mut c_void,
        each: extern "C" fn(*mut c_void, usize, usize),
    );
    fn keainie_spelling_guesses(
        text: *const u16,
        length: usize,
        language: *const c_char,
        to: *mut c_void,
        each: extern "C" fn(*mut c_void, *const u16, usize),
    );
}

extern "C" fn one_language(to: *mut c_void, name: *const c_char) {
    // 安全：to 是 languages() 里那份单子，名字以 0 结尾
    unsafe { (*to.cast::<Vec<String>>()).push(CStr::from_ptr(name).to_string_lossy().into_owned()) }
}
extern "C" fn one_range(to: *mut c_void, from: usize, length: usize) {
    // 安全：to 是 wrong() 里那份单子
    unsafe { (*to.cast::<Vec<(usize, usize)>>()).push((from, length)) }
}
extern "C" fn one_guess(to: *mut c_void, word: *const u16, length: usize) {
    // 安全：to 是 guesses() 里那份单子，word 后头有 length 个字
    unsafe { (*to.cast::<Vec<Vec<u16>>>()).push(std::slice::from_raw_parts(word, length).to_vec()) }
}

/// Mac 有哪些词典，它自己的名字（`en`、`en_GB`）。一个进程只问一回
pub(crate) fn languages() -> &'static [String] {
    static LANGUAGES: OnceLock<Vec<String>> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        crate::main_thread::on_main(|| {
            let mut all: Vec<String> = Vec::new();
            // 安全：回叫都在它回来以前
            unsafe { keainie_spelling_languages((&raw mut all).cast(), one_language) };
            all
        })
    })
}

/// 哪几段不对，照次序
pub(crate) fn wrong(text: Vec<u16>, language: &str) -> Vec<(usize, usize)> {
    let Ok(language) = CString::new(language) else { return Vec::new() };
    crate::main_thread::on_main(move || {
        let mut all: Vec<(usize, usize)> = Vec::new();
        // 安全：同上；字和语言活到它回来
        unsafe {
            keainie_spelling_wrong(text.as_ptr(), text.len(), language.as_ptr(), (&raw mut all).cast(), one_range)
        };
        all
    })
}

/// 这个词该写成什么，最像的在前
pub(crate) fn guesses(word: Vec<u16>, language: &str) -> Vec<Vec<u16>> {
    let Ok(language) = CString::new(language) else { return Vec::new() };
    crate::main_thread::on_main(move || {
        let mut all: Vec<Vec<u16>> = Vec::new();
        // 安全：同上
        unsafe {
            keainie_spelling_guesses(word.as_ptr(), word.len(), language.as_ptr(), (&raw mut all).cast(), one_guess)
        };
        all
    })
}
