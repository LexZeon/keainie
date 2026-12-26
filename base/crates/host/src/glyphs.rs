// SPDX-License-Identifier: LGPL-2.1-or-later
//! 画字形（ADR 0284）：用 Mac 的 CoreText（公开接口）把一串字形画进一张只有透明度的灰度图，底座再照文字颜色合进画面。
//!
//! - 每个字摆在哪由底座照 Windows 的字宽算好（[`base_nt::font`]），CoreText 只管字形长什么样；
//! - 字形号是从同一个字体文件读的，用 PostScript 名建 CTFont（`CTFontCreateWithName`），建出来的名字对不上就不画；
//!   程序自己带来的字体（[`Data`]）从字节建：`CTFontManagerCreateFontDescriptorsFromData`、`CTFontCreateWithFontDescriptor`；
//! - 字形是图片的字体（Mac 的表情，OpenType 的 `sbix` 表）先照原样画成彩色的，再换成深浅（[`line_art`]）：真 Windows 的 GDI
//!   也不画彩色，画的是轮廓，一个颜色（`glyphs/gdipic_ink_*`），可是 Mac 那个字体里没有真的轮廓；
//! - 只用 CoreFoundation、CoreGraphics、CoreText 文档里的函数：`CFStringCreateWithBytes`、`CFEqual`、`CFRelease`、
//!   `CFDataCreate`、`CFArrayGetCount`、`CFArrayGetValueAtIndex`、
//!   `CTFontCreateWithName`、`CTFontCopyPostScriptName`、`CTFontDrawGlyphs`、`CTFontCreatePathForGlyph`、`CGPathApply`、`CGBitmapContextCreate`（只有透明度，
//!   `kCGImageAlphaOnly`；彩色的 `kCGImageAlphaPremultipliedLast`）、`CGColorSpaceCreateDeviceRGB`、`CGContextSetShouldAntialias`、`CGContextSetShouldSmoothFonts`、`CGContextRelease`；
//!   这几样不用在 Mac 的主线程上调。

