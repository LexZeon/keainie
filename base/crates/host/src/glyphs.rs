// SPDX-License-Identifier: LGPL-2.1-or-later
//! 画字形（ADR 0284）：用 Mac 的 CoreText（公开接口）把一串字形画进一张只有透明度的灰度图，底座再照文字颜色合进画面。
//!
//! - 每个字摆在哪由底座照 Windows 的字宽算好（[`base_nt::font`]），CoreText 只管字形长什么样；
//! - 字形号是从同一个字体文件读的，用 PostScript 名建 CTFont（`CTFontCreateWithName`），建出来的名字对不上就不画；
//! - 只用 CoreFoundation、CoreGraphics、CoreText 文档里的函数：`CFStringCreateWithBytes`、`CFEqual`、`CFRelease`、
//!   `CTFontCreateWithName`、`CTFontCopyPostScriptName`、`CTFontDrawGlyphs`、`CGBitmapContextCreate`（只有透明度，
//!   `kCGImageAlphaOnly`）、`CGContextSetShouldAntialias`、`CGContextSetShouldSmoothFonts`、`CGContextRelease`；
//!   这几样不用在 Mac 的主线程上调。

use std::collections::HashMap;
use std::ffi::{c_void, CStr};
use std::sync::{Mutex, OnceLock, PoisonError};

type Ref = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

/// `CGAffineTransform`
#[repr(C)]
struct Transform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

type StringCreate = unsafe extern "C" fn(Ref, *const u8, isize, u32, u8) -> Ref;
type Equal = unsafe extern "C" fn(Ref, Ref) -> u8;
type Release = unsafe extern "C" fn(Ref);
type FontCreate = unsafe extern "C" fn(Ref, f64, *const Transform) -> Ref;
type FontName = unsafe extern "C" fn(Ref) -> Ref;
type DrawGlyphs = unsafe extern "C" fn(Ref, *const u16, *const Point, usize, Ref);
type ContextCreate = unsafe extern "C" fn(*mut c_void, usize, usize, usize, usize, Ref, u32) -> Ref;
type Switch = unsafe extern "C" fn(Ref, bool);

struct Api {
    string_create: StringCreate,
    equal: Equal,
    release: Release,
    font_create: FontCreate,
    font_name: FontName,
    draw_glyphs: DrawGlyphs,
    context_create: ContextCreate,
    context_release: Release,
    antialias: Switch,
    smooth: Switch,
}

// 安全：只放函数的地址
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

/// `kCFStringEncodingUTF8`
const UTF8: u32 = 0x0800_0100;
/// `kCGImageAlphaOnly`
const ALPHA_ONLY: u32 = 7;
/// 斜体是假的（字体文件不斜）时往右斜多少：tan 12°
const SLANT: f64 = 0.2126;
/// 一张图最多多少个点
const LARGEST_MASK: usize = 1 << 26;

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let framework = c"/System/Library/Frameworks/CoreText.framework/CoreText";
        // 安全：路径以 0 结尾；装进来的一直不关（CoreText 带着 CoreGraphics、CoreFoundation）
        if unsafe { libc::dlopen(framework.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) }.is_null() {
            return None;
        }
        // 安全：名字以 0 结尾
        let find = |name: &CStr| {
            let f = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
            (!f.is_null()).then_some(f)
        };
        // 安全：每个函数照苹果文档里的样子取
        unsafe {
            Some(Api {
                string_create: std::mem::transmute::<*mut c_void, StringCreate>(find(c"CFStringCreateWithBytes")?),
                equal: std::mem::transmute::<*mut c_void, Equal>(find(c"CFEqual")?),
                release: std::mem::transmute::<*mut c_void, Release>(find(c"CFRelease")?),
                font_create: std::mem::transmute::<*mut c_void, FontCreate>(find(c"CTFontCreateWithName")?),
                font_name: std::mem::transmute::<*mut c_void, FontName>(find(c"CTFontCopyPostScriptName")?),
                draw_glyphs: std::mem::transmute::<*mut c_void, DrawGlyphs>(find(c"CTFontDrawGlyphs")?),
                context_create: std::mem::transmute::<*mut c_void, ContextCreate>(find(c"CGBitmapContextCreate")?),
                context_release: std::mem::transmute::<*mut c_void, Release>(find(c"CGContextRelease")?),
                antialias: std::mem::transmute::<*mut c_void, Switch>(find(c"CGContextSetShouldAntialias")?),
                smooth: std::mem::transmute::<*mut c_void, Switch>(find(c"CGContextSetShouldSmoothFonts")?),
            })
        }
    })
    .as_ref()
}

/// 建过的 CTFont：（PostScript 名、字号、斜不斜、横着拉多少）→ 地址（0 是建不出）
type Fonts = HashMap<(String, i32, bool, u64), usize>;

