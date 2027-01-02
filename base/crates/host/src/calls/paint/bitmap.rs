// SPDX-License-Identifier: LGPL-2.1-or-later
//! 位图、内存 DC、BitBlt（ADR 0281）：程序先画进内存，再一次拷上屏。
//!
//! - 内存 DC（文档「CreateCompatibleDC」「Memory Device Contexts」）画在选进去的位图上；新建的选着库存的 1×1 单色位图。
//! - 位图的像素放在哪：设备相关的位图（CreateCompatibleBitmap、CreateBitmap）底座自己存（[`Held`]，一个
//!   [`base_nt::paint::Surface`]，单色的只存黑白两种）；DIB section（CreateDIBSection）的像素在程序内存里，
//!   程序直接写、GDI 画的程序马上读得到，底座画的时候读写那几行。
//! - 画在哪由 DC 定（[`Target`]）：窗口的画面、底座存的位图、程序内存里的 DIB。光栅操作照文档的三元操作表一次做全
//!   （[`base_nt::paint::ternary`]）；单色和彩色之间照文档「BitBlt」换颜色。
//! - 一张位图同时只能选进一个 DC（文档「SelectObject」），库存的那张不算。

use base_nt::gdi::Object as GdiObject;
use base_nt::paint::{color, pixel, uses_pattern, uses_source};

use super::*;
use std::sync::{OnceLock, RwLock, RwLockReadGuard};

mod blend;
pub(super) mod brush;
mod font_files;
mod glyph;
mod icon;
mod lent;
mod line;
pub(super) mod path;
mod shape;
mod stretch;
mod table;
mod text;
mod turned;

thread_local! {
    /// BitBlt 读来源用的缓冲：一次几 MB，每条线程留一块接着用
    static SCRATCH: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// 文档「GetPixel」「SetPixel」失败答的
const CLR_INVALID: u32 = 0xFFFF_FFFF;
/// 一张位图最多多少个像素（再大就答失败，免得一次要几个 GB）
const MOST_PIXELS: i64 = 1 << 28;
/// 文档「CreateDIBSection」的 BITMAPINFOHEADER 大小、BI_RGB
const INFO_HEADER_SIZE: u32 = 40;
const BI_RGB: u32 = 0;
/// BI_BITFIELDS 的三个掩码（红、绿、蓝）正好是 BI_RGB 32 位的样子：0x00ff0000、0x0000ff00、0x000000ff
pub(super) const STANDARD_MASKS: [u8; 12] = [0, 0, 0xff, 0, 0, 0xff, 0, 0, 0xff, 0, 0, 0];

/// 底座自己记着的一张位图：设备相关的位图有像素，DIB section 的像素在程序内存里（`surface` 是 None）
#[derive(Default)]
pub(super) struct Held {
    /// 记的是哪一张（完整的句柄）：删掉以后同一格给了别的位图，拿以前问好的 [`Target`] 来的认得出不是它了
    handle: u32,
    surface: Option<Surface>,
    /// SetBitmapDimensionEx 写着的多大（0.1 毫米，系统自己不用）
    pub(super) dimension: (i32, i32),
    /// 选进了哪个 DC（完整句柄）
    selected: Option<u32>,
    /// 选着的时候程序叫删过（只有 [`lent`] 看它）
    doomed: bool,
    /// 像素放在程序给的文件映射里的 DIB section：程序给的句柄、偏移，底座映射的视图从哪儿起
    mapped: Option<Mapped>,
    /// 1、4、8 位的 DIB section 的颜色表（0x00RRGGBB），见 [`table`]
    table: Option<table::Table>,
}

#[derive(Clone, Copy)]
pub(super) struct Mapped {
    handle: u64,
    offset: u32,
    view: u64,
}

/// 画在哪块像素上
#[derive(Clone, Copy, Debug)]
pub(super) enum Target {
    /// 顶层窗口客户区的画面
    Canvas(u32),
    /// 底座存像素的位图（完整的句柄）。问好以后、画以前别的线程可能已经删了它：画的时候照句柄再认一遍（[`draw_in`]）
    Bitmap { handle: u32, width: i32, height: i32, mono: bool },
    /// 像素在程序内存里的位图
    Dib(Dib),
    /// 屏幕，只读得了（[`Calls::screen_pixels`]：这个程序自己的窗口）；像素坐标就是屏幕坐标
    Screen,
    /// 别的进程（Mac 的进程号）的顶层窗口的画面，写进去那边就上屏（[`super::afar`]）
    Afar(u32, u32),
}

/// Window/dibsec_delete、dibdraw_bits_*、dcmem/bits_*：尺寸、位深、是否借用和像素位置
/// 一起取。短句柄只认表里的格子，分开查可能把上一张的行数和行宽用在新图上。
struct BitmapInfo {
    target: Target,
    bounds: Rect,
    bpp: u16,
    lent: bool,
}

/// DC 画在哪，一次问清（[`Calls::place_of`]）；都是那块像素的坐标
pub(super) struct Place {
    pub(super) target: Target,
    /// DC 坐标的 (0, 0) 在哪里
    pub(super) to: (i32, i32),
    /// 能画的那块（裁剪、看不看得见都算过）
    pub(super) bounds: Rect,
    /// 能画的不止一个矩形的，是哪些
    pub(super) mask: Option<base_nt::region::Region>,
}

/// 程序内存里的一张 DIB：从 `bits` 起一行 `stride` 个字节，从下往上的最后一行在最前面
#[derive(Clone, Copy, Debug)]
pub(super) struct Dib {
    bits: u64,
    generation: u64,
    height: i32,
    bpp: u16,
    stride: i32,
    top_down: bool,
    /// 16、32 位的像素按什么掩码存（BI_RGB 的也填上：16 位 5-5-5、32 位标准的，ADR 0291）
    masks: [u32; 3],
    /// 位图的完整句柄（颜色表跟着它）
    handle: u32,
    /// 有颜色表的，像素当号码读写，不换成颜色（[`table`]）
    by_number: bool,
}

impl Dib {
    pub(super) fn standard32(&self) -> bool {
        self.bpp == 32 && self.masks == base_nt::dib::STANDARD
    }
}

// Window/dibsec_delete：删图时要还页。每格自己的代数不跟 8 位句柄一起绕回。
// 文档「CreateDIBSection」：程序也能直接动像素。这里只管底座还页和底座复制相撞，
// 不替程序串行画图。按需分块，没用 DIB 的进程不分配这些锁。
#[derive(Default)]
pub(super) struct Lives([OnceLock<Box<[RwLock<u64>]>>; 32]);

/// Window/dibsec_delete：算行地址、拷像素都要借着同一代的图。锁跟图一起传，
/// 不能拿着一张图的锁去读写另一张。只管底座还页，不挡程序自己改像素。
struct LiveDib<'a> {
    dib: &'a Dib,
    _access: RwLockReadGuard<'a, u64>,
}