use std::collections::HashMap;
use std::ffi::{c_void, CStr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use base_nt::metrics::Rect;
use base_nt::outline::{Step, SLANT};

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
type DescribeData = unsafe extern "C" fn(Ref) -> Ref;
type FontDescribed = unsafe extern "C" fn(Ref, f64, *const Transform) -> Ref;
type DataCreate = unsafe extern "C" fn(Ref, *const u8, isize) -> Ref;
type ArrayCount = unsafe extern "C" fn(Ref) -> isize;
type ArrayAt = unsafe extern "C" fn(Ref, isize) -> Ref;
type FontName = unsafe extern "C" fn(Ref) -> Ref;
type DrawGlyphs = unsafe extern "C" fn(Ref, *const u16, *const Point, usize, Ref);
type ContextCreate = unsafe extern "C" fn(*mut c_void, usize, usize, usize, usize, Ref, u32) -> Ref;
type SpaceCreate = unsafe extern "C" fn() -> Ref;
type Switch = unsafe extern "C" fn(Ref, bool);
type PathCreate = unsafe extern "C" fn(Ref, u16, *const Transform) -> Ref;
type PathApply = unsafe extern "C" fn(Ref, *mut c_void, unsafe extern "C" fn(*mut c_void, *const Element));

/// `CGPathElement`：哪一种、几个点（起、直线 1，二次 2，三次 3，合上 0）
#[repr(C)]
struct Element {
    kind: i32,
    points: *const Point,
}

struct Api {
    string_create: StringCreate,
    equal: Equal,
    release: Release,
    font_create: FontCreate,
    describe_data: DescribeData,
    font_described: FontDescribed,
    data_create: DataCreate,
    array_count: ArrayCount,
    array_at: ArrayAt,
    font_name: FontName,
    draw_glyphs: DrawGlyphs,
    context_create: ContextCreate,
    context_release: Release,
    rgb: SpaceCreate,
    antialias: Switch,
    smooth: Switch,
    path_create: PathCreate,
    path_apply: PathApply,
}

// 安全：只放函数的地址
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

/// `kCFStringEncodingUTF8`
const UTF8: u32 = 0x0800_0100;
/// `kCGImageAlphaOnly`
const ALPHA_ONLY: u32 = 7;
/// `kCGImageAlphaPremultipliedLast`：一个点四个字节，红、绿、蓝（乘过透明度）、透明度
const RGBA: u32 = 1;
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
                describe_data: std::mem::transmute::<*mut c_void, DescribeData>(find(
                    c"CTFontManagerCreateFontDescriptorsFromData",
                )?),
                font_described: std::mem::transmute::<*mut c_void, FontDescribed>(find(
                    c"CTFontCreateWithFontDescriptor",
                )?),
                data_create: std::mem::transmute::<*mut c_void, DataCreate>(find(c"CFDataCreate")?),
                array_count: std::mem::transmute::<*mut c_void, ArrayCount>(find(c"CFArrayGetCount")?),
                array_at: std::mem::transmute::<*mut c_void, ArrayAt>(find(c"CFArrayGetValueAtIndex")?),
                font_name: std::mem::transmute::<*mut c_void, FontName>(find(c"CTFontCopyPostScriptName")?),
                draw_glyphs: std::mem::transmute::<*mut c_void, DrawGlyphs>(find(c"CTFontDrawGlyphs")?),
                context_create: std::mem::transmute::<*mut c_void, ContextCreate>(find(c"CGBitmapContextCreate")?),
                context_release: std::mem::transmute::<*mut c_void, Release>(find(c"CGContextRelease")?),
                rgb: std::mem::transmute::<*mut c_void, SpaceCreate>(find(c"CGColorSpaceCreateDeviceRGB")?),
                antialias: std::mem::transmute::<*mut c_void, Switch>(find(c"CGContextSetShouldAntialias")?),
                smooth: std::mem::transmute::<*mut c_void, Switch>(find(c"CGContextSetShouldSmoothFonts")?),
                path_create: std::mem::transmute::<*mut c_void, PathCreate>(find(c"CTFontCreatePathForGlyph")?),
                path_apply: std::mem::transmute::<*mut c_void, PathApply>(find(c"CGPathApply")?),
            })
        }
    })
    .as_ref()
}

/// 程序自己带来的一个字体：整份文件的字节、是里头第几个、PostScript 名
pub struct Data {
    id: u64,
    pub bytes: Arc<Vec<u8>>,
    which: usize,
    postscript: String,
    /// CoreText 从这些字节认出来的几个（CFArray），头一回要字形时认
    described: OnceLock<Option<Owned>>,
}

impl Data {
    pub fn new(bytes: Arc<Vec<u8>>, which: usize, postscript: String) -> Data {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Data { id: NEXT.fetch_add(1, Ordering::Relaxed), bytes, which, postscript, described: OnceLock::new() }
    }

    /// 这个字体的 CTFont：几个里挑 PostScript 名对得上的，都对不上就照文件里的次序
    fn font(&self, api: &Api, size: f64, matrix: &Transform) -> Option<Owned> {
        let described = self.described.get_or_init(|| {
            // 安全：字节和长度对得上，CFDataCreate 抄一份；建出来的数组自己放
            unsafe {
                let hidden = without_pictures(&self.bytes, self.which);
                let bytes = hidden.as_deref().unwrap_or(&self.bytes);
                let data = (api.data_create)(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize);
                if data.is_null() {
                    return None;
                }
                let found = (api.describe_data)(data);
                (api.release)(data);
                (!found.is_null()).then(|| Owned(found as usize))
            }
        });
        let all = described.as_ref()?.0 as Ref;
        // 安全：`all` 是活的 CFArray，下标在个数里头
        let made = |k: isize| unsafe {
            let font = (api.font_described)((api.array_at)(all, k), size, matrix);
            (!font.is_null()).then(|| Owned(font as usize))
        };
        // 安全：同上
        let count = unsafe { (api.array_count)(all) };
        let named = |font: &Owned| is_named(api, font.0 as Ref, &self.postscript);
        (0..count).filter_map(made).find(named).or_else(|| {
            let which = if count == 1 { 0 } else { self.which as isize };
            (which < count).then(|| made(which)).flatten()
        })
    }
}

