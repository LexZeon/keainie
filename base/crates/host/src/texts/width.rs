// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple Core Text：CTFontCreateUIFontForLanguage 的系统字体，CTLineGetTypographicBounds
//! 计入连写和字体回退。只给测试链接，不用 NSApplication、显示器或窗口。
use std::ffi::c_void;
use std::ptr::null;

type Ref = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCharacters(allocator: Ref, chars: *const u16, count: isize) -> Ref;
    fn CFDictionaryCreate(
        allocator: Ref,
        keys: *const Ref,
        values: *const Ref,
        count: isize,
        key_callbacks: Ref,
        value_callbacks: Ref,
    ) -> Ref;
    fn CFAttributedStringCreate(allocator: Ref, string: Ref, attrs: Ref) -> Ref;
    fn CFRelease(object: Ref);
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontAttributeName: Ref;
    fn CTFontCreateUIFontForLanguage(kind: u32, size: f64, language: Ref) -> Ref;
    fn CTLineCreateWithAttributedString(string: Ref) -> Ref;
    fn CTLineGetTypographicBounds(line: Ref, ascent: *mut f64, descent: *mut f64, leading: *mut f64) -> f64;
}

struct Owned(Ref);
impl Owned {
    fn new(value: Ref) -> Option<Self> {
        (!value.is_null()).then_some(Self(value))
    }

    fn string(s: &str) -> Option<Self> {
        let chars: Vec<_> = s.encode_utf16().collect();
        // 安全：Core Foundation 复制给定长度的 UTF-16。
        Self::new(unsafe { CFStringCreateWithCharacters(null(), chars.as_ptr(), chars.len() as isize) })
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // 安全：只释放 Create 返回的非空引用。
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}

pub(super) fn points(lang: &str, text: &str) -> Option<f64> {
    let locale = Owned::string(lang)?;
    let content = Owned::string(text)?;
    // 安全：kCTFontUIFontSystem = 2，13 点。字典不接管字体，持有到最后一行量完。
    unsafe {
        let font = Owned::new(CTFontCreateUIFontForLanguage(2, 13., locale.0))?;
        let attrs = Owned::new(CFDictionaryCreate(null(), &kCTFontAttributeName, &font.0, 1, null(), null()))?;
        let string = Owned::new(CFAttributedStringCreate(null(), content.0, attrs.0))?;
        let line = Owned::new(CTLineCreateWithAttributedString(string.0))?;
        let skip = std::ptr::null_mut();
        Some(CTLineGetTypographicBounds(line.0, skip, skip, skip))
    }
}