impl LiveDib<'_> {
    /// 程序内存里第 `row` 行（从上往下数）从第 `left` 个像素起的地址（一个像素不到一个字节的只能从 0 起）
    fn at(&self, row: i32, left: i32) -> u64 {
        let dib = self.dib;
        let line = if dib.top_down { row } else { dib.height - 1 - row };
        dib.bits + line as u64 * dib.stride as u64 + left as u64 * u64::from(dib.bpp / 8)
    }
}

impl Lives {
    fn slot(&self, handle: u32) -> &RwLock<u64> {
        const CHUNK: usize = 65536 / 32;
        let index = (handle & 0xffff) as usize;
        let chunk = self.0[index / CHUNK].get_or_init(|| (0..CHUNK).map(|_| RwLock::new(0)).collect());
        &chunk[index % CHUNK]
    }

    fn access<'a>(&'a self, dib: &'a Dib) -> Option<LiveDib<'a>> {
        let guard = self.slot(dib.handle).read().unwrap_or_else(PoisonError::into_inner);
        (*guard == dib.generation).then_some(LiveDib { dib, _access: guard })
    }

    fn retire(&self, handle: u32) {
        let mut generation = self.slot(handle).write().unwrap_or_else(PoisonError::into_inner);
        *generation = generation.wrapping_add(1);
    }
}

/// 单色位图里一个像素存成黑还是白：黑白里离得近的那个（文档「SetPixel」答「最接近的颜色」）。离白的距离平方减离黑的是
/// 195075 - 510 × (R + G + B)，所以 R + G + B 到 383 就是白（真 Windows 的 Window/memdc_mono：(128,128,127) 白、
/// (127,127,127) 黑、纯绿 黑、黄 白）
fn mono_pixel(p: u32) -> u32 {
    let sum = (p & 0xff) + (p >> 8 & 0xff) + (p >> 16 & 0xff);
    if sum >= 383 {
        0x00ff_ffff
    } else {
        0
    }
}

/// 完整句柄是 `handle` 的那张位图记着的；已经删了的（那一格空着，或者给了新的一张）答 None。库存的那张删不掉，头一回用到时才记
pub(super) fn held_in(bitmaps: &mut HashMap<u32, Held>, handle: u32) -> Option<&mut Held> {
    let slot = handle & 0xffff;
    if handle & crate::wine::GDI_STOCK_FLAG != 0 {
        return Some(bitmaps.entry(slot).or_insert_with(|| Held { handle, ..Held::default() }));
    }
    bitmaps.get_mut(&slot).filter(|held| held.handle == handle)
}