/// 字体里有图片（`sbix` 表）的，把表的名字改掉的一份；没有的答 None。CoreText 见到这张表只画图、不画轮廓；真 Windows 的 GDI
/// 画轮廓，只有图的字形什么也不画（`glyphs/gdipic_*`）。改成的名字排在原来的位置上，表目录还是照名字排好的
fn without_pictures(bytes: &[u8], which: usize) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u32::from_be_bytes(*bytes.get(at..)?.first_chunk()?) as usize);
    let start = if bytes.starts_with(b"ttcf") { word(which.checked_mul(4)?.checked_add(12)?)? } else { 0 };
    let count = word(start.checked_add(4)?)? >> 16;
    let tables = start.checked_add(12)?;
    let at = (0..count).map(|i| tables + i * 16).find(|&at| bytes.get(at..at + 4) == Some(b"sbix"))?;
    let mut hidden = bytes.to_vec();
    hidden[at + 3] = b'w';
    Some(hidden)
}

/// 从哪建 CTFont
#[derive(Clone)]
pub enum Source {
    /// Mac 装好的：PostScript 名
    Installed(String),
    /// 程序自己带来的
    Own(Arc<Data>),
}

/// CTFont 的 PostScript 名是不是 `name`
fn is_named(api: &Api, font: Ref, name: &str) -> bool {
    // 安全：`font` 是活的；字节和长度对得上，建出来的自己放
    unsafe {
        let wanted = (api.string_create)(std::ptr::null(), name.as_ptr(), name.len() as isize, UTF8, 0);
        let got = (api.font_name)(font);
        let same = !wanted.is_null() && !got.is_null() && (api.equal)(wanted, got) != 0;
        [wanted, got].into_iter().filter(|s| !s.is_null()).for_each(|s| (api.release)(s));
        same
    }
}

/// 我们建的 CTFont（地址当数存）：最后一个用它的放手才放掉
struct Owned(usize);

impl Drop for Owned {
    fn drop(&mut self) {
        if let Some(api) = api() {
            // 安全：是 [`font`] 建的，只有这里放
            unsafe { (api.release)(self.0 as Ref) };
        }
    }
}

/// 建过的 CTFont：（哪个字体、字号、斜不斜、横着拉多少）→ 字体（None 是建不出）
type Fonts = HashMap<(String, i32, bool, u64), Option<Arc<Owned>>>;
static FONTS: Mutex<Option<Fonts>> = Mutex::new(None);

fn fonts() -> MutexGuard<'static, Option<Fonts>> {
    FONTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// [`Fonts`] 里的名字：PostScript 名里不会有空格，程序自己带来的用空格开头
fn key_of(data: &Data) -> String {
    format!(" {}", data.id)
}

fn name_of(source: &Source) -> String {
    match source {
        Source::Installed(name) => name.clone(),
        Source::Own(data) => key_of(data),
    }
}

/// 程序拿走了自己带来的字体：建过的 CTFont、画过的字形放掉
pub fn forget(data: &Data) {
    let name = key_of(data);
    if let Some(fonts) = fonts().as_mut() {
        fonts.retain(|key, _| key.0 != name);
    }
    if let Some(kept) = tiles().as_mut() {
        kept.looks.retain(|look, _| look.0 != name);
        kept.points = kept.looks.values().flat_map(HashMap::values).map(|tile| tile.alpha.len()).sum();
    }
}