/// PostScript 名 `name`、每 em `ppem` 像素（斜不斜）的 CTFont；建过的留着（地址当数存）。名字对不上答 None
fn font(api: &Api, name: &str, ppem: i32, slant: bool, stretch: f64) -> Option<Ref> {
    static FONTS: OnceLock<Mutex<Fonts>> = OnceLock::new();
    let fonts = FONTS.get_or_init(Default::default);
    let key = (name.to_string(), ppem, slant, stretch.to_bits());
    if let Some(&f) = fonts.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
        return (f != 0).then_some(f as Ref);
    }
    // 安全：字节和长度对得上；建出来的自己放
    let made = unsafe {
        let wanted = (api.string_create)(std::ptr::null(), name.as_ptr(), name.len() as isize, UTF8, 0);
        if wanted.is_null() {
            return None;
        }
        let matrix = Transform { a: stretch, b: 0.0, c: if slant { SLANT } else { 0.0 }, d: 1.0, tx: 0.0, ty: 0.0 };
        let font = (api.font_create)(wanted, f64::from(ppem), &matrix);
        let got = if font.is_null() { std::ptr::null() } else { (api.font_name)(font) };
        let same = !got.is_null() && (api.equal)(wanted, got) != 0;
        if !got.is_null() {
            (api.release)(got);
        }
        (api.release)(wanted);
        if !same && !font.is_null() {
            (api.release)(font);
        }
        if same {
            font as usize
        } else {
            0
        }
    };
    let mut kept = fonts.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.len() >= 1024 {
        // 太多了：放掉重来
        for &f in kept.values() {
            if f != 0 {
                // 安全：是上面建的，还没放过
                unsafe { (api.release)(f as Ref) };
            }
        }
        kept.clear();
    }
    kept.insert(key, made);
    (made != 0).then_some(made as Ref)
}

/// 一段用同一个字体画的字形
pub struct Run<'a> {
    pub postscript: &'a str,
    pub ppem: i32,
    /// 字体文件不斜、要斜的
    pub slant: bool,
    /// 字体文件不粗、要粗的：往右挪一点再画一遍
    pub bold: bool,
    /// 横着拉多少（lfWidth 给了的，1 是不拉）
    pub stretch: f64,
    /// 字形号、离字格左边几个像素
    pub glyphs: &'a [(u16, i32)],
}

/// 画出来的透明度：左上角在字格左上角的 (`left`, `top`)，一行 `width` 个点
pub struct Mask {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub alpha: Vec<u8>,
}

/// 画几段字形：基线在字格往下 `ascent`，字格 `width` × `height`；`smooth` 是要不要抗锯齿。
/// CoreText 装不上、图太大答 None；字体建不出的那段不画
pub fn draw(runs: &[Run], ascent: i32, width: i32, height: i32, smooth: bool) -> Option<Mask> {
    let api = api()?;
    let biggest = runs.iter().map(|r| r.ppem).max().unwrap_or(0);
    let pad = biggest / 2 + 2;
    let w = usize::try_from(width.max(0).checked_add(pad * 2)?).ok()?;
    let h = usize::try_from(height.max(0).checked_add(pad * 2)?).ok()?;
    if w == 0 || h == 0 || w.checked_mul(h)? > LARGEST_MASK {
        return None;
    }
    let mut alpha = vec![0u8; w * h];
    // 安全：缓冲 w×h 个字节，一行 w 个，画完放掉画布以后才用
    unsafe {
        let context = (api.context_create)(alpha.as_mut_ptr().cast(), w, h, 8, w, std::ptr::null(), ALPHA_ONLY);
        if context.is_null() {
            return None;
        }
        (api.antialias)(context, smooth);
        (api.smooth)(context, false);
        // CoreGraphics 的 y 从下往上：缓冲第一行是最上面
        let baseline = h as f64 - f64::from(pad + ascent);
        for run in runs {
            let Some(font) = font(api, run.postscript, run.ppem, run.slant, run.stretch) else { continue };
            let glyphs: Vec<u16> = run.glyphs.iter().map(|g| g.0).collect();
            for shift in 0..=i32::from(run.bold) {
                let points: Vec<Point> =
                    run.glyphs.iter().map(|g| Point { x: f64::from(pad + g.1 + shift), y: baseline }).collect();
                (api.draw_glyphs)(font, glyphs.as_ptr(), points.as_ptr(), glyphs.len(), context);
            }
        }
        (api.context_release)(context);
    }
    Some(Mask { left: -pad, top: -pad, width: w, height: h, alpha })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Arial 的「W」画出来有墨、落在字格里；不抗锯齿的只有全透明、全不透明
    #[test]
    fn draws_glyphs() {
        let arial = crate::fonts::choose(
            &base_nt::font::LogFont { height: -16, weight: 400, ..Default::default() }.with_face("Arial"),
        )
        .unwrap();
        let laid = arial.layout(&[0x57], false);
        let run = Run {
            postscript: &arial.main.postscript,
            ppem: 16,
            slant: false,
            bold: false,
            stretch: 1.0,
            glyphs: &[(laid[0].1, 0)],
        };
        let mask = draw(&[run], 15, laid[0].2, 18, false).unwrap();
        let ink = mask.alpha.iter().filter(|&&a| a != 0).count();
        assert!(ink > 20, "{ink}");
        assert!(mask.alpha.iter().all(|&a| a == 0 || a == 255));
        let (mut left, mut top) = (usize::MAX, usize::MAX);
        for (i, &a) in mask.alpha.iter().enumerate() {
            if a != 0 {
                left = left.min(i % mask.width);
                top = top.min(i / mask.width);
            }
        }
        assert!(left as i32 + mask.left >= 0 && top as i32 + mask.top >= 0, "{left} {top}");
    }
}