/// 在底座存像素的位图（[`Target::Bitmap`]）的 `r` 上画。问好画在哪以后被别的线程删了的不画，答 false：
/// 真 Windows 对没了的位图答失败，不会画到顶了它那一格的新位图上（rv101 第 5 条）
fn draw_in(
    bitmaps: &mut HashMap<u32, Held>,
    (handle, width, height, mono): (u32, i32, i32, bool),
    r: Rect,
    f: impl FnOnce(&mut Surface, Rect),
) -> bool {
    let Some(held) = held_in(bitmaps, handle) else { return false };
    let surface = held.surface.get_or_insert_with(|| Surface::blank(width, height, 0));
    // 重用次数只有 8 位，绕一圈又对上了的看大小
    if (surface.width, surface.height) != (width, height) {
        return false;
    }
    f(surface, r);
    if mono {
        let w = surface.width as usize;
        for row in r.top as usize..r.bottom as usize {
            for p in &mut surface.pixels[row * w + r.left as usize..row * w + r.right as usize] {
                *p = mono_pixel(*p);
            }
        }
    }
    true
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn bitmaps(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Held>> {
        self.paint.bitmaps.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 放进 GDI 对象表，答句柄；表还没放、满了答 None
    pub(in crate::calls) fn add_object(&self, object: GdiObject) -> Option<u32> {
        self.enter_object(object, 0)
    }

    /// 表里这个句柄的对象和完整句柄
    pub(in crate::calls) fn object_of(&self, handle: u32) -> Option<(GdiObject, u32)> {
        self.gdi.lock().unwrap_or_else(PoisonError::into_inner).as_ref()?.find_full(handle)
    }

    /// 位图画在哪、多大
    pub(super) fn bitmap_target(&self, handle: u32) -> Option<(Target, Rect)> {
        let info = self.bitmap_info(handle)?;
        Some((info.target, info.bounds))
    }

    fn bitmap_info(&self, handle: u32) -> Option<BitmapInfo> {
        // 地址和代数要在同一次查表里取，否则可能给旧地址配上新代数。
        let gdi = self.gdi.lock().unwrap_or_else(PoisonError::into_inner);
        let (object @ GdiObject::Bitmap { width, height, bpp, bits, top_down, masks, pitch }, full) =
            gdi.as_ref()?.find_full(handle)?
        else {
            return None;
        };
        let bounds = Rect { left: 0, top: 0, right: width, bottom: height };
        let target = if bits != 0 {
            let masks = match (masks, bpp) {
                ([0, 0, 0], 16) => base_nt::dib::RGB555,
                ([0, 0, 0], _) => base_nt::dib::STANDARD,
                (given, _) => given,
            };
            Target::Dib(Dib {
                generation: *self.paint.dib_lives.slot(full).read().unwrap_or_else(PoisonError::into_inner),
                bits,
                height,
                bpp,
                stride: if pitch == 0 { object.row_bytes() } else { pitch },
                top_down,
                masks,
                handle: full,
                by_number: false,
            })
        } else {
            Target::Bitmap { handle: full, width, height, mono: bpp == 1 }
        };
        Some(BitmapInfo { target, bounds, bpp, lent: pitch != 0 })
    }

    /// DC 画在哪：哪块像素、DC 坐标的 (0, 0) 在那块像素的哪里、能画的那块（像素坐标）。屏幕 DC（还没有桌面的画面）、
    /// 窗口没了答 None
    pub(super) fn pixels_of(&self, dc: &Dc) -> Option<(Target, (i32, i32), Rect)> {
        self.place_of(dc).map(|place| (place.target, place.to, place.bounds))
    }

    /// 同 [`Self::pixels_of`]，裁剪的区域也答：算一遍要看所有的兄弟、子窗口，一次画里只问一回
    pub(super) fn place_of(&self, dc: &Dc) -> Option<Place> {
        let (target, device, bounds) = self.base_pixels(dc)?;
        let (bounds, mask) = self.clip_target(dc, device, bounds);
        let to = (device.0.wrapping_add(dc.shift.0), device.1.wrapping_add(dc.shift.1));
        Some(Place { target, to, bounds, mask })
    }

    /// 拷贝的来源：裁剪不管（文档「BitBlt」只裁目标），原点照挪
    /// 整个屏幕的 DC 也读得了（截图、取色）：看得到的只有这个程序自己的窗口
    pub(super) fn source_pixels_of(&self, dc: &Dc) -> Option<(Target, (i32, i32), Rect)> {
        if dc.window == 0 && !dc.memory && !dc.printing && !dc.recording {
            return Some((Target::Screen, dc.shift, self.caller_screen().all));
        }
        // 正在画的（BeginPaint、擦背景的 DC），要重画的那块只管画，不管读：那块以外的照样读得到（twenty/readback.c 的 paint outside）。
        // Java 的 Swing 在窗口自己的 DC 上先读回、混好再写，读不到就把上一回的内容写上去了。锁着不画的窗口照旧读不到
        let (target, device, bounds) = match dc.painting && !self.is_locked(dc.window) {
            true => self.base_pixels(&Dc { clip: None, ..*dc })?,
            false => self.base_pixels(dc)?,
        };
        Some((target, (device.0.wrapping_add(dc.shift.0), device.1.wrapping_add(dc.shift.1)), bounds))
    }

    /// 画在哪：设备坐标到那块像素的偏移、能画的那块（裁剪、原点都还没算）
    pub(super) fn base_pixels(&self, dc: &Dc) -> Option<(Target, (i32, i32), Rect)> {
        if dc.memory {
            let (target, bounds) = self.bitmap_target(dc.bitmap)?;
            return Some((target, (0, 0), bounds));
        }
        if dc.window == 0 {
            return None;
        }
        let ((x, y), bounds) = self.dc_place(dc)?;
        let (target, area) = match self.windows.canvas_root(u64::from(dc.window)) {
            Some(top) => {
                let area = self.canvas_area(top)?;
                if self.windows.with(u64::from(top), |w| w.layer.is_updated())? {
                    // 画面是程序交来的：窗口的 DC 一点也画不上、读不出（真 Windows 的 `Window/layered_update_dc`、`layered_update_draw`）
                    return Some((Target::Canvas(top), area.local((x, y)), Rect::default()));
                }
                (Target::Canvas(top), area)
            }
            None => self.far_view(dc).map(|(process, view)| (Target::Afar(process, view.top), view.area))?,
        };
        let on = intersect(&bounds, &area).seen_from(area.left, area.top);
        Some((target, area.local((x, y)), on))
    }

    /// `r`（在那块像素里）的像素，一行行从上往下
    fn read_pixels(&self, target: Target, r: Rect) -> Vec<u32> {
        let mut out = Vec::new();
        self.read_pixels_into(target, r, &mut out);
        out
    }

    /// 同 [`Self::read_pixels`]（别的模块用）
    pub(super) fn pixels_in(&self, target: Target, r: Rect) -> Vec<u32> {
        self.read_pixels(target, r)
    }

    /// GetDC 的客户区原点在画面里可能有偏移。只覆盖和 GL 图层相交的部分。
    fn read_front(&self, top: u32, front: &crate::cocoa::surfaces::Surface, r: Rect, out: &mut [u32]) {
        let Some((x, y)) = self.windows.with(top.into(), |w| {
            let area = w.canvas();
            (w.client.left.saturating_sub(area.left), w.client.top.saturating_sub(area.top))
        }) else {
            return;
        };
        let whole = Rect {
            left: x,
            top: y,
            right: x.saturating_add(front.width as i32),
            bottom: y.saturating_add(front.height as i32),
        };
        let part = intersect(&r, &whole);
        if is_empty(&part) {
            return;
        }
        let Some(pixels) =
            front.read_region((part.left - x) as u32, (part.top - y) as u32, part.width() as u32, part.height() as u32)
        else {
            return;
        };
        let left = (part.left - r.left) as usize;
        let rows = out.chunks_exact_mut(r.width() as usize).skip((part.top - r.top) as usize);
        for (dst, src) in rows.zip(pixels.chunks_exact(part.width() as usize)) {
            if let Some(to) = dst.get_mut(left..left + src.len()) {
                to.copy_from_slice(src);
            }
        }
    }

    /// 同 [`Self::read_pixels`]，放进 `out`（先清空）。位图已经被别的线程删了的读到的是黑的、答 false
    fn read_pixels_into(&self, target: Target, r: Rect, out: &mut Vec<u32>) -> bool {
        let count = r.width().max(0) as usize * r.height().max(0) as usize;
        let blank = |out: &mut Vec<u32>, color| {
            out.clear();
            out.resize(count, pixel(color));
        };
        match target {
            Target::Canvas(top) => {
                // GetPixel、BitBlt 读的是客户区里上屏的画面。没有 GL 图层仍从窗口自己那份读。
                let front = crate::opengl::front(top);
                let canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
                match canvases.get(&top).and_then(|c| c.surface.as_ref()) {
                    // 窗口变大了还没画的那一截也是（[`Surface::resize`]）
                    Some(surface) => surface.read_whole(r, pixel(0xff_ffff), out),
                    // 还没画过的窗口是白的（和 Mac 那边显示的一样）
                    None => blank(out, 0xff_ffff),
                }
                drop(canvases);
                if let Some(front) = front {
                    self.read_front(top, &front, r, out);
                }
            }
            Target::Bitmap { handle, .. } => match held_in(&mut self.bitmaps(), handle).map(|h| h.surface.as_ref()) {
                Some(Some(surface)) => surface.read_whole(r, 0, out),
                // 还没画过的位图是黑的
                Some(None) => blank(out, 0),
                None => {
                    blank(out, 0);
                    return false;
                }
            },
            Target::Screen if self.physical_desktop() => *out = self.desktop_pixels(r),
            Target::Screen => *out = self.screen_pixels(r, self.caller_scale()),
            Target::Dib(dib) => {
                let Some(live) = self.paint.dib_lives.access(&dib) else {
                    blank(out, 0);
                    return false;
                };
                self.dib_read(&live, r, out);
            }
            Target::Afar(process, top) => self.read_afar(process, top, r, out),
        }
        true
    }

    /// 在那块像素的 `r` 上画（`f` 拿到画面和 `r` 在画面里的位置）。位图已经被别的线程删了的不画、答 false
    pub(super) fn edit(&self, target: Target, r: Rect, f: impl FnOnce(&mut Surface, Rect)) -> bool {
        match target {
            Target::Canvas(top) => {
                let Some(area) = self.canvas_area(top) else { return true };
                let mut canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
                let canvas = canvases.entry(top).or_default();
                let surface = canvas.surface.get_or_insert_with(|| Surface::new(area.width(), area.height()));
                surface.resize(area.width(), area.height());
                f(surface, r);
            }
            Target::Bitmap { handle, width, height, mono } => {
                return draw_in(&mut self.bitmaps(), (handle, width, height, mono), r, f);
            }
            Target::Screen => {}
            Target::Dib(dib) => {
                // Window/dibsec_delete、dibpal_*：带表的先保留原号码。画时不借像素，
                // 写回时无论画的是颜色还是号码，都要重新核对代数。
                let raw = Dib { by_number: true, ..dib };
                let mut pixels = Vec::new();
                {
                    let Some(live) = self.paint.dib_lives.access(&raw) else { return false };
                    self.dib_read(&live, r, &mut pixels);
                }
                let mut surface = Surface { width: r.width(), height: r.height(), pixels, dirty: Rect::default() };
                let at = Rect { left: 0, top: 0, right: r.width(), bottom: r.height() };
                if dib.has_table() && !dib.by_number {
                    let Some(table) = self.table_of(&target) else { return false };
                    table::edit_colors(&table, &mut surface, at, f);
                } else {
                    f(&mut surface, at);
                }
                let Some(live) = self.paint.dib_lives.access(&raw) else { return false };
                self.dib_write(&live, r, &surface.pixels);
            }
            Target::Afar(process, top) => self.edit_afar((process, top), r, None, f),
        }
        true
    }

    /// Window/memdc_dib、al_stretchdi_rgb：标准 32 位 DIB 连最高字节一起读。
    /// 行没给或安全拷贝没读全时整行清零，不让上回的像素留下来。
    fn read_row32(&self, at: Option<u64>, line: &mut [u32]) {
        // 安全：u32 的每种字节都是合法的值，u8 不用对齐。Mac 和 Windows 都是小端。
        let size = std::mem::size_of_val(line);
        let bytes = unsafe { std::slice::from_raw_parts_mut(line.as_mut_ptr().cast::<u8>(), size) };
        if !at.is_some_and(|address| self.memory.read(address, bytes)) {
            line.fill(0);
        }
    }

    /// DIB 里 `r` 的像素放进 `out`（先清空；32 位、24 位：B、G、R 各一个字节，32 位多一个 alpha）。
    /// 32 位的和画面的像素一样摆（Mac、Windows 都是小端），整行直接读进 `out`，最高字节原样留着（ADR 0287）。有颜色表的照 [`table`]
    fn dib_read(&self, live: &LiveDib<'_>, r: Rect, out: &mut Vec<u32>) {
        let dib = live.dib;
        if dib.has_table() {
            return self.table_read(live, r, out);
        }
        let (w, h) = (r.width().max(0) as usize, r.height().max(0) as usize);
        if dib.standard32() {
            // Window/memdc_dib：每行重读程序的像素。接着用上次的缓冲，读不全仍整行清零，
            // 不在安全拷贝之前先清一遍整张图。
            out.resize(w * h, 0);
            for (n, row) in (r.top..r.bottom).enumerate() {
                let line = &mut out[n * w..n * w + w];
                self.read_row32(Some(live.at(row, r.left)), line);
            }
            return;
        }
        out.clear();
        let size = usize::from(dib.bpp / 8);
        let mut line = vec![0u8; w * size];
        out.reserve(w * h);
        for row in r.top..r.bottom {
            if !self.memory.read(live.at(row, r.left), &mut line) {
                line.fill(0);
            }
            base_nt::dib::decode_colors(dib.bpp, &dib.masks, &line, out);
        }
    }

    /// Window/memdc_dib、draw_alpha_image：标准 32 位 DIB 一行照原样写，方向和行距照 LiveDib::at。
    /// 调用方已核对位图的代数并借着像素；程序改过页的权限仍走安全拷贝。
    fn write_row32(&self, live: &LiveDib<'_>, row: i32, left: i32, line: &[u32]) {
        // 安全：同 read_row32
        let bytes = unsafe { std::slice::from_raw_parts(line.as_ptr().cast::<u8>(), std::mem::size_of_val(line)) };
        self.memory.write(live.at(row, left), bytes);
    }

    /// Window/memdc_fill、memdc_dib：实心 PATCOPY 的最高字节清零。目标已按区域切好，只要一行颜色。
    pub(super) fn fill_dib32(&self, dib: &Dib, pieces: &[Rect], color: u32) {
        let mut line = Vec::new();
        let Some(live) = self.paint.dib_lives.access(dib) else { return };
        for r in pieces {
            line.resize(r.width() as usize, color & 0x00ff_ffff);
            for row in r.top..r.bottom {
                self.write_row32(&live, row, r.left, &line);
            }
        }
    }

    /// 把像素写回 DIB 的 `r`：32 位的最高字节照写（GDI 画的是 0，真 Windows 的 Window/memdc_dib；SRCCOPY 拷来的 alpha 留着，
    /// Window/draw_alpha_image）。有颜色表的 `pixels` 是号码
    fn dib_write(&self, live: &LiveDib<'_>, r: Rect, pixels: &[u32]) {
        let dib = live.dib;
        if dib.has_table() {
            return self.put_numbers(live, r, pixels);
        }
        let (size, w) = (usize::from(dib.bpp / 8), r.width().max(0) as usize);
        if dib.standard32() {
            for (n, row) in (r.top..r.bottom).enumerate() {
                let line = &pixels[n * w..n * w + w];
                self.write_row32(live, row, r.left, line);
            }
            return;
        }
        let mut line = vec![0u8; w * size];
        for (n, row) in (r.top..r.bottom).enumerate() {
            for (i, &p) in pixels[n * w..n * w + w].iter().enumerate() {
                let at = &mut line[i * size..i * size + size];
                match size {
                    3 => at.copy_from_slice(&p.to_le_bytes()[..3]),
                    _ => at.copy_from_slice(&base_nt::dib::pack(p, &dib.masks).to_le_bytes()[..size]),
                }
            }
            self.memory.write(live.at(row, r.left), &line);
        }
    }

    /// 在 DC 上画，画在哪已经问好了（[`Self::place_of`]，屏幕 DC 没有）：`rect` 是 DC 坐标，裁到能画的那块里，`f` 在那块像素上画。
    /// 窗口的不在 BeginPaint 里的画完马上上屏
    pub(super) fn paint_in(&self, dc: &Dc, place: &Place, rect: Rect, f: impl FnOnce(&mut Surface, Rect)) {
        let &Place { target, to: (x, y), bounds, ref mask } = place;
        let r = intersect(&offset(&rect, x, y), &bounds);
        if is_empty(&r) {
            return;
        }
        self.note_pixels(dc, r);
        self.edit_in(mask.as_ref(), target, r, f);
        if let Target::Canvas(top) = target {
            if !dc.painting {
                self.present(top);
            }
        }
    }

    /// DC 属性里的一个颜色（文字颜色、背景颜色，gdi32 自己写）
    pub(super) fn attr_color(&self, dc: &Dc, at: usize) -> u32 {
        let mut b = [0u8; 4];
        if self.memory.read(dc.attr + at as u64, &mut b) {
            u32::from_le_bytes(b)
        } else {
            0
        }
    }

    /// DC 画的是不是单色位图
    fn is_mono(target: &Target) -> bool {
        matches!(target, Target::Bitmap { mono: true, .. })
    }

    /// 同 [`Self::is_mono`]（别的模块用）
    pub(super) fn is_mono_target(target: &Target) -> bool {
        Self::is_mono(target)
    }

    /// DC 选着哪个调色板；不是 DC 的答 0（当默认的）
    fn palette_of(&self, hdc: u64) -> u32 {
        self.find_dc(hdc).map_or(0, |dc| dc.palette)
    }

    /// `NtGdiCreateSolidBrush(颜色, 画刷)`（文档「CreateSolidBrush」）：答新画刷；第二个参数 Wine 不用
    pub(crate) fn create_solid_brush(&self, a: &Arguments) -> Status {
        let brush = GdiObject::Brush { style: base_nt::gdi::BS_SOLID, color: a.get(0) as u32 };
        Status(self.add_object(brush).unwrap_or(0))
    }

    /// `NtGdiCreatePatternBrushInternal(位图, 给画笔用, 是不是 8×8)`（文档「CreatePatternBrush」）：当场把位图的像素抄下来，
    /// 以后改了、删了位图都不管它（Window/pattern_copied）；不是位图答 0（Window/pattern_bad）。后两个参数用不上
    pub(crate) fn create_pattern_brush(&self, a: &Arguments) -> Status {
        let bitmap = a.get(0) as u32;
        let Some((target, whole)) = self.bitmap_target(bitmap) else { return Status(0) };
        let tile = Tile {
            width: whole.width(),
            height: whole.height(),
            pixels: self.read_pixels(target, whole),
            holes: false,
        };
        if is_empty(&whole) || tile.pixels.len() != tile.width as usize * tile.height as usize {
            return Status(0);
        }
        let Some(handle) =
            self.add_object(GdiObject::Pattern { style: base_nt::gdi::BS_PATTERN, color: 0, hatch: u64::from(bitmap) })
        else {
            return Status(0);
        };
        let mut tiles = self.paint.tiles.lock().unwrap_or_else(PoisonError::into_inner);
        let dye = if Self::is_mono(&target) { brush::Dye::Mono } else { brush::Dye::Own };
        tiles.insert(handle & 0xffff, (std::sync::Arc::new(tile), dye));
        Status(handle)
    }

    /// 删掉的图案画刷：图案的像素也放掉
    pub(crate) fn forget_tile(&self, handle: u32) {
        self.paint.tiles.lock().unwrap_or_else(PoisonError::into_inner).remove(&(handle & 0xffff));
    }

    /// `NtGdiCreateCompatibleDC(DC)`（文档「CreateCompatibleDC」）：给 0 是跟屏幕一样的；给的 DC 认不得答 0
    pub(crate) fn create_compatible_dc(&self, a: &Arguments) -> Status {
        let from = self.find_dc(a.get(0));
        if a.get(0) != 0 && from.is_none() {
            return Status(0);
        }
        let handle = self.new_memory_dc().unwrap_or(0);
        if let Some((from, made)) = from.zip(self.find_dc(u64::from(handle))) {
            self.follow_layout(&from, &made);
        }
        Status(handle)
    }

    /// 新建一张底座存像素的位图（全黑），答句柄
    fn new_bitmap(&self, width: i32, height: i32, bpp: u16) -> Option<u32> {
        self.bitmap_with_bits(width, height, bpp, 0)
    }

    /// Window/memdc_create_bitmap、draw_alpha_image：先读初值，建好整张画面再放进位图表。
    /// 读不全仍留黑底。读程序内存、解码都不用拿着位图表的锁。
    fn bitmap_with_bits(&self, width: i32, height: i32, bpp: u16, bits: u64) -> Option<u32> {
        if width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > MOST_PIXELS {
            return None;
        }
        let handle = self.add_object(GdiObject::Bitmap {
            width,
            height,
            bpp,
            bits: 0,
            top_down: false,
            masks: [0; 3],
            pitch: 0,
        })?;
        let initial = match (bits, bpp) {
            (0, _) => None,
            (_, 1 | 24 | 32) => {
                let mut data = vec![0; base_nt::gdi::ddb_stride(width, bpp) * height as usize];
                if self.memory.read(bits, &mut data) {
                    stretch::decode_ddb(width, bpp, &data)
                } else {
                    None
                }
            }
            _ => {
                self.not_done("NtGdiCreateBitmap", u32::from(bpp), Some("这种位数给的像素"));
                None
            }
        };
        let surface = match initial {
            Some(pixels) => Surface { width, height, pixels, dirty: Rect::default() },
            None => Surface::blank(width, height, 0),
        };
        self.bitmaps().insert(handle & 0xffff, Held { handle, surface: Some(surface), ..Held::default() });
        Some(handle)
    }

    /// 库存的 1×1 单色位图
    fn default_bitmap(&self) -> u32 {
        let gdi = self.gdi.lock().unwrap_or_else(PoisonError::into_inner);
        gdi.as_ref().map_or(0, |t| Self::stock_handle(t, crate::wine::DEFAULT_BITMAP_STOCK))
    }

    /// `NtGdiCreateCompatibleBitmap(DC, 宽, 高)`（文档「CreateCompatibleBitmap」）：跟着 DC 的样子——窗口、屏幕的是 32 位；
    /// 内存 DC 的跟着它选着的位图（还选着单色那张的建单色的，选着 DIB section 的建一样的 DIB section）。
    /// 宽高有一个是 0 答库存的 1×1 单色位图；DC 认不得、负的、太大答 0
    pub(crate) fn create_compatible_bitmap(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let (width, height) = (a.get(1) as u32 as i32, a.get(2) as u32 as i32);
        if width == 0 || height == 0 {
            return Status(self.default_bitmap());
        }
        let selected = if dc.memory { self.object_of(dc.bitmap).map(|(o, _)| o) } else { None };
        let handle = match selected {
            // 拿内存建的 DC：给普通的位图，位数跟着它的（真 Windows 2025，dcmem.c 的 bits_*）
            Some(GdiObject::Bitmap { bpp, pitch, .. }) if pitch != 0 => self.new_bitmap(width, height, bpp),
            Some(GdiObject::Bitmap { bpp, bits, top_down, masks, .. }) if bits != 0 => {
                let made = self.new_dib(width, if top_down { -height } else { height }, bpp, masks);
                if let Some(made) = made {
                    self.copy_table(dc.bitmap, made);
                }
                made
            }
            Some(GdiObject::Bitmap { bpp: 1, .. }) => self.new_bitmap(width, height, 1),
            _ => self.new_bitmap(width, height, 32),
        };
        Status(handle.unwrap_or(0))
    }

    /// `NtGdiCreateBitmap(宽, 高, 面数, 每像素位数, 像素)`（文档「CreateBitmap」）：像素一行对齐到 2 个字节，单色的 1 是白、
    /// 0 是黑，24、32 位的是 B、G、R（32 位多一个不用的）。宽高有一个是 0 答库存的 1×1 单色位图；
    /// 别的位数先不读给的像素（说一次）
    pub(crate) fn create_bitmap(&self, a: &Arguments) -> Status {
        let (width, height) = (a.get(0) as u32 as i32, a.get(1) as u32 as i32);
        let (planes, bpp, bits) = (a.get(2) as u32, a.get(3) as u32, a.get(4));
        if width == 0 || height == 0 {
            return Status(self.default_bitmap());
        }
        if planes != 1 || !matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32) {
            return Status(0);
        }
        Status(self.bitmap_with_bits(width, height, bpp as u16, bits).unwrap_or(0))
    }

    /// 新建一张 DIB section：像素放在程序内存里（新要的一块，全是 0），答句柄。`height` 是负的从上往下，
    /// `masks` 是 BI_BITFIELDS 的掩码（BI_RGB 的给 0）
    pub(super) fn new_dib(&self, width: i32, height: i32, bpp: u16, masks: [u32; 3]) -> Option<u32> {
        self.new_dib_in(width, height, bpp, masks, None)
    }

    /// 同上；`mapped` 给了（程序的句柄、偏移）的，像素放在那个文件映射的偏移处：底座自己映射一个视图（偏移往下取整到 64 KB 起，
    /// 文档「MapViewOfFile」），删位图时还回去。映射认不得、放不下答 None
    fn new_dib_in(
        &self,
        width: i32,
        height: i32,
        bpp: u16,
        masks: [u32; 3],
        mapped: Option<(u64, u32)>,
    ) -> Option<u32> {
        let (top_down, rows) = (height < 0, height.checked_abs()?);
        if width <= 0 || rows == 0 || i64::from(width) * i64::from(rows) > MOST_PIXELS {
            return None;
        }
        let object = GdiObject::Bitmap { width, height: rows, bpp, bits: 1, top_down, masks, pitch: 0 };
        let size = object.row_bytes() as u64 * rows as u64;
        let (bits, mapped) = match mapped {
            None => (
                self.space
                    .allocate(0, base_nt::wow::zero_bits(), size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE)
                    .ok()?
                    .start,
                None,
            ),
            Some((handle, offset)) => {
                let section = base_nt::section::find(
                    &self.handles,
                    handle as base_nt::handles::Handle,
                    base_nt::section::Rights::handle_access(PAGE_READWRITE),
                )
                .ok()?;
                let skip = u64::from(offset) & 0xffff;
                let call = base_nt::space::MapView {
                    base: 0,
                    zero_bits: base_nt::wow::zero_bits(),
                    commit_size: 0,
                    offset: u64::from(offset) - skip,
                    size: skip + size,
                    top_down: false,
                    protect: PAGE_READWRITE,
                };
                let (view, _) = self.space.map_view(&section, call).ok()?;
                (view.start + skip, Some(Mapped { handle, offset, view: view.start }))
            }
        };
        let give_back = || match mapped {
            Some(m) => drop(self.space.unmap_view(m.view)),
            None => drop(self.space.free(bits, 0, base_nt::space::MEM_RELEASE)),
        };
        let Some(handle) =
            self.add_object(GdiObject::Bitmap { width, height: rows, bpp, bits, top_down, masks, pitch: 0 })
        else {
            give_back();
            return None;
        };
        self.bitmaps().insert(handle & 0xffff, Held { handle, mapped, ..Held::default() });
        Some(handle)
    }

    /// 像素放在文件映射里的 DIB section 建的时候给的（句柄、偏移），别的（0, 0）
    pub(crate) fn mapped_section(&self, handle: u32) -> (u64, u32) {
        self.bitmaps().get(&(handle & 0xffff)).and_then(|h| h.mapped).map_or((0, 0), |m| (m.handle, m.offset))
    }

    /// `NtGdiCreateDIBSection(DC, 文件映射, 偏移, BITMAPINFO *, 颜色用法, 头大小, 标志, 颜色空间, void **像素)`
    /// （文档「CreateDIBSection」）：答新位图，像素的地址写进最后一个参数。做 BI_RGB 的各种位数（1、4、8 位的带颜色表，
    /// 给少了的后面当黑，Window/dibpal_used）和 BI_BITFIELDS 的 16、32 位，像素放在新要的内存里，给了文件映射的放在映射的那个偏移处；别的位数和压缩说一次、答 0
    pub(crate) fn create_dib_section(&self, a: &Arguments) -> Status {
        let mut header = [0u8; INFO_HEADER_SIZE as usize];
        if !self.memory.read(a.get(3), &mut header) {
            return Status(0);
        }
        let word = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
        let (size, width, height) = (word(0), word(4) as i32, word(8) as i32);
        let (planes, bpp, compression) =
            (u16::from_le_bytes([header[12], header[13]]), u16::from_le_bytes([header[14], header[15]]), word(16));
        if size < INFO_HEADER_SIZE || planes != 1 || width <= 0 || height == 0 {
            return Status(0);
        }
        // BI_BITFIELDS 的 16、32 位照给的掩码存（SDL 的软件渲染照屏幕的格式要 32 位标准掩码的，ADR 0291）。真 Windows 的
        // `Window/dm_bitfields_*`：24 位的答 0、不设错误码，掩码全是 0 的答 0、错误码 87
        let mut masks = [0u32; 3];
        if compression == base_nt::dib::BI_BITFIELDS {
            if !matches!(bpp, 16 | 32) {
                return Status(0);
            }
            let mut raw = [0u8; 12];
            if !self.memory.read(a.get(3) + u64::from(base_nt::dib::INFO_HEADER), &mut raw) {
                return Status(0);
            }
            masks = [0, 4, 8].map(|i| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap()));
            if masks == [0; 3] {
                self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
                return Status(0);
            }
        }
        if !(compression == BI_RGB || compression == base_nt::dib::BI_BITFIELDS)
            || !matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32)
        {
            self.not_done("NtGdiCreateDIBSection", u32::from(bpp) | compression << 16, Some("这种位数或压缩"));
            return Status(0);
        }
        // 颜色用法只认 0、1；拿调色板下标做颜色表的要有 DC（`PalUse/section_*`）
        let usage = a.get(4) as u32;
        if usage > table::DIB_PAL_COLORS
            || usage == table::DIB_PAL_COLORS && bpp <= 8 && self.find_dc(a.get(0)).is_none()
        {
            if a.get(8) != 0 {
                self.memory.write(a.get(8), &0u64.to_le_bytes());
            }
            self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            return Status(0);
        }
        let table = if bpp <= 8 {
            let all = 1usize << bpp;
            let used = match word(32) as usize {
                0 => all,
                used => used.min(all),
            };
            let palette = self.palette_of(a.get(0));
            let Some(mut table) = self.read_table(a.get(3) + u64::from(size), a.get(4) as u32, used, palette) else {
                return Status(0);
            };
            table.resize(all, 0);
            Some(std::sync::Arc::new(table))
        } else {
            None
        };
        // 给了文件映射的，像素在映射的这个偏移处（文档「CreateDIBSection」的 hSection、dwOffset）。真 Windows 的 `Window/dibsec_*`：
        // 偏移不是 4 的倍数的答 0、错误码不动；映射放不下、只读的答 0、错误码 87
        let mapped = (a.get(1) != 0).then(|| (a.get(1), a.get(2) as u32));
        if mapped.is_some_and(|(_, offset)| offset % 4 != 0) {
            return Status(0);
        }
        let Some(handle) = self.new_dib_in(width, height, bpp, masks, mapped) else {
            if mapped.is_some() {
                self.set_last_error(base_nt::class::ERROR_INVALID_PARAMETER);
            }
            return Status(0);
        };
        if let Some(table) = table {
            self.keep_table(handle, table);
        }
        if a.get(8) != 0 {
            let bits = match self.object_of(handle) {
                Some((GdiObject::Bitmap { bits, .. }, _)) => bits,
                _ => 0,
            };
            self.memory.write(a.get(8), &bits.to_le_bytes());
        }
        Status(handle)
    }

    /// `NtGdiSelectBitmap(DC, 位图)`（文档「SelectObject」）：只有内存 DC 能选位图；已经选进别的 DC 的答 0（库存的那张不算）。
    /// 答原来选着的
    pub(crate) fn select_bitmap(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        Status(self.select_bitmap_into(&dc, a.get(1) as u32))
    }

    /// 位图选进内存 DC，答以前选着的；不是内存 DC、不是位图、选在别的 DC 里答 0
    pub(super) fn select_bitmap_into(&self, dc: &Dc, bitmap: u32) -> u32 {
        if !dc.memory {
            return 0;
        }
        let Some((GdiObject::Bitmap { width, height, .. }, full)) = self.object_of(bitmap) else {
            return 0;
        };
        // Window/memdc_select：换入、换出和 DC 里的记录必须一起改。另一条线程可能已换过，或连 DC 都放掉了。
        let mut dcs = self.dcs();
        let Some(kept) = dcs.get_mut(&(dc.handle & 0xffff)).filter(|k| k.handle == dc.handle) else { return 0 };
        let old = kept.bitmap;
        if full == old {
            return full;
        }
        // dcmem 的 select_other：程序借给 DC 的那张换不掉。
        if self.is_lent(old) {
            return 0;
        }
        {
            let mut bitmaps = self.bitmaps();
            if full & crate::wine::GDI_STOCK_FLAG == 0 {
                let Some(held) = held_in(&mut bitmaps, full) else { return 0 };
                if held.selected.is_some_and(|s| s != dc.handle) {
                    return 0;
                }
                held.selected = Some(dc.handle);
            }
            if let Some(previous) = held_in(&mut bitmaps, old) {
                if previous.selected == Some(dc.handle) {
                    previous.selected = None;
                }
            }
            kept.bitmap = full;
        }
        let visible = Rect { left: 0, top: 0, right: width, bottom: height };
        self.memory.write(kept.attr + crate::wine::dc_attr::VIS_RECT as u64, &rect_bytes(&visible));
        let mirrored = kept.mirrored;
        drop(dcs);
        if mirrored {
            self.refresh_map(dc.handle);
        }
        old
    }

    /// 内存 DC 放掉时，它选着的位图不再算选着
    pub(super) fn deselect(&self, dc: &Dc) {
        if let Some(held) = held_in(&mut self.bitmaps(), dc.bitmap) {
            if held.selected == Some(dc.handle) {
                held.selected = None;
            }
        }
    }

    /// 删位图：表里那一项空出来，DIB section 的内存还回去。库存的、还选在 DC 里的答成功、什么都不变
    /// （真 Windows 的 Window/memdc_delete：选着的 DeleteObject 答 1，DeleteDC 以后那张也还在）
    pub(crate) fn delete_bitmap(&self, handle: u32) -> bool {
        let Some((GdiObject::Bitmap { bits, .. }, handle)) = self.object_of(handle) else { return false };
        if handle & crate::wine::GDI_STOCK_FLAG != 0 {
            return true;
        }
        // Window/memdc_delete：查是否选着、撤掉可供选入的那一项不能分开。放锁后才等正在拷的几行。
        let held = {
            let mut bitmaps = self.bitmaps();
            let Some(held) = held_in(&mut bitmaps, handle) else { return false };
            if held.selected.is_some() {
                held.doomed = true;
                return true;
            }
            bitmaps.remove(&(handle & 0xffff))
        };
        self.leave_object(handle, |object| {
            if bits != 0 {
                self.paint.dib_lives.retire(handle);
            }
            if let Some(m) = held.and_then(|h| h.mapped) {
                let _ = self.space.unmap_view(m.view);
            } else if let GdiObject::Bitmap { bits, pitch, .. } = object {
                if bits != 0 && pitch == 0 {
                    let _ = self.space.free(bits, 0, base_nt::space::MEM_RELEASE);
                }
            }
        });
        true
    }

    /// `NtGdiGetPixel(DC, x, y)`（文档「GetPixel」）：答那个点的颜色；DC 认不得、点在能画的那块外面答 CLR_INVALID
    pub(crate) fn get_pixel(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(CLR_INVALID) };
        let pixels = if dc.window == 0 && !dc.memory { self.source_pixels_of(&dc) } else { self.pixels_of(&dc) };
        let Some((target, (x, y), bounds)) = pixels else { return Status(CLR_INVALID) };
        let (px, py) = match dc.map {
            Some(_) => dc.device_pixel((a.get(1) as u32 as i32, a.get(2) as u32 as i32)),
            None => (a.get(1) as u32 as i32, a.get(2) as u32 as i32),
        };
        let (px, py) = (px.saturating_add(x), py.saturating_add(y));
        let one = Rect { left: px, top: py, right: px.saturating_add(1), bottom: py.saturating_add(1) };
        // 在裁剪区外面的也是 CLR_INVALID（文档「GetPixel」，真 Windows 的 `Window/hidden_child_held`）
        if intersect(&one, &bounds) != one || self.clipped_out(&dc, a.get(1) as u32 as i32, a.get(2) as u32 as i32) {
            return Status(CLR_INVALID);
        }
        Status(self.read_pixels(target, one).first().map_or(CLR_INVALID, |&p| color(p)))
    }

    /// `NtGdiSetPixel(DC, x, y, 颜色)`（文档「SetPixel」）：画一个点，答实际画上的颜色（单色位图上是黑或白）；
    /// 点在外面、DC 画不了答 CLR_INVALID
    pub(crate) fn set_pixel(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(CLR_INVALID) };
        let (x, y, want) = (a.get(1) as u32 as i32, a.get(2) as u32 as i32, a.get(3) as u32);
        let (dc, (x, y)) = if dc.map.is_some() { (dc.flat(), dc.device_pixel((x, y))) } else { (dc, (x, y)) };
        let one = Rect { left: x, top: y, right: x.saturating_add(1), bottom: y.saturating_add(1) };
        let Some(place) = self.place_of(&dc) else { return Status(CLR_INVALID) };
        let at = offset(&one, place.to.0, place.to.1);
        if intersect(&at, &place.bounds) != at {
            return Status(CLR_INVALID);
        }
        let ink = self.ink(&dc, want);
        self.paint_in(&dc, &place, one, |s, r| {
            s.blt(r, &[], ink, 0xf0);
        });
        Status(self.read_pixels(place.target, at).first().map_or(CLR_INVALID, |&p| color(p)))
    }

    /// `NtGdiBitBlt(目标 DC, x, y, 宽, 高, 来源 DC, 来源 x, 来源 y, 光栅操作, 背景色, 标志)`（文档「BitBlt」）：
    /// 照光栅操作把来源那块和目标那块、目标 DC 的画刷合起来画到目标上。要来源的没给来源（或认不得）答 0；
    /// 两边都裁到各自能画的那块里。单色来源画到彩色上：黑的成目标 DC 的文字颜色、白的成背景颜色；
    /// 彩色来源画到单色上：和来源 DC 背景颜色一样的成白、别的成黑（文档「BitBlt」）
    pub(crate) fn bit_blt(&self, a: &Arguments) -> Status {
        // Window/memdc_negative、stretch_mirror 的 both：宽高带符号，两边一起挪。
        self.dc_blt(a, a.u32(3) as i32, a.u32(4) as i32, a.u32(8))
    }

    /// BitBlt 裁好、读好来源以后画：`r` 是目标那块（目标像素坐标），`source` 是接着用的缓冲
    #[allow(clippy::too_many_arguments)]
    pub(super) fn blt_with(
        &self,
        dst: &Dc,
        target: Target,
        bounds: Rect,
        mut r: Rect,
        src: Option<(Dc, i64, i64)>,
        rop: u8,
        source: &mut Vec<u32>,
        printing: Option<u32>,
    ) {
        let mut numbers = false;
        if let Some((src, x_src, y_src)) = src {
            let Some((from, (sx, sy), from_bounds)) = self.source_pixels_of(&src) else { return };
            // Window/memdc_blt 的 past：只拷两边都在图里的部分。来源可以是负坐标的副屏，
            // 先在宽整数里求两边的距离，平移完才截到设备坐标。
            let shift_x = x_src + i64::from(sx) - i64::from(r.left);
            let shift_y = y_src + i64::from(sy) - i64::from(r.top);
            let Some((visible, read)) = base_nt::stretch::copy_rects(r, bounds, from_bounds, shift_x, shift_y) else {
                return;
            };
            r = visible;
            numbers = self.same_table(&from, &target);
            let from = if numbers { from.by_number() } else { from };
            self.read_pixels_into(from, read, source);
            // dcomp 的 print 读合成后的画面。只叠到印出的副本，不能改窗口自己的 GDI 画布。
            if let (Some(hwnd), Target::Canvas(top)) = (printing, from) {
                if let Some(canvas) = self.canvas_area(top) {
                    self.lay_metal(hwnd, offset(&read, canvas.left, canvas.top), source);
                }
            }
            self.convert_source(dst, &src, &from, &target, source);
        } else {
            source.clear();
            r = intersect(&r, &bounds);
            if is_empty(&r) {
                return;
            }
        }
        let (brush, from) = self.pattern_for(dst, rop, &r);
        self.note_pixels(dst, r);
        self.draw_rop(dst, target, r, source, numbers, (&brush, from), rop);
        if let Target::Canvas(top) = target {
            if !dst.painting {
                self.present(top);
            }
        }
    }

    /// 光栅操作 `rop` 要的图案（DC 选着的画刷；不要图案的、空画刷是黑的）和 `r`（目标像素坐标）左上角的设备坐标
    fn pattern_for(&self, dst: &Dc, rop: u8, r: &Rect) -> (Brush, (i32, i32)) {
        let brush = if uses_pattern(rop) { self.brush_of(dst.brush, dst) } else { None };
        match (brush, self.pixels_of(dst)) {
            (Some(brush @ Brush::Tiled(..)), Some((_, to, _))) => (brush, Self::device_of(dst, to, r)),
            (brush, _) => (brush.unwrap_or(Brush::Color(0)), (0, 0)),
        }
    }

    fn convert_source(&self, dst: &Dc, src: &Dc, from: &Target, target: &Target, source: &mut [u32]) {
        if let Some(convert) = self.mono_conversion(dst, src, from, target) {
            source.iter_mut().for_each(|p| *p = convert(*p));
        }
    }

    /// 来源和目标一个单色一个彩色时换颜色（文档「BitBlt」）：单色来源画到彩色上，黑的成目标 DC 的文字颜色、白的成背景颜色；
    /// 彩色来源画到单色上，和来源 DC 背景颜色一样的成白、别的成黑；32 位的最高字节也要一样（颜色的是 0，真 Windows 的 `Window/al_to_mono`）
    fn mono_conversion(&self, dst: &Dc, src: &Dc, from: &Target, target: &Target) -> Option<impl Fn(u32) -> u32> {
        let (mask, key, equal, other) = match (Self::is_mono(from), Self::is_mono(target)) {
            (true, false) => {
                let text = self.ink(dst, self.attr_color(dst, crate::wine::dc_attr::TEXT_COLOR));
                let back = self.ink(dst, self.attr_color(dst, crate::wine::dc_attr::BACKGROUND_COLOR));
                (0x00ff_ffff, 0, text, back)
            }
            (false, true) => {
                let back = self.ink(src, self.attr_color(src, crate::wine::dc_attr::BACKGROUND_COLOR));
                (u32::MAX, back, 0x00ff_ffff, 0)
            }
            _ => return None,
        };
        Some(move |p| if p & mask == key { equal } else { other })
    }

    /// `NtGdiFlush()`（文档「GdiFlush」）：底座画的马上就画了，没有攒着的，答 1
    pub(crate) fn gdi_flush(&self, _: &Arguments) -> Status {
        Status(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_keeps_black_and_white() {
        let (white, black) = (pixel(0xff_ffff), pixel(0));
        assert_eq!(mono_pixel(pixel(0xff_ffff)), white);
        assert_eq!(mono_pixel(pixel(0)), black);
        assert_eq!(mono_pixel(pixel(0x1e140a)), black);
        assert_eq!(mono_pixel(pixel(0xc8c8c8)), white);
        assert_eq!(mono_pixel(pixel(0x7f8080)), white, "383");
        assert_eq!(mono_pixel(pixel(0x7f7f7f)), black, "381");
        assert_eq!(mono_pixel(pixel(0x00ff00)), black, "纯绿离黑近");
        assert_eq!(mono_pixel(pixel(0x00ffff)), white, "黄离白近");
    }

    /// 问好画在哪以后，别的线程把位图删了、同一格给了新的一张：不画、不多出一项，新的那张一点不变
    #[test]
    fn a_bitmap_deleted_before_drawing_is_left_alone() {
        const OLD: u32 = 0x0105_0010;
        const NEW: u32 = 0x0205_0010;
        let whole = Rect { left: 0, top: 0, right: 40, bottom: 30 };
        let draw = |bitmaps: &mut HashMap<u32, Held>| {
            draw_in(bitmaps, (OLD, 40, 30, true), whole, |s, _| s.pixels.fill(pixel(0xff_ffff)))
        };
        let made =
            |handle, width, height| Held { handle, surface: Some(Surface::blank(width, height, 0)), ..Held::default() };
        let mut bitmaps = HashMap::from([(OLD & 0xffff, made(OLD, 40, 30))]);
        assert!(draw(&mut bitmaps));
        assert_eq!(held_in(&mut bitmaps, OLD).unwrap().surface.as_ref().unwrap().pixels[7], pixel(0xff_ffff));
        bitmaps.clear();
        assert!(!draw(&mut bitmaps) && bitmaps.is_empty(), "删了，还没给别人");
        // 新的一张，和重用次数绕了一圈、句柄又一样的
        for handle in [NEW, OLD] {
            bitmaps.insert(handle & 0xffff, made(handle, 5, 4));
            assert!(!draw(&mut bitmaps));
            assert_eq!(bitmaps[&(handle & 0xffff)].surface.as_ref().unwrap().pixels, vec![pixel(0); 20]);
        }
    }
}

#[cfg(test)]
mod gdilife;