/// 字体 `source`、每 em `ppem` 像素（斜不斜）的 CTFont；建过的留着，太多了清掉（别的线程正用着的由它手里那份留着）。
/// 名字对不上答 None
fn font(api: &Api, source: &Source, ppem: i32, slant: bool, stretch: f64) -> Option<Arc<Owned>> {
    let key = (name_of(source), ppem, slant, stretch.to_bits());
    if let Some(f) = fonts().get_or_insert_default().get(&key) {
        return f.clone();
    }
    let matrix = Transform { a: stretch, b: 0.0, c: if slant { SLANT } else { 0.0 }, d: 1.0, tx: 0.0, ty: 0.0 };
    let made = match source {
        Source::Own(data) => data.font(api, f64::from(ppem), &matrix),
        Source::Installed(name) => {
            // 安全：字节和长度对得上；建出来的自己放
            let font = unsafe {
                let wanted = (api.string_create)(std::ptr::null(), name.as_ptr(), name.len() as isize, UTF8, 0);
                if wanted.is_null() {
                    return None;
                }
                let font = (api.font_create)(wanted, f64::from(ppem), &matrix);
                (api.release)(wanted);
                font
            };
            let made = (!font.is_null()).then(|| Owned(font as usize));
            made.filter(|font| is_named(api, font.0 as Ref, name))
        }
    }
    .map(Arc::new);
    let mut kept = fonts();
    let kept = kept.get_or_insert_default();
    if kept.len() >= 1024 {
        kept.clear();
    }
    // 别的线程刚建了同一个：用它的，自己这份放掉
    kept.entry(key).or_insert(made).clone()
}

/// 字体 `source`（每 em `units` 单位）里字形 `glyph` 的轮廓，坐标是字体单位。CoreText 装不上、字体建不出答 None；
/// 没有这个字形、什么也不画的（空格）是空的
pub fn outline(source: &Source, units: i32, glyph: u16) -> Option<Vec<Step>> {
    /// 每一小段来一次：`into` 是收的地方
    unsafe extern "C" fn each(into: *mut c_void, element: *const Element) {
        // 安全：`into` 是下面那个 Vec，CoreGraphics 只在 CGPathApply 里头同步地叫；几个点照种类定
        unsafe {
            let (steps, element) = (&mut *into.cast::<Vec<Step>>(), &*element);
            let point = |i: usize| {
                let p = *element.points.add(i);
                base_nt::outline::Point { x: p.x, y: p.y }
            };
            match element.kind {
                0 => steps.push(Step::Move(point(0))),
                1 => steps.push(Step::Line(point(0))),
                2 => steps.push(Step::Quad(point(0), point(1))),
                3 => steps.push(Step::Cubic(point(0), point(1), point(2))),
                _ => {}
            }
        }
    }
    let api = api()?;
    let font = font(api, source, units, false, 1.0)?;
    let mut steps: Vec<Step> = Vec::new();
    // 安全：字体是活的；路径用完放掉；`each` 不留着 `steps`
    unsafe {
        let path = (api.path_create)(font.0 as Ref, glyph, std::ptr::null());
        if !path.is_null() {
            (api.path_apply)(path, (&raw mut steps).cast(), each);
            (api.release)(path);
        }
    }
    Some(steps)
}

/// 一段用同一个字体画的字形
pub struct Run<'a> {
    pub source: &'a Source,
    pub ppem: i32,
    /// 字体文件不斜、要斜的
    pub slant: bool,
    /// 字体文件不粗、要粗的：往右挪一点再画一遍
    pub bold: bool,
    /// 字形是彩色的图片
    pub pictures: bool,
    pub glyphs: &'a [Placed],
}

/// 一个字形画在哪、怎么画
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub glyph: u16,
    /// 离字格左边几个像素
    pub at: i32,
    /// 横着拉多少（1 是不拉）、拉完往右挪几个像素
    pub way: (f64, f64),
}

/// 一个字形画好的深浅，去掉了四边空的：左上角离它那一格的左边、基线几个像素，一行几个点。什么也没画的是空的
struct Tile {
    left: i32,
    top: i32,
    width: usize,
    alpha: Vec<u8>,
}

/// 哪个字形，横着拉多少、往右挪多少（两个数的二进制）
type Which = (u16, u64, u64);
/// 一个字体在一个字号下的一种画法：哪个字体（[`name_of`]）、字号、斜不斜、加不加粗、抗不抗锯齿
type Look = (String, i32, bool, bool, bool);

/// 画过的字形：同一个字形在同一个字号下，摆在哪个整数像素上都是一个样子，画一回就够，不用每写一行字都去叫 CoreText
#[derive(Default)]
struct Kept {
    looks: HashMap<Look, HashMap<Which, Arc<Tile>>>,
    /// 一共多少个点
    points: usize,
}

static TILES: Mutex<Option<Kept>> = Mutex::new(None);

fn tiles() -> MutexGuard<'static, Option<Kept>> {
    TILES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 最大的字号到多少留着：再大的一个字就有几万个点，也不会一行一行地写
const LARGEST_TILE: i32 = 64;
/// 最多一共留多少个点（一个点一个字节）、多少个字形，满了清掉重来
const MOST_POINTS: usize = 8 << 20;
const MOST_TILES: usize = 32768;

/// `run` 里每个字形画好的深浅，没画过的现画
fn tiles_of(api: &Api, run: &Run, smooth: bool) -> Option<Vec<Arc<Tile>>> {
    let which = |g: &Placed| (g.glyph, g.way.0.to_bits(), g.way.1.to_bits());
    let look = (name_of(run.source), run.ppem, run.slant, run.bold, smooth);
    let found: Vec<Option<Arc<Tile>>> = {
        let kept = tiles();
        let of = kept.as_ref().and_then(|kept| kept.looks.get(&look));
        run.glyphs.iter().map(|g| of.and_then(|of| of.get(&which(g)).cloned())).collect()
    };
    if found.iter().all(Option::is_some) {
        return found.into_iter().collect();
    }
    let missing: Vec<Placed> = run.glyphs.iter().zip(&found).filter(|(_, f)| f.is_none()).map(|(g, _)| *g).collect();
    let mut fresh = Vec::with_capacity(missing.len());
    for some in missing.chunks(MOST_AT_ONCE) {
        fresh.extend(draw_tiles(api, run, some, smooth)?.into_iter().map(Arc::new));
    }
    let mut fresh = fresh.into_iter();
    let all: Vec<Arc<Tile>> = found.into_iter().map(|f| f.or_else(|| fresh.next())).collect::<Option<_>>()?;
    let mut kept = tiles();
    let kept = kept.get_or_insert_default();
    let count: usize = kept.looks.values().map(HashMap::len).sum();
    if kept.points > MOST_POINTS || count > MOST_TILES {
        *kept = Kept::default();
    }
    let of = kept.looks.entry(look).or_default();
    for (g, tile) in run.glyphs.iter().zip(&all) {
        if of.insert(which(g), tile.clone()).is_none() {
            kept.points += tile.alpha.len();
        }
    }
    Some(all)
}

/// 一回最多画几个没画过的字形
const MOST_AT_ONCE: usize = 64;

/// 把 `glyphs` 分开画在一张图上，一个占一大格（格子左边、基线在 (0, 0)），再一个个切出来
fn draw_tiles(api: &Api, run: &Run, glyphs: &[Placed], smooth: bool) -> Option<Vec<Tile>> {
    let room = run.ppem.max(1) + 2;
    let cell = 5 * room;
    let across = cell * glyphs.len() as i32;
    let area = Rect { left: -room, top: -2 * room, right: across - room, bottom: room };
    let (width, height) = (across as usize, 3 * room as usize);
    let mut alpha = vec![0u8; width * height];
    let apart: Vec<Placed> = glyphs.iter().zip(0..).map(|(g, i)| Placed { at: i * cell, ..*g }).collect();
    let alone = Run { glyphs: &apart, ..*run };
    // 安全：缓冲一行 `width` 个字节，画完放掉画布以后才用
    unsafe {
        let buffer = alpha.as_mut_ptr().cast();
        let context = (api.context_create)(buffer, width, height, 8, width, std::ptr::null(), ALPHA_ONLY);
        draw_on(api, context, &mut [&alone].into_iter(), 0, &area, smooth)?;
    }
    let cut = |i: usize| {
        let columns = i * cell as usize..(i + 1) * cell as usize;
        let rows = || alpha.chunks_exact(width).map(|row| &row[columns.clone()]);
        let inked = |row: &[u8]| row.iter().any(|&a| a != 0);
        let Some(top) = rows().position(inked) else {
            return Tile { left: 0, top: 0, width: 0, alpha: Vec::new() };
        };
        let bottom = height - rows().rev().position(inked).unwrap_or(0);
        let left = rows().filter_map(|row| row.iter().position(|&a| a != 0)).min().unwrap_or(0);
        let right = rows().filter_map(|row| row.iter().rposition(|&a| a != 0)).max().map_or(0, |x| x + 1);
        let alpha = rows().take(bottom).skip(top).flat_map(|row| row[left..right].iter().copied()).collect();
        Tile { left: area.left + left as i32, top: area.top + top as i32, width: right - left, alpha }
    };
    Some((0..glyphs.len()).map(cut).collect())
}

impl Tile {
    /// 摆到 `mask` 上：基线在字格往下 `ascent`，格子左边离字格左边 `at`。两个字叠着的地方照一层盖一层的算法合
    fn put(&self, mask: &mut Mask, at: i32, ascent: i32) {
        if self.width == 0 {
            return;
        }
        let left = i64::from(at) + i64::from(self.left) - i64::from(mask.left);
        let top = i64::from(ascent) + i64::from(self.top) - i64::from(mask.top);
        // 看得见的那几列
        let from = (-left).clamp(0, self.width as i64) as usize;
        let to = (mask.width as i64 - left).clamp(0, self.width as i64) as usize;
        if from >= to {
            return;
        }
        for (row, y) in self.alpha.chunks_exact(self.width).zip(top..) {
            let Some(y) = usize::try_from(y).ok().filter(|&y| y < mask.height) else { continue };
            let start = y * mask.width + (left + from as i64) as usize;
            for (under, &over) in mask.alpha[start..start + to - from].iter_mut().zip(&row[from..to]) {
                *under = match (*under, over) {
                    (0, over) => over,
                    (under, 0) => under,
                    (under, over) => {
                        (u32::from(over) + (u32::from(under) * (255 - u32::from(over)) + 127) / 255).min(255) as u8
                    }
                };
            }
        }
    }
}

/// 画出来的透明度：左上角是 (`left`, `top`)（字格左上角是 (0, 0)），一行 `width` 个点
pub struct Mask {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub alpha: Vec<u8>,
}

/// 最大的字号是 `ppem` 的一串字，字格 `width` × `height`（左上角是 (0, 0)），会画到哪：字形会伸出字格，四面各放出半个字号
pub fn reach(ppem: i32, width: i32, height: i32) -> Rect {
    let pad = ppem.max(0) / 2 + 2;
    Rect { left: -pad, top: -pad, right: width.max(0).saturating_add(pad), bottom: height.max(0).saturating_add(pad) }
}

/// 画几段字形在 `area` 里的那块（字格左上角是 (0, 0)，基线在字格往下 `ascent`）；`smooth` 是要不要抗锯齿。
/// CoreText 装不上、`area` 是空的或者太大答 None；字体建不出的那段不画
pub fn draw(runs: &[Run], ascent: i32, area: &Rect, smooth: bool) -> Option<Mask> {
    let api = api()?;
    let size = |from: i32, to: i32| usize::try_from(i64::from(to) - i64::from(from)).ok().filter(|&n| n > 0);
    let (width, height) = (size(area.left, area.right)?, size(area.top, area.bottom)?);
    if width.checked_mul(height)? > LARGEST_MASK {
        return None;
    }
    let mut mask = Mask { left: area.left, top: area.top, width, height, alpha: vec![0u8; width * height] };
    let is_large = |run: &&Run| !run.pictures && run.ppem > LARGEST_TILE;
    if runs.iter().any(|run| is_large(&run)) {
        // 安全：缓冲一行 `width` 个字节，画完放掉画布以后才用
        unsafe {
            let buffer = mask.alpha.as_mut_ptr().cast();
            let context = (api.context_create)(buffer, width, height, 8, width, std::ptr::null(), ALPHA_ONLY);
            draw_on(api, context, &mut runs.iter().filter(is_large), ascent, area, smooth)?;
        }
    }
    for run in runs.iter().filter(|run| !run.pictures && run.ppem <= LARGEST_TILE) {
        for (g, tile) in run.glyphs.iter().zip(tiles_of(api, run, smooth)?) {
            tile.put(&mut mask, g.at, ascent);
        }
    }
    if runs.iter().any(|run| run.pictures) {
        let mut colors = vec![0u8; width * height * 4];
        // 安全：同上，一个点四个字节
        unsafe {
            let space = (api.rgb)();
            let buffer = colors.as_mut_ptr().cast();
            let context = (api.context_create)(buffer, width, height, 8, width * 4, space, RGBA);
            if !space.is_null() {
                (api.release)(space);
            }
            draw_on(api, context, &mut runs.iter().filter(|run| run.pictures), ascent, area, true)?;
        }
        for (under, over) in mask.alpha.iter_mut().zip(line_art(&colors, width)) {
            *under = over.max(*under);
        }
    }
    Some(mask)
}

/// 把 `runs` 画到画布 `context` 上，画完放掉画布；画布没建成答 None
///
/// # Safety
/// `context` 是空的，或者是刚建好、别处不用的 CGContext，它的缓冲还在，大小照 `area`
unsafe fn draw_on(
    api: &Api,
    context: Ref,
    runs: &mut dyn Iterator<Item = &Run>,
    ascent: i32,
    area: &Rect,
    smooth: bool,
) -> Option<()> {
    if context.is_null() {
        return None;
    }
    // 安全：画布照上面说的是活的；字形和位置一样多
    unsafe {
        (api.antialias)(context, smooth);
        (api.smooth)(context, false);
        // CoreGraphics 的 y 从下往上：缓冲第一行是最上面
        let baseline = f64::from(area.bottom) - f64::from(ascent);
        for run in runs {
            // 拉得一样宽的一起画
            for same in run.glyphs.chunk_by(|a, b| a.way.0 == b.way.0) {
                let Some(font) = font(api, run.source, run.ppem, run.slant, same[0].way.0) else { continue };
                let glyphs: Vec<u16> = same.iter().map(|g| g.glyph).collect();
                for more in 0..=i32::from(run.bold) {
                    let x = |g: &Placed| f64::from(g.at) + g.way.1 + f64::from(more) - f64::from(area.left);
                    let points: Vec<Point> = same.iter().map(|g| Point { x: x(g), y: baseline }).collect();
                    (api.draw_glyphs)(font.0 as Ref, glyphs.as_ptr(), points.as_ptr(), glyphs.len(), context);
                }
            }
        }
        (api.context_release)(context);
    }
    Some(())
}

/// 彩色的图（一个点红、绿、蓝、透明度四个字节，颜色乘过透明度，一行 `width` 个点）换成一个颜色画的深浅：
/// 越暗的地方越实，图的边上描一圈。这样黄脸上的眼睛、嘴都认得出，不是一团
fn line_art(colors: &[u8], width: usize) -> Vec<u8> {
    /// 纯白的地方也留一点，不然白的云什么都没有（几百分之几）
    const LIGHTEST: u32 = 12;
    let (points, _) = colors.as_chunks::<4>();
    let solid = |i: Option<usize>| i.and_then(|i| points.get(i)).map_or(0, |p| u32::from(p[3]));
    let each = |(i, p): (usize, &[u8; 4])| {
        let [red, green, blue, alpha] = p.map(u32::from);
        if alpha == 0 {
            return 0;
        }
        // 亮度照 sRGB（ITU-R BT.709）的几个份量；乘过透明度的，直接从透明度里减
        let light = (red * 213 + green * 715 + blue * 72) / 1000;
        let shade = alpha.saturating_sub(light) + light.min(alpha) * LIGHTEST / 100;
        let column = i % width;
        let beside = [
            solid((column > 0).then(|| i - 1)),
            solid((column + 1 < width).then_some(i + 1)),
            solid(i.checked_sub(width)),
            solid(Some(i + width)),
        ];
        let edge = alpha - beside.into_iter().min().unwrap_or(0).min(alpha);
        shade.max(edge).min(255) as u8
    };
    points.iter().enumerate().map(each).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 图片表换了名字，别的一个字节不动；没有的、写坏的不动
    #[test]
    fn picture_tables_are_hidden() {
        let font = |tags: &[&[u8; 4]]| {
            let mut out = vec![0, 1, 0, 0, 0, tags.len() as u8, 0, 0, 0, 0, 0, 0];
            tags.iter().for_each(|tag| out.extend([&tag[..], &[7; 12]].concat()));
            out
        };
        let (with, hidden) = (font(&[b"glyf", b"sbix"]), font(&[b"glyf", b"sbiw"]));
        assert_eq!(without_pictures(&with, 0), Some(hidden.clone()));
        assert_eq!(without_pictures(&hidden, 0), None);
        // 几个字体放在一个文件里：只动要的那个
        let head =
            [&b"ttcf"[..], &[0, 1, 0, 0, 0, 0, 0, 2, 0, 0, 0, 20], &(20 + with.len() as u32).to_be_bytes()].concat();
        let both = [&head[..], &hidden, &with].concat();
        assert_eq!(without_pictures(&both, 0), None);
        assert_eq!(without_pictures(&both, 1), Some([&head[..], &hidden, &hidden].concat()));
        assert_eq!(without_pictures(&both, 2), None);
        assert_eq!(without_pictures(&both[..18], 1), None);
        assert_eq!(without_pictures(&with[..30], 0), None);
        assert_eq!(without_pictures(&[], usize::MAX), None);
    }

    /// 彩色换成深浅：边上最实，黑的实，白的也留一点，透明的没有
    #[test]
    fn colors_become_shades() {
        let (none, white, yellow, black) = ([0; 4], [255; 4], [255, 220, 0, 255], [0, 0, 0, 255]);
        // 5×5：四边一圈透明，里头 3×3 正中间不挨着边
        let picture = |middle: [u8; 4]| {
            let at = |i: usize| match i {
                12 => middle,
                6..=8 | 11 | 13 | 16..=18 => yellow,
                _ => none,
            };
            line_art(&(0..25).flat_map(at).collect::<Vec<u8>>(), 5)
        };
        let middle = [white, yellow, black].map(|color| picture(color)[12]);
        assert!(0 < middle[0] && middle[0] < middle[1] && middle[1] < 128 && middle[2] == 255, "{middle:?}");
        let all = picture(yellow);
        assert_eq!((all[0], all[6], all[11], all[24]), (0, 255, 255, 0));
    }

    /// Arial 的「W」画出来有墨、落在字格里；不抗锯齿的只有全透明、全不透明
    #[test]
    fn draws_glyphs() {
        let arial = crate::fonts::choose(
            &base_nt::font::LogFont { height: -16, weight: 400, ..Default::default() }.with_face("Arial"),
        )
        .unwrap();
        let laid = arial.layout(&[0x57], false);
        let run = Run {
            source: &arial.main.source,
            ppem: 16,
            slant: false,
            bold: false,
            pictures: false,
            glyphs: &[Placed { glyph: laid[0].1, at: 0, way: (1.0, 0.0) }],
        };
        let mask = draw(&[run], 15, &reach(16, laid[0].2, 18), false).unwrap();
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
