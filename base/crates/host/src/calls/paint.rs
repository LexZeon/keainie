// SPDX-License-Identifier: LGPL-2.1-or-later
//! 画（ADR 0277）：DC、要画的地方、BeginPaint、画进窗口的画面、交给 Mac 窗口。
//!
//! - DC 是 GDI 对象表里的一项（类型 DC），UserPointer 指着程序内存里的一块 DC 属性（[`crate::wine::dc_attr`]），
//!   gdi32 的颜色、模式自己读写；画在哪、选了哪个画刷画笔记在这里（[`Dc`]）。
//! - 每个顶层窗口一块画面（[`base_nt::paint::Surface`]，客户区那么大，一个 Windows 像素一个点）：子窗口画在它父窗口那一块上，
//!   画框不画（Mac 窗口自己有）。画过的地方攒着，ReleaseDC、EndPaint 时（不在 BeginPaint 里的画完马上）交给 Mac 窗口，
//!   只拷变过的地方（[`base_nt::paint::Frames`]）。
//! - 要画的地方（[`base_nt::paint::Update`]）照真 Windows 的 `Window/paint_*`：看不见的窗口不记；
//!   看得见、有要画的地方，队列里就有 WM_PAINT（[`base_nt::queue::Queue::set_paint`]）。
//! - 内存 DC、位图、BitBlt 在 [`bitmap`]（ADR 0281）。

use std::collections::HashMap;
use std::sync::PoisonError;

use base_nt::gdi::Object as GdiObject;
use base_nt::metrics::Rect;
use base_nt::paint::{
    intersect, is_empty, offset, pixel, uses_pattern, uses_source, Brush, Fill, Frames, Surface, Tile,
};
use base_nt::region::{Region, RGN_AND};
use base_nt::window::Near;

use super::*;

mod afar;
mod bitmap;
mod caret;
mod carry;
mod clip;
mod frame;
pub(super) mod layered;
mod locked;
mod map;
mod palette;
pub(super) mod panels;
mod private;
mod redraw;
mod scrolling;
mod state;

/// 程序内存里一次要多少放 DC 属性（一块放 341 个）
const ATTR_BLOCK: u64 = 0x1_0000;
/// 文档「PAINTSTRUCT」在 64 位程序里：hdc 8、fErase 4、rcPaint 16、fRestore 4、fIncUpdate 4、rgbReserved 32，对齐到 72
const PAINT_STRUCT_SIZE: usize = 72;
/// 文档「GetDCEx」的标志
const DCX_WINDOW: u32 = 0x1;
const DCX_CLIPCHILDREN: u32 = 0x8;
const DCX_EXCLUDERGN: u32 = 0x40;
const DCX_INTERSECTRGN: u32 = 0x80;
/// 照窗口样式（文档没写，Wine 的 ntuser.h 有这一位；GetDC 就是照样式的）
const DCX_USESTYLE: u32 = 0x1_0000;
/// 文档「GetObjectType」不认的句柄
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;

thread_local! {
    /// 正在 [`Calls::put_off_paint`] 里头：该看队列里要不要 WM_PAINT 的窗口
    static PUT_OFF: std::cell::RefCell<Option<Vec<u32>>> = const { std::cell::RefCell::new(None) };
}

/// 底座记着的一个 DC
#[derive(Clone, Copy, Debug, Default)]
struct Dc {
    /// 完整的句柄（高 16 位是表里这一项的 Unique）
    handle: u32,
    /// 画在哪个窗口上；0 是整个屏幕
    window: u32,
    /// 整个窗口（GetWindowDC、DCX_WINDOW）：原点在窗口左上角；不然在客户区左上角
    whole: bool,
    /// 文档「Private Display Device Contexts」：跟着窗口活到销毁。
    private: bool,
    /// BeginPaint 给的：只画在要画的那块里（从 DC 的原点算：画到一半窗口被挪走，这块跟着走）
    clip: Option<Rect>,
    /// DC 属性在程序内存里的地址
    attr: u64,
    brush: u32,
    pen: u32,
    font: u32,
    bitmap: u32,
    palette: u32,
    /// BeginPaint 给的：画完不马上上屏，EndPaint 时一起
    painting: bool,
    /// 内存 DC（文档「CreateCompatibleDC」）：画在选着的位图上，`window` 是 0
    memory: bool,
    /// gdi32 只要这台设备的度量和状态，画的东西已经进 EMF（ADR 0334）。
    printing: bool,
    /// CreateEnhMetaFileW 的录制目标。可用打印设备作参考，但不属于打印作业。
    recording: bool,
    /// 虚线走到第几点（接着画的下一段节拍接着走，重新选笔也接着走；MoveToEx 从头来，ADR 0283）
    dash: u64,
    /// 逻辑坐标加多少是设备坐标（MM_TEXT：视口原点减窗口原点，ADR 0289）；有 `map` 的是 (0, 0)、不看它
    shift: (i32, i32),
    /// 不只是挪了整数个像素的：逻辑坐标怎么换成设备坐标（[`map`]）
    map: Option<base_nt::xform::Xform>,
    /// 世界变换（SetWorldTransform）；没有的是原样
    world: Option<base_nt::xform::Xform>,
    /// 从右往左的布局（SetLayout）
    mirrored: bool,
    /// SetTextJustification：多出来几个单位、分给几个空格
    justify: (i32, i32),
    /// 去不去掉子窗口：GetDCEx 不照窗口样式（没有 DCX_USESTYLE）的照它的标志，None 是照样式（WS_CLIPCHILDREN）
    clip_children: Option<bool>,
    /// 路径（BeginPath）到哪一步了；记下的在 [`State::paths`]
    tracing: bitmap::path::Tracing,
}

/// [`Calls::expose`] 碰着的子窗口，边框要画哪块（WM_NCPAINT 带的区域）
#[derive(Clone, Copy)]
pub(super) enum Edge<'a> {
    /// 各自分到的那块
    Own,
    /// 都是这一整块（屏幕坐标），伸到子窗口外面的也不裁
    Same(&'a Region),
    /// 整个窗口（wParam 是 1）
    Whole,
}

/// 一个顶层窗口的画面和上屏用的缓冲
#[derive(Default)]
struct Canvas {
    surface: Option<Surface>,
    /// 画面是程序交来的窗口改过大小以前的整张（[`layered`]）
    whole: Option<Surface>,
    frames: Frames,
    copied_to: Option<u32>,
    relay: Option<(u32, std::sync::Arc<crate::cocoa::relay::Sender>)>,
}

/// 放 DC 属性的地方
#[derive(Default)]
struct Attrs {
    free: Vec<u64>,
    block: u64,
    used: u64,
}

/// 画要记着的（[`Calls`] 里的一格）
#[derive(Default)]
pub(super) struct State {
    /// 表里第几项 → DC
    dcs: std::sync::Mutex<HashMap<u32, Dc>>,
    attrs: std::sync::Mutex<Attrs>,
    printers: std::sync::Mutex<HashMap<u32, (usize, crate::print::Page)>>,
    /// 顶层窗口 → 它的画面
    canvases: std::sync::Mutex<HashMap<u32, Canvas>>,
    /// 表里第几项 → 底座记着的位图（[`bitmap::Held`]）
    bitmaps: std::sync::Mutex<HashMap<u32, bitmap::Held>>,
    dib_lives: bitmap::Lives,
    /// 表里第几项 → 区域的形状（ADR 0289）
    regions: std::sync::Mutex<HashMap<u32, clip::StoredRegion>>,
    /// 表里第几项 → 图案画刷的图案，是不是单色的（单色的画的时候才照 DC 的文字、背景颜色上色）
    tiles: std::sync::Mutex<HashMap<u32, (std::sync::Arc<Tile>, bitmap::brush::Dye)>>,
    /// DC 表里第几项 → 它的裁剪和存起来的几份（[`clip::Clipping`]）
    clips: std::sync::Mutex<HashMap<u32, clip::Clipping>>,
    /// DC 表里第几项 → 开着的、收了尾的路径（只有 [`Dc::tracing`] 说有的才有）
    paths: std::sync::Mutex<HashMap<u32, bitmap::path::Traced>>,
    /// 有 DC 叫过记画过的范围（没有的话画的路不用看下面那一格）
    noting: std::sync::atomic::AtomicBool,
    /// LockWindowUpdate 锁着哪个窗口
    locked: locked::Locked,
    /// DC 表里第几项 → 画过的范围（SetBoundsRect）
    drawn: std::sync::Mutex<HashMap<u32, state::Drawn>>,
    /// DC 表里第几项 → 程序设过的 COLORADJUSTMENT
    adjustments: std::sync::Mutex<HashMap<u32, [u8; state::ADJUSTMENT_SIZE]>>,
    /// 表里第几项 → 程序建的调色板（[`palette`]）
    palettes: std::sync::Mutex<HashMap<u32, base_nt::palette::Palette>>,
    /// 程序设过的伽马（SetDeviceGammaRamp）
    gamma: std::sync::Mutex<Option<Vec<u8>>>,
}

/// 像素换成毫米（文档「GetDeviceCaps」的 HORZSIZE：一英寸 LOGPIXELSX 个像素、25.4 毫米，四舍五入）
#[cfg(test)]
fn millimetres(pixels: i32) -> i32 {
    millimetres_at(pixels, base_nt::metrics::process_dpi() as i32)
}

fn millimetres_at(pixels: i32, dpi: i32) -> i32 {
    let dpi = i64::from(dpi);
    ((i64::from(pixels) * 254 + dpi * 5) / (dpi * 10)) as i32
}

/// 程序给的矩形（文档「RECT」：左、上、右、下各 4 个字节）
fn rect_from(b: &[u8; 16]) -> Rect {
    let at = |i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    Rect { left: at(0), top: at(1), right: at(2), bottom: at(3) }
}

fn rect_bytes(r: &Rect) -> [u8; 16] {
    let mut b = [0u8; 16];
    for (i, v) in [r.left, r.top, r.right, r.bottom].iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

/// 底座自己写在窗口上的一串字：字格左上角（窗口坐标）、字、下划线在第几个字下面、颜色（COLORREF）
pub(super) type Label = ((i32, i32), Vec<u16>, Option<usize>, u32);

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn dcs(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Dc>> {
        self.paint.dcs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // 文档「DeleteDC」：属性块也会复用。查过的 DC 要写回时，持表锁核对完整句柄，不能改到新主人的属性。
    fn write_attr(&self, dc: &Dc, offset: usize, bytes: &[u8]) {
        let dcs = self.dcs();
        if dcs.get(&(dc.handle & 0xffff)).is_some_and(|now| now.handle == dc.handle) {
            self.memory.write(dc.attr + offset as u64, bytes);
        }
    }

    /// 句柄是哪个 DC（高 16 位是 0 或者对得上，和 gdi32 的认法一样）
    fn find_dc(&self, hdc: u64) -> Option<Dc> {
        let hdc = hdc as u32;
        let dc = self.dcs().get(&(hdc & 0xffff)).copied()?;
        afar::forget(dc.window);
        (hdc >> 16 == 0 || hdc == dc.handle).then_some(dc)
    }

    /// DC 选着哪个调色板；不是 DC 答 None。只问这一样的不用把整个 DC 抄出来
    pub(super) fn dc_palette(&self, hdc: u64) -> Option<u32> {
        let hdc = hdc as u32;
        self.dcs().get(&(hdc & 0xffff)).filter(|dc| hdc >> 16 == 0 || hdc == dc.handle).map(|dc| dc.palette)
    }

    /// DC 是哪个窗口的（WindowFromDC）：不是 DC 答 None，内存 DC 答 Some(None)，屏幕的是 0
    pub(crate) fn dc_window(&self, hdc: u64) -> Option<Option<u32>> {
        self.find_dc(hdc).map(|dc| (!dc.memory).then_some(dc.window))
    }

    /// 库存对象第 `n` 个的句柄
    fn stock_handle(table: &crate::gdi::Table, n: u32) -> u32 {
        table.full(crate::wine::FIRST_GDI_HANDLE + n).unwrap_or(0)
    }

    /// 程序内存里一块放 DC 属性的地方
    fn new_attr(&self) -> Option<u64> {
        let mut attrs = self.paint.attrs.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(at) = attrs.free.pop() {
            return Some(at);
        }
        let size = crate::wine::dc_attr::SIZE as u64;
        if attrs.block == 0 || attrs.used + size > ATTR_BLOCK {
            attrs.block = self
                .space
                .allocate(0, base_nt::wow::zero_bits(), ATTR_BLOCK, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE)
                .ok()?
                .start;
            attrs.used = 0;
        }
        attrs.used += size;
        Some(attrs.block + attrs.used - size)
    }

    /// DC 的 (0, 0) 在屏幕上哪里、能画的那块（屏幕坐标）；窗口没了答 None
    fn dc_place(&self, dc: &Dc) -> Option<((i32, i32), Rect)> {
        let (origin, bounds) = if dc.window == 0 {
            if dc.printing {
                return Some(((0, 0), dc.clip?));
            }
            let screen = self.caller_screen();
            ((0, 0), screen.all)
        } else {
            let own = self.windows.with(u64::from(dc.window), |w| {
                let r = if dc.whole { w.window } else { w.client };
                // 画面是程序交来的窗口，它的 DC 没有能画的地方（真 Windows 的 `Window/layered_update_dc`）
                let bounds = if w.layer.is_updated() { Rect { right: r.left, bottom: r.top, ..r } } else { r };
                ((r.left, r.top), bounds, w.scale())
            });
            // 真机 movepaint.c 的 clean_plain_partly_off、off：屏幕外连子窗也读不到。
            // 用窗口所在的坐标系，只裁可画范围，不挪 DC 原点。问屏幕前先放开窗口表。
            own.map(|(at, r, scale)| (at, intersect(&r, &self.screen_at(scale).all)))
                .or_else(|| self.far_view(dc).map(|(_, view)| ((view.bounds.left, view.bounds.top), view.bounds)))?
        };
        // LockWindowUpdate：私有 DC 跨过锁定和解锁，不能把领取时的空裁剪一直留下。
        let clip = if dc.private && self.is_locked(dc.window) { Some(Rect::default()) } else { dc.clip };
        Some((origin, clip.map_or(bounds, |clip| intersect(&bounds, &offset(&clip, origin.0, origin.1)))))
    }

    /// 新建一个 DC：画在 `window`（0 是屏幕）上，答句柄。GDI 对象表还没放、表满了、程序内存不够答 None
    pub(super) fn new_dc(&self, window: u32, whole: bool, clip: Option<Rect>, painting: bool) -> Option<u32> {
        // 锁着的窗口什么也画不上（[`locked`]）
        let clip = if self.is_locked(window) { Some(Rect::default()) } else { clip };
        self.make_dc(Dc { window, whole, clip, painting, ..Dc::default() })
    }

    /// EnumDisplayMonitors 给回调的 DC（ADR 0291，真 Windows 的 `Window/dm_enum_*_dc` 收到的不是程序给的那个）：和 `hdc` 画在同一个
    /// 窗口上，只画在 `screen`（屏幕坐标，那个显示器和程序的 DC 交出来的那块）里。用完 [`Calls::drop_monitor_dc`]
    pub(crate) fn monitor_dc(&self, hdc: u64, screen: Rect) -> Option<u32> {
        let dc = self.find_dc(hdc)?;
        let ((left, top), _) = self.dc_place(&dc)?;
        self.new_dc(dc.window, dc.whole, Some(screen.seen_from(left, top)), false)
    }

    pub(crate) fn drop_monitor_dc(&self, handle: u32) {
        self.free_dc(u64::from(handle));
    }

    /// 整个屏幕的 DC（GetDC(NULL)、CreateDCW("DISPLAY")），答句柄
    pub(super) fn screen_dc(&self) -> Option<u32> {
        self.new_dc(0, false, None, false)
    }

    /// 微软 CreateDC、ResetDC：设备像素和毫米是纸上可打印的范围。保留 gdi32 写进去的打印和 EMF 指针。
    pub(super) fn print_dc(&self, index: usize, mode: u64, existing: Option<u32>) -> Option<u32> {
        let page = crate::print::page(&self.memory, index, mode)?;
        let handle = match existing {
            Some(h) => h,
            None => self.screen_dc()?,
        };
        self.set_print_page(handle, index, page)
    }

    fn set_print_page(&self, handle: u32, index: usize, page: crate::print::Page) -> Option<u32> {
        use crate::wine::dc_attr;
        let bounds = Rect { left: 0, top: 0, right: page.cap(8), bottom: page.cap(10) };
        let mut dcs = self.dcs();
        let dc = dcs.get_mut(&(handle & 0xffff)).filter(|dc| dc.handle == handle)?;
        dc.printing = true;
        dc.clip = Some(bounds);
        let attrs = dc_attr::new(handle, bounds, (bounds.right, bounds.bottom), (page.cap(4), page.cap(6)));
        for at in [dc_attr::VIS_RECT, dc_attr::VIRTUAL_RES] {
            self.memory.write(dc.attr + at as u64, &attrs[at..at + 16]);
        }
        self.paint.printers.lock().unwrap_or_else(PoisonError::into_inner).insert(handle, (index, page));
        Some(handle)
    }

    fn printer(&self, dc: &Dc) -> Option<(usize, crate::print::Page)> {
        if !dc.printing {
            return None;
        }
        self.paint.printers.lock().unwrap_or_else(PoisonError::into_inner).get(&dc.handle).copied()
    }

    pub(crate) fn reset_print_dc(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        if dc.recording {
            return Status(0);
        }
        let Some((index, _)) = self.printer(&dc) else { return Status(0) };
        Status(self.print_dc(index, a.get(1), Some(dc.handle)).is_some() as u32)
    }

    /// 微软 CreateEnhMetaFileW、ENHMETAHEADER：用参考设备的尺寸，没给就用屏幕。
    /// gdi32 负责记录。这里只复制纸张度量，保持独立的属性和裁剪，关闭时照 DeleteDC 归还。
    pub(crate) fn create_metafile_dc(&self, a: &Arguments) -> Status {
        let reference = match a.get(0) {
            0 => None,
            h => {
                let Some(dc) = self.find_dc(h) else { return Status(0) };
                self.printer(&dc)
            }
        };
        let Some(handle) = self.make_dc(Dc { recording: true, ..Dc::default() }) else { return Status(0) };
        if let Some((index, page)) = reference {
            return Status(self.set_print_page(handle, index, page).unwrap_or(0));
        }
        Status(handle)
    }

    /// 新建一个内存 DC（文档「CreateCompatibleDC」：选着 1×1 的单色位图），答句柄
    fn new_memory_dc(&self) -> Option<u32> {
        self.make_dc(Dc { memory: true, ..Dc::default() })
    }

    fn make_dc(&self, initial: Dc) -> Option<u32> {
        let memory = initial.memory;
        let attr = self.new_attr()?;
        let kind = if initial.recording {
            GdiObject::EnhMetaDc
        } else if memory {
            GdiObject::MemoryDc
        } else {
            GdiObject::Dc
        };
        let Some(handle) = self.enter_object(kind, attr) else {
            self.paint.attrs.lock().unwrap_or_else(PoisonError::into_inner).free.push(attr);
            return None;
        };
        let gdi = self.gdi.lock().unwrap_or_else(PoisonError::into_inner);
        let stock = |n| gdi.as_ref().map_or(0, |table| Self::stock_handle(table, n));
        // 感知 DPI 的程序在两倍屏上，系统字体是放大过的那份，和 GetStockObject 给的一样
        let system_font = if self.caller_scale() > 1 { 21 } else { 13 };
        // 新 DC 选着的（文档「Device Context Defaults」）：白画刷、黑画笔、系统字体、默认调色板、1×1 的位图
        let dc = Dc {
            handle,
            attr,
            brush: stock(0),
            pen: stock(7),
            font: stock(system_font),
            bitmap: stock(crate::wine::DEFAULT_BITMAP_STOCK),
            palette: stock(15),
            ..initial
        };
        drop(gdi);
        let visible = if memory {
            Rect { left: 0, top: 0, right: 1, bottom: 1 }
        } else {
            self.dc_place(&dc).unwrap_or_default().1
        };
        let scale = self.dc_scale(&dc);
        let screen = self.screen_at(scale);
        let pixels = (screen.primary.width(), screen.primary.height());
        let mm = |v| millimetres_at(v, scale * 96);
        let attributes = crate::wine::dc_attr::new(handle, visible, pixels, (mm(pixels.0), mm(pixels.1)));
        self.memory.write(attr, &attributes);
        self.dcs().insert(handle & 0xffff, dc);
        self.initial_layout(&dc);
        Some(handle)
    }

    /// 「GetDeviceCaps」「SetMapMode」：窗口 DC 的设备单位跟画面，显示器按调用线程。
    fn dc_scale(&self, dc: &Dc) -> i32 {
        if dc.memory {
            base_nt::metrics::process_scale()
        } else if dc.window == 0 {
            self.caller_scale()
        } else {
            self.window_scale(dc.window.into())
        }
    }

    /// 文档「ReleaseDC」「DeleteDC」：私有 DC 归窗口，程序不能交还给公用池。
    pub(super) fn free_dc(&self, hdc: u64) -> bool {
        let Some(dc) = self.find_dc(hdc) else { return false };
        dc.private || self.drop_dc(dc)
    }

    /// 销毁窗口或并发首次领取多建了一份。按完整句柄收回。
    pub(super) fn retire_dc(&self, handle: u32) {
        if let Some(dc) = self.find_dc(handle.into()) {
            self.drop_dc(dc);
        }
    }

    /// 表里那一项空出来、DC 属性放回去，画过的交给 Mac。
    fn drop_dc(&self, dc: Dc) -> bool {
        let gone = self.leave_object(dc.handle, |_| {
            // Window/memdc_select、memdc_delete：和换位图都先取 DC 再取位图。拿掉的是最后选着的那张。
            let Some(dc) = self.dcs().remove(&(dc.handle & 0xffff)) else { return };
            if dc.memory {
                self.deselect(&dc);
            }
            if dc.printing {
                self.paint.printers.lock().unwrap_or_else(PoisonError::into_inner).remove(&dc.handle);
            }
            self.forget_clipping(&dc);
            self.forget_drawn(&dc);
            if dc.tracing != Default::default() {
                self.forget_path(&dc);
            }
            self.paint.adjustments.lock().unwrap_or_else(PoisonError::into_inner).remove(&(dc.handle & 0xffff));
        });
        if !gone {
            return false;
        }
        self.paint.attrs.lock().unwrap_or_else(PoisonError::into_inner).free.push(dc.attr);
        if dc.window != 0 {
            if let Some(top) = self.windows.canvas_root(u64::from(dc.window)) {
                self.present(top);
            }
        }
        true
    }

    /// 在 DC 上照先后涂几块颜色（0x00BBGGRR）：矩形是 DC 坐标（MM_TEXT，一个逻辑单位一个像素），裁到 DC 能画的那块里（窗口的是顶层窗口的画面，
    /// 内存 DC 的是选着的位图）。窗口的不在 BeginPaint 里的画完马上上屏；屏幕 DC 还没有桌面的画面，画了看不见。
    /// 画在哪、裁到哪几块整批只问一回：边框一圈是几个矩形，一块块问的话画一条滚动条要合几十回区域
    fn fill_colors(&self, dc: &Dc, pieces: &[(Rect, u32)]) {
        let flat = if dc.map.is_some() { dc.flat() } else { *dc };
        let Some(place) = self.place_of(&flat) else { return };
        let device = |rect| if dc.map.is_some() { dc.device_rect(rect) } else { rect };
        let bitmap::Target::Canvas(top) = place.target else {
            for &(rect, color) in pieces {
                self.paint_in(&flat, &place, device(rect), |surface, r| surface.fill(r, Fill::Color(color)));
            }
            return;
        };
        let on = |rect| intersect(&offset(&device(rect), place.to.0, place.to.1), &place.bounds);
        let all = pieces.iter().map(|&(rect, _)| on(rect)).filter(|r| !is_empty(r)).reduce(|a, b| a.union(b));
        let Some(all) = all else { return };
        self.note_pixels(&flat, all);
        self.edit(place.target, all, |surface, _| {
            for &(rect, color) in pieces {
                let r = on(rect);
                match &place.mask {
                    // 涂一种颜色的，只涂落在每个矩形里的就行，不用先涂再把外头的放回去
                    Some(mask) => mask.rects().iter().for_each(|m| surface.fill(intersect(&r, m), Fill::Color(color))),
                    None => surface.fill(r, Fill::Color(color)),
                }
            }
        });
        if !flat.painting {
            self.present(top);
        }
    }

    /// 在窗口 `hwnd` 整个窗口的 DC 上（窗口坐标）一块块填颜色（0x00BBGGRR），画完上屏（DefWindowProc 画滚动条用）；
    /// 只画在 `part` 里（[`Self::part_dc`]）
    pub(super) fn fill_window(&self, hwnd: u32, part: Option<&Region>, pieces: &[(Rect, u32)]) {
        let Some(hdc) = self.part_dc(hwnd, part) else { return };
        if let Some(dc) = self.find_dc(u64::from(hdc)) {
            self.fill_colors(&dc, pieces);
        }
        self.free_dc(u64::from(hdc));
    }

    /// 一整张像素（一行行从上往下）从客户区左上角起画上去，看得见的那几块（[`crate::opengl::Windows::keep_picture`]）
    pub(crate) fn keep_picture(&self, hwnd: u32, (width, height): (u32, u32), pixels: &[u32]) {
        let Some(hdc) = self.new_dc(hwnd, false, None, false) else { return };
        if let Some((dc, place)) = self.find_dc(u64::from(hdc)).and_then(|dc| Some((dc, self.place_of(&dc)?))) {
            let all = Rect { left: 0, top: 0, right: width as i32, bottom: height as i32 };
            // 裁剩的 `r` 是画面坐标的，换回这张像素里的
            let whole = offset(&all, place.to.0, place.to.1);
            let kept = intersect(&whole, &place.bounds);
            self.paint_in(&dc, &place, all, |surface, r| {
                let (left, top) = ((kept.left - whole.left) as usize, (kept.top - whole.top) as usize);
                let mut part = Vec::with_capacity(r.width() as usize * r.height() as usize);
                for line in pixels.chunks_exact(width as usize).skip(top).take(r.height() as usize) {
                    part.extend_from_slice(&line[left..left + r.width() as usize]);
                }
                surface.blt(r, &part, 0, 0xcc);
            });
        }
        self.free_dc(u64::from(hdc));
    }

    /// 控件画自己以前问父窗口用什么底色（WM_CTLCOLORSCROLLBAR 这几条，wParam 是控件的 DC、lParam 是控件）：
    /// 父窗口答的是自己的画刷的，答它的颜色；答系统给的那个、没答、没有父窗口的答 None
    pub(super) fn ask_control_color(&self, hwnd: u32, message: u32) -> Option<u32> {
        let parent = self.windows.with(u64::from(hwnd), |w| w.parent).filter(|&parent| parent != 0)?;
        let hdc = self.new_dc(hwnd, false, None, false)?;
        let brush = self.send(parent, message, u64::from(hdc), u64::from(hwnd)).unwrap_or(0) as u32;
        let color = (brush != 0 && i64::from(brush) != self.default_control_color(message, u64::from(hdc)))
            .then(|| self.brush_color(brush, None))
            .flatten();
        self.free_dc(u64::from(hdc));
        color
    }

    /// 几块颜色（逻辑坐标）涂在 `hdc` 上
    pub(super) fn fill_pieces(&self, hdc: u32, pieces: &[(Rect, u32)]) {
        let Some(dc) = self.find_dc(u64::from(hdc)) else { return };
        self.fill_colors(&dc, pieces);
    }

    /// 在窗口 `hwnd` 整个窗口的 DC 上（窗口坐标）先填几块颜色，再用字体 `lf` 写几串字（[`Label`]），画完上屏（DefWindowProc 画菜单栏用）；
    /// 只画在 `part` 里（[`Self::part_dc`]）
    pub(super) fn draw_on_window(
        &self,
        hwnd: u32,
        part: Option<&Region>,
        pieces: &[(Rect, u32)],
        texts: &[Label],
        lf: &base_nt::font::LogFont,
    ) {
        let Some(hdc) = self.part_dc(hwnd, part) else { return };
        self.fill_pieces(hdc, pieces);
        if let Some(dc) = self.find_dc(u64::from(hdc)) {
            for (at, units, underline, color) in texts {
                self.plain_text(&dc, *at, units, lf, *color, *underline);
            }
        }
        self.free_dc(u64::from(hdc));
    }

    /// 「DPI_HOSTING_BEHAVIOR_MIXED」：只在两种感知交界处把子画面贴进父画面。
    /// 子窗口 DC 一直读原像素。用窗口原点对齐，先裁到仍然看得见的部分。
    fn composite_parents(&self, mut child: u32) -> Option<u32> {
        if crate::display::input_scale() == 1 {
            return Some(child);
        }
        for _ in 0..64 {
            let (parent, area, from) = self.windows.with(child.into(), |w| (w.parent, w.canvas(), w.scale()))?;
            if parent == 0 {
                return Some(child);
            }
            let Some(top) = self.windows.canvas_root(parent.into()) else { return Some(child) };
            let (dest, to) = self.windows.with(top.into(), |w| (w.canvas(), w.scale()))?;
            let piece = {
                let mut all = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
                let surface = all.get_mut(&child)?.surface.as_mut()?;
                let dirty = surface.take_dirty()?;
                (dirty, surface.read(dirty))
            };
            let (dirty, pixels) = piece;
            let source = offset(&dirty, area.left, area.top);
            let visible = self.uncovered_part(child, Region::rect(source), false, false).in_scale(from, to);
            for part in visible.rects() {
                let part = intersect(part, &dest);
                if is_empty(&part) {
                    continue;
                }
                let r = part.seen_from(dest.left, dest.top);
                self.edit(bitmap::Target::Canvas(top), r, |surface, _| {
                    let sample = |v: i32, origin: i32| {
                        (i64::from(v) * i64::from(from)).div_euclid(i64::from(to)) - i64::from(origin)
                    };
                    for y in r.top..r.bottom {
                        let sy = sample(y + dest.top, source.top);
                        for x in r.left..r.right {
                            let sx = sample(x + dest.left, source.left);
                            if sx < 0 || sx >= i64::from(dirty.width()) || sy < 0 {
                                continue;
                            }
                            let at = (sy * i64::from(dirty.width()) + sx) as usize;
                            let out = y as usize * surface.width as usize + x as usize;
                            if let (Some(p), Some(d)) = (pixels.get(at), surface.pixels.get_mut(out)) {
                                *d = *p;
                            }
                        }
                    }
                    surface.touch(r);
                });
            }
            child = top;
        }
        None
    }

    /// farchild 的 clip、no-siblings、no-children：同一倍数的 GDI 按落笔先后共用父画布。
    /// 和 xdraw 一样只交改过的矩形，裁掉父客户区外、上面的兄弟，不能把空白也贴上去。
    fn copy_child(&self, child: u32, parent: u32) -> bool {
        let Some((area, scale)) = self.windows.with(child.into(), |w| (w.canvas(), w.scale())) else { return false };
        let Some(card) = self.windows.raw_card(parent.into()).filter(|p| p.scale == scale) else { return false };
        let Some(pid) = self.home_of(parent) else { return false };
        let Some(peer) = self.elsewhere.get() else { return false };
        let Some(dirty) = self
            .paint
            .canvases
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&child)
            .and_then(|c| c.surface.as_ref())
            .map(|s| s.dirty)
        else {
            return true;
        };
        if is_empty(&dirty) {
            return true;
        }
        let Ok(view) = peer.view(pid, card.hwnd, true) else { return false };
        let screen = intersect(&offset(&dirty, area.left, area.top), &view.area);
        let visible = self.uncovered_part(child, Region::rect(screen), false, false);
        if visible.is_empty() {
            return true;
        }
        let screen = visible.bounds();
        // 程序给的坐标可能正好是 i32::MIN，不能直接取负。换画布时也不能交出半张矩形。
        let (Some(x), Some(y), Some(dx), Some(dy)) = (
            area.left.checked_neg(),
            area.top.checked_neg(),
            view.area.left.checked_neg(),
            view.area.top.checked_neg(),
        ) else {
            return false;
        };
        let on = offset(&screen, x, y);
        let pixels = {
            let mut all = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(surface) = all.get_mut(&child).and_then(|c| c.surface.as_mut()) else { return true };
            if on.left < 0 || on.top < 0 || on.right > surface.width || on.bottom > surface.height {
                return false;
            }
            if surface.dirty == dirty {
                surface.take_dirty();
            }
            surface.read(on)
        };
        let r = offset(&screen, dx, dy);
        let parts = visible.offset(dx, dy);
        let ok = peer.write_picture(pid, view.top, r, parts.rects(), &pixels).is_ok();
        if let Some(canvas) = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&child) {
            if ok {
                canvas.copied_to = Some(parent)
            } else if let Some(s) = canvas.surface.as_mut() {
                s.touch(dirty);
            }
        }
        ok
    }

    /// 文档「Window Features」：跨进程的子画布也只画在那扇顶层窗口里。
    /// ReleaseDC 后有新画面才交，接头、IOSurface 拷贝、关闭旧连接都在画布锁外。
    fn present_child(&self, hwnd: u32) {
        if let Some(parent) =
            self.windows.with(hwnd.into(), |w| w.parent).filter(|&p| p != 0 && !self.windows.has_block(p.into()))
        {
            if self.copy_child(hwnd, parent) {
                return;
            }
        }
        if crate::cocoa::headless() {
            return;
        }
        let Some(root) = self.windows.root(hwnd.into()) else { return };
        let Some(pid) = self.home_of(root) else { return };
        let (width, height, pixels, saved) = {
            let mut all = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(canvas) = all.get_mut(&hwnd) else { return };
            let Some(surface) = canvas.surface.as_mut() else { return };
            if surface.take_dirty().is_none() {
                return;
            }
            (surface.width, surface.height, surface.pixels.clone(), canvas.relay.clone())
        };
        let sender = if let Some((_, sender)) = saved.filter(|(old, _)| *old == pid) {
            sender
        } else {
            let Some(sender) = crate::cocoa::relay::Sender::open(pid, hwnd) else { return };
            let sender = std::sync::Arc::new(sender);
            let old = self
                .paint
                .canvases
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get_mut(&hwnd)
                .and_then(|canvas| canvas.relay.replace((pid, sender.clone())));
            drop(old);
            sender
        };
        if let Some(frame) = crate::cocoa::surfaces::Surface::from_pixels(width, height, &pixels) {
            sender.submit(&frame);
        }
    }

    /// 顶层窗口 `top` 画过的地方交给它的 Mac 窗口（没有 Mac 窗口的留着）
    fn present(&self, top: u32) {
        let Some(top) = self.composite_parents(top) else { return };
        let mac = self.cocoa.lock().unwrap_or_else(PoisonError::into_inner).get(&top).cloned();
        let Some(mac) = mac else { return self.present_child(top) };
        let look = self.windows.with(u64::from(top), |w| w.look()).unwrap_or_default();
        let picture = {
            let mut canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(canvas) = canvases.get_mut(&top) else { return };
            let Some(surface) = canvas.surface.as_mut() else { return };
            let Some(dirty) = surface.take_dirty() else { return };
            let frame = if look.changes_pixels() {
                // 有一种颜色当透明的、有玻璃的、有形状的：缓冲里存的是换过的。换法变了时 relayer、set_glass、reshape 整张都算画过
                let size = (surface.width, surface.height);
                canvas.frames.next_changed(surface, dirty, look.shape.as_deref(), |p, at| look.cut(p, at, size))
            } else {
                canvas.frames.next(surface, dirty)
            };
            let give = canvas.frames.giver();
            let generation = frame.generation;
            crate::cocoa::Picture {
                width: surface.width,
                height: surface.height,
                pixels: frame.pixels,
                clear: look.has_clear_pixels(),
                done: Box::new(move |pixels| give(generation, pixels)),
            }
        };
        mac.present(picture);
    }

    /// 顶层窗口 `top` 的 Mac 窗口刚建好：之前画好的整张交上去（出错框这样先画、后显示的，以前画的一直留在画布上没人交，ADR 0290）
    pub(super) fn present_all(&self, top: u32) {
        {
            let mut canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(surface) = canvases.get_mut(&top).and_then(|c| c.surface.as_mut()) else { return };
            let whole = Rect { left: 0, top: 0, right: surface.width, bottom: surface.height };
            surface.touch(whole);
        }
        self.present(top);
    }

    /// ADR 0277、DestroyWindow：窗口收尾后不能再有它的画布。只在题的静止点查，
    /// 先抄句柄再查窗口表，不同时拿两把锁。这里另查画布和共享图，比 GetGuiResources 细。
    #[cfg(feature = "ui-audit")]
    pub(super) fn audit_ui(&self, handles: u32) {
        let canvases: Vec<_> =
            self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner).keys().copied().collect();
        let stale = canvases.iter().filter(|&&h| self.windows.full(h.into()).is_none()).count();
        let dc = self.dcs().len();
        let windows = self.windows.live_count();
        let (owned, images) = self.icons.audit();
        let (gdi, shared) = self
            .gdi
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map_or((0, 0), |t| t.live_objects(&images));
        eprintln!("ui-audit {handles} {gdi} {dc} {} {stale} {shared} {owned} {windows}", canvases.len());
    }

    /// ADR 0277、xdraw.c：普通子窗口和跨进程 DC 都已经写进顶层的画布。
    /// 只在台子要图时抄一次；带出锁以后再处理透明度、读显卡和交给别的进程。
    pub(super) fn stage_canvas(&self, hwnd: u32) -> Option<(i32, i32, Vec<u32>)> {
        let canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
        // 已经写进父画布的像素不能再叠一层盖回去（farchild 的 no-children）。
        let canvas = canvases.get(&hwnd)?;
        if canvas.copied_to.is_some() {
            return None;
        }
        let s = canvas.surface.as_ref()?;
        (s.pixels.len() <= 1 << 25).then(|| (s.width, s.height, s.pixels.clone()))
    }

    /// 看顶层窗口 `top` 的画面（[`stage`] 截图用）；还没画过的不叫 `see`
    pub(super) fn with_canvas(&self, top: u32, see: impl FnOnce(&Surface)) {
        let canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(surface) = canvases.get(&top).and_then(|c| c.surface.as_ref()) {
            see(surface);
        }
    }

    /// DC 的字色、底色（SetTextColor、SetBkColor 改的那两格，COLORREF）；认不得的 DC 不管
    pub(super) fn set_dc_colors(&self, hdc: u64, text: u32, back: u32) {
        use crate::wine::dc_attr;
        if let Some(dc) = self.find_dc(hdc) {
            self.memory.write(dc.attr + dc_attr::TEXT_COLOR as u64, &text.to_le_bytes());
            self.memory.write(dc.attr + dc_attr::BACKGROUND_COLOR as u64, &back.to_le_bytes());
        }
    }

    /// 顶层窗口 `top` 的画面以前盖住 `was`、现在盖住 `now`（屏幕坐标）：画好的留在屏幕上原来的地方，多出来的是白的
    pub(super) fn move_canvas(&self, top: u32, was: Rect, now: Rect) {
        if was == now {
            return;
        }
        let mut canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(surface) = canvases.get_mut(&top).and_then(|c| c.surface.as_mut()) else { return };
        let mut next = Surface::new(now.width(), now.height());
        let there = intersect(&intersect(&offset(&surface.bounds(), was.left, was.top), &was), &now);
        if !is_empty(&there) {
            let mut pixels = Vec::new();
            surface.read_whole(there.seen_from(was.left, was.top), 0, &mut pixels);
            next.blt(there.seen_from(now.left, now.top), &pixels, 0, 0xcc);
        }
        next.touch(next.bounds());
        *surface = next;
    }

    /// ADR 0352。换父窗口以后重找收画面的一边。旧连接要在锁外关。
    pub(super) fn leave_panel(&self, hwnd: u32) {
        let old =
            self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&hwnd).and_then(|canvas| {
                canvas.copied_to = None;
                canvas.relay.take()
            });
        drop(old);
    }

    /// 窗口没了：它的画面也不要了
    pub(super) fn forget_canvas(&self, hwnd: u32) {
        let old = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner).remove(&hwnd);
        drop(old);
    }

    /// 窗口要不要画告诉它那条线程的队列：看得见、有要画的地方才要（[`base_nt::queue::Queue::set_paint`]）；几个都要画时先画哪个，
    /// 取的时候照窗口的先后算（[`base_nt::queue::PaintOrder`]）
    pub(super) fn sync_paint(&self, hwnd: u32) {
        let Some(full) = self.windows.full(u64::from(hwnd)) else { return };
        if PUT_OFF.with_borrow_mut(|list| list.as_mut().map(|list| list.push(full))).is_some() {
            return;
        }
        let (thread, fresh) = {
            // 要不要画在队列的锁里看：别的线程同时标了要画、画完了，最后写进队列的总是当时的样子。次序是先队列、再窗口表，
            // 窗口表的锁里头不拿队列的
            let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
            let Some((thread, pending)) = self.windows.with(u64::from(hwnd), |w| (w.thread, w.update.pending())) else {
                return;
            };
            let need = pending && self.visible(u64::from(hwnd));
            // 建窗口时就有了队列；没有的是线程已经没了，不替它再建一个
            let Some(queue) = queues.get_mut(&thread) else { return };
            (thread, queue.set_paint(full, need))
        };
        if fresh {
            self.notify_queue(thread);
        }
    }

    /// 做 `mark`，里头该 [`Self::sync_paint`] 的窗口先攒着，答出来以后再叫：要画的记在窗口上了，别的线程还取不到 WM_PAINT
    pub(super) fn put_off_paint<R>(&self, mark: impl FnOnce() -> R) -> (R, Vec<u32>) {
        let outer = PUT_OFF.replace(Some(Vec::new()));
        let done = mark();
        (done, PUT_OFF.replace(outer).unwrap_or_default())
    }

    /// 窗口和它下面所有子窗口（显示、隐藏以后看不看得见跟着变）
    pub(super) fn sync_paint_tree(&self, hwnd: u32) {
        self.sync_paint(hwnd);
        for child in self.windows.children(hwnd) {
            self.sync_paint_tree(child);
        }
    }

    /// Window/paint_hidden、paint_queue：有更新区的 WM_PAINT 会一直来，隐藏后不再来。
    /// 和 sync_paint 一样先队列、再窗口表。只撤系统生成的重画，不动 PostMessage。
    pub(super) fn forget_hidden_paint(&self, hwnd: u32) {
        let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
        for (thread, window) in self.windows.clear_hidden_updates(hwnd) {
            if let Some(queue) = queues.get_mut(&thread) {
                queue.set_paint(window, false);
            }
        }
    }

    /// 客户区在客户区坐标里（0, 0 起）
    pub(crate) fn client_size(&self, hwnd: u64) -> Option<Rect> {
        self.windows.with(hwnd, |w| Rect { left: 0, top: 0, right: w.client.width(), bottom: w.client.height() })
    }

    /// 程序给的 RECT（客户区坐标）；没给（0）的是整个客户区；读不了答 None
    fn given_rect(&self, at: u64, hwnd: u64) -> Option<Rect> {
        if at == 0 {
            return self.client_size(hwnd);
        }
        let mut b = [0u8; 16];
        self.memory.read(at, &mut b).then(|| rect_from(&b))
    }

    /// 父窗口整个重画，给可见子孙记下整个客户区、边框和背景（Window/enable_show_now）。
    pub(super) fn invalidate_children(&self, hwnd: u32) {
        self.mark_children_for_paint(hwnd, None);
    }

    /// 真机 MovePaint/fresh_clip_none 和 fresh_plain_none：显示时沿 WS_CLIPCHILDREN
    /// 把子窗列进当场画边框、擦背景的名单。遇到会盖住孩子的父窗就停，下面仍要记 WM_PAINT。
    /// 这里只记名单，等父窗画完再回调（Window/thr_uncover_deep、deep_open）。
    pub(super) fn mark_children_for_paint(&self, hwnd: u32, mut now: Option<&mut Vec<u32>>) {
        use base_nt::window::WS_CLIPCHILDREN;
        let clips = |w: &mut base_nt::window::Held| w.style & WS_CLIPCHILDREN != 0;
        now = now.filter(|_| self.windows.with(hwnd.into(), clips) == Some(true));
        self.repaint_family(hwnd);
        for child in self.windows.children(hwnd) {
            if !self.visible(u64::from(child)) {
                continue;
            }
            if let Some(client) = self.client_size(u64::from(child)) {
                self.windows.with(u64::from(child), |w| {
                    let w = w.off_card();
                    w.update.invalidate(client, true);
                    w.update.owe_whole_frame();
                });
                self.sync_paint(child);
                if let Some(list) = &mut now {
                    list.push(child);
                }
            }
            self.mark_children_for_paint(child, now.as_deref_mut());
        }
    }

    /// 真机 MoveKidClip/clean_plain_grow：挪动、改大小看父窗是否裁掉孩子。
    /// fresh_plain_none、grow_noredraw：同线程父弹窗还欠整个客户区时，单独显示的
    /// 普通子窗也当场画边框、擦背景，孙窗等 WM_PAINT（对照 MoveKid/fresh_plain_none）。
    pub(super) fn paint_child_early(&self, hwnd: u32, parent: u32, shown: bool) -> bool {
        use base_nt::window::{WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_POPUP};
        let clips = |style: u32| style & WS_CLIPCHILDREN != 0;
        if !shown {
            return self.windows.with(parent.into(), |w| clips(w.style)) == Some(true);
        }
        // farchild 的 ready：带兄弟裁剪建窗时父窗有待画的就擦。跨进程的 create、change
        // 也当场擦，hang 留到 PAINT。
        if self.has_family() && !self.windows.has_block(parent.into()) {
            return self.windows.raw_card(parent.into()).is_some_and(|c| clips(c.style));
        }
        let new = SHOWING_NEW_CHILD.get() == hwnd;
        let plain = self.windows.with(hwnd.into(), |w| w.style & WS_CLIPSIBLINGS == 0) == Some(true);
        self.windows.with(parent.into(), |w| {
            w.thread == Self::thread_id()
                && w.style & WS_POPUP != 0
                && clips(w.style)
                && (new && w.update.pending() || plain && w.update.covers(w.client))
        }) == Some(true)
    }

    /// 子窗口 `hwnd` 照 `change` 变了：父窗口、兄弟窗口露出来的（[`base_nt::paint::Change::bare`]）要重画、要擦，兄弟的边框也要画；
    /// `but` 这个子窗口不管（多半是它自己）。答动手的那条线程要当场画的（[`Calls::paint_bare`]），头一个是父窗口
    pub(super) fn uncover(
        &self,
        hwnd: u32,
        change: base_nt::paint::Change,
        before: Option<&[Near]>,
        but: u32,
    ) -> Vec<u32> {
        use base_nt::window::WS_CLIPCHILDREN;
        let parent = self.windows.with(u64::from(hwnd), |w| w.parent).unwrap_or(0);
        let Some(clips) = self.windows.with(u64::from(parent), |w| w.style & WS_CLIPCHILDREN != 0) else {
            if !self.has_family() {
                return Vec::new();
            }
            if let Some(p) = self.windows.raw_card(parent.into()) {
                // farchild 的 recreate/main：新孩子在本地兄弟下面，盖住的部分没有露出来。
                // 和同进程一样，只在带 WS_CLIPSIBLINGS 时扣上面的兄弟。
                let above = |place: &Region| {
                    if !change.clips || place.is_empty() {
                        return Vec::new();
                    }
                    self.windows
                        .covering(hwnd, &place.bounds(), false, false)
                        .map(|cover| cover.over.into_iter().map(Region::rect).collect())
                        .unwrap_or_default()
                };
                let bare = change.bare(p.style & WS_CLIPCHILDREN != 0, (above(&change.was), above(&change.now)));
                let scale = self.window_scale(hwnd.into());
                for r in bare.rects() {
                    self.expose_family(hwnd, r.in_scale(scale, p.scale.clamp(1, 2)));
                }
            }
            return Vec::new();
        };
        // 它带 WS_CLIPSIBLINGS 的才要看上面的兄弟：旧地方看动手以前的（`before`），新地方看现在的
        let above = |place: &Region, before: Option<&[Near]>| -> Vec<Region> {
            if !change.clips || place.is_empty() {
                return Vec::new();
            }
            let near = place.bounds();
            match before {
                Some(before) => before
                    .iter()
                    .take_while(|sibling| sibling.hwnd != hwnd)
                    .filter(|sibling| !is_empty(&intersect(&sibling.window, &near)))
                    .map(Near::extent)
                    .collect(),
                None => self.windows.children_near(parent, &near, Some(hwnd)).iter().map(Near::extent).collect(),
            }
        };
        let above = (above(&change.was, before), above(&change.now, None));
        let mut at_once = Vec::new();
        let bare = change.bare(clips, above);
        // 真机 Shape/kid、kid_off：换形状的窗口也和兄弟一起画时，WM_NCPAINT 都拿父窗
        // 露出的整块。只把各自的客户区裁到相交的地方，不能用它代替边框区域。
        let edge = if but == 0 { Edge::Same(&bare) } else { Edge::Own };
        self.expose(parent, &bare, but, edge, Some(&mut at_once));
        at_once
    }

    /// 窗口 `hwnd` 在 `bare`（屏幕坐标）里的要重画、要擦，和它的子窗口（`but` 除外，边框也要画）分着画（[`base_nt::paint::share`]）。
    /// `at_once`：当场就画的记在这里；带 WS_CLIPCHILDREN 的，子窗口也当场画，不带的子窗口留到它们自己的 WM_PAINT
    /// （真 Windows 2025 的 `Window/thr_uncover_open`、`thr_uncover_deep*`）。`edge`：碰着的子窗口的边框要画哪块
    pub(super) fn expose(&self, hwnd: u32, bare: &Region, but: u32, edge: Edge, mut at_once: Option<&mut Vec<u32>>) {
        use base_nt::window::WS_CLIPCHILDREN;
        let look = self.windows.with(u64::from(hwnd), |w| (w.style, w.client));
        let Some((style, client)) = look.filter(|_| self.visible(u64::from(hwnd))) else { return };
        let inside = bare.combine(&Region::rect(client), RGN_AND).unwrap_or_default();
        let mut children = self.windows.children_near(hwnd, &inside.bounds(), None);
        children.retain(|child| child.hwnd != but);
        let clips = style & WS_CLIPCHILDREN != 0;
        // 整个重画的，欠的是整个客户区，子窗口占的、被兄弟盖着的都不去掉（画的时候才裁）：记完以后子窗口再挪开，那里还欠着
        // （`Whole/redraw_*`、`nocopy_*`，tools/nt-answers/repaint.c；只画露出来的照样去掉，`Whole/grow`）
        let apart = clips && !matches!(edge, Edge::Whole);
        let (own, parts) = base_nt::paint::share(inside, apart, &children);
        self.windows.with(u64::from(hwnd), |w| {
            w.off_card().update.invalidate_region(&own.seen_from(client.left, client.top), true)
        });
        self.sync_paint(hwnd);
        if let Some(at_once) = &mut at_once {
            at_once.push(hwnd);
        }
        for (child, part) in children.into_iter().zip(parts).filter(|(_, part)| !part.is_empty()) {
            // 整个重画的，伸在外面的那一截也欠着，以后挪进来还要画（`Whole/redraw_shrink_moves`）
            let part = if matches!(edge, Edge::Whole) { child.extent() } else { part };
            let (left, top) = (child.window.left, child.window.top);
            let size = (child.window.width(), child.window.height());
            self.windows.with(u64::from(child.hwnd), |w| match edge {
                Edge::Own => w.update.add_border(&part.seen_from(left, top), size),
                // MovePaint 和 MoveKidClip 的 kid_plain_partly_off_back：原来已欠整个
                // 客户区，移回来又露出一截边框，WM_NCPAINT 给 1。只露出一条的仍给区域。
                Edge::Same(_) if w.update.covers(w.client) => w.update.owe_whole_frame(),
                Edge::Same(region) => w.update.add_border(&region.seen_from(left, top), size),
                Edge::Whole => w.update.owe_frame(true, size),
            });
            self.expose(child.hwnd, &part, but, edge, at_once.as_deref_mut().filter(|_| clips));
        }
    }

    /// `hwnd` 外面还有哪一层欠着没画、画的时候会盖到里头来（不带 WS_CLIPCHILDREN 的）：现在画了也要被盖掉、又记成不欠了，
    /// 所以里头的都留到各自的 WM_PAINT，那时外层先画（真 Windows 2025 的 `Outer/*`、`Order/*`，tools/nt-answers/reshape.c：欠着的那块碰不着也一样）
    pub(super) fn painted_over_later(&self, hwnd: u32) -> bool {
        use base_nt::window::WS_CLIPCHILDREN;
        let mut at = hwnd;
        // 父窗口不会绕成圈，没了的答 None
        while let Some(outer) = self.windows.with(u64::from(at), |w| w.parent).filter(|&outer| outer != 0) {
            let over = |w: &mut base_nt::window::Held| w.style & WS_CLIPCHILDREN == 0 && !w.update.region.is_empty();
            if self.windows.with(u64::from(outer), over) == Some(true) {
                return true;
            }
            at = outer;
        }
        false
    }

    /// 子窗口变了，动手的那条线程当场擦父窗口、画兄弟窗口的边框、背景（`list` 是 [`Calls::uncover`] 答的）；别的线程的留到它们自己的
    /// WM_PAINT（真 Windows 的 `Window/thr_uncover_far_hide`、`thr_uncover_self_hide`）。父窗口没了答 None
    pub(super) fn paint_bare(&self, list: &[u32]) -> Option<()> {
        self.paint_exposed(list, false)
    }

    /// 真机 Order/g_5、gp_5：重算孩子边框时，父窗上回推迟的整个边框先画，再擦背景。
    /// 仍由 pay_owed 在回调前取走标记、放开窗口表，客户区留到 BeginPaint。
    pub(super) fn paint_exposed(&self, list: &[u32], reframed: bool) -> Option<()> {
        let (&parent, others) = list.split_first()?;
        if reframed && self.windows.with(parent.into(), |w| w.update.frame && w.update.border.is_none())? {
            self.pay_owed(parent)?;
        } else {
            self.erase_now(parent)?;
        }
        for &hwnd in others.iter().filter(|&&hwnd| self.owns(hwnd)) {
            let _ = self.pay_owed(hwnd);
        }
        Some(())
    }

    /// 欠着的边框、背景现在就画（DefWindowProc 收到 WM_SYNCPAINT、GetUpdateRect 和 GetUpdateRgn 说要擦、RDW_ERASENOW）：
    /// 欠边框的发 WM_NCPAINT，再擦要擦的那块（[`Calls::erase_now`]）；不欠的什么也不发（真 Windows 2025 的 `Window/out_sync_*`）。
    /// 窗口没了答 None
    pub(super) fn pay_owed(&self, hwnd: u32) -> Option<()> {
        if self.owns(hwnd) {
            let handle = u64::from(hwnd);
            if let Some(border) = self.windows.with(handle, |w| w.off_card().update.take_frame())? {
                self.sync_paint(hwnd);
                // 没有边框的窗口去掉过要画的以后只剩个记号，什么也不欠
                let owed = border.as_ref().is_none_or(|border| !border.is_empty());
                self.send_border(hwnd, border)?;
                // 要擦、可没有要画的地方：照样有 WM_ERASEBKGND，DC 什么也画不到（`Window/out_far_frame`）
                let nothing = self
                    .windows
                    .with(handle, |w| w.update.region.is_empty() && std::mem::take(&mut w.off_card().update.erase))?;
                if owed && nothing {
                    self.send_erase_in(hwnd, Rect::default(), None)?;
                }
            }
        }
        self.erase_now(hwnd)
    }

    /// 要擦的当场擦：有要画的、也要擦，发 WM_ERASEBKGND，DC 只画在要画的那块，擦过的清掉。
    /// 窗口没了答 None；别的线程的窗口不等它，留到它自己的 WM_PAINT 里擦
    pub(super) fn erase_now(&self, hwnd: u32) -> Option<()> {
        if !self.owns(hwnd) {
            return self.windows.with(u64::from(hwnd), |_| ());
        }
        let update = self.windows.with(u64::from(hwnd), |w| w.update.clone())?;
        if update.erases() {
            self.windows.with(u64::from(hwnd), |w| w.off_card().update.erase = false);
            self.send_erase_in(hwnd, update.rect(), Some(&update.region))?;
        }
        Some(())
    }

    /// 发 WM_ERASEBKGND（wParam 是一个画在客户区上的 DC，只画在 `clip`、`region` 里，都是客户区坐标），答窗口过程答的；窗口没了答 None。
    fn send_erase_in(&self, hwnd: u32, clip: Rect, region: Option<&Region>) -> Option<i64> {
        let hdc = self.client_dc(hwnd, Some(clip), region);
        let answer = self.send_erase(hwnd, hdc.unwrap_or(0));
        if let Some(hdc) = hdc {
            self.finish_drawing(hdc.into());
        }
        answer
    }

    /// 答 0（没擦）的记下来，以后的 BeginPaint 报 fErase 直到擦成了（`Window/paint_erase_later`）
    fn send_erase(&self, hwnd: u32, hdc: u32) -> Option<i64> {
        let answer = self.send(hwnd, base_nt::window::WM_ERASEBKGND, hdc.into(), 0);
        if let Some(answer) = answer {
            self.windows.with(u64::from(hwnd), |w| w.off_card().update.unerased = answer == 0);
        }
        answer
    }

    /// DefWindowProc 的 WM_ERASEBKGND（文档「WM_ERASEBKGND」）：用类的背景画刷涂 wParam 那个 DC 里的客户区，答 1；
    /// 类没有背景画刷答 0
    pub(super) fn erase_background(&self, hwnd: u64, hdc: u64) -> i64 {
        const COLOR_MAX_PLUS_ONE: u64 = 31;
        let Some(background) = self.windows.with(hwnd, |w| w.background) else { return 0 };
        if background == 0 {
            return 0;
        }
        let Some(dc) = self.find_dc(hdc) else { return 1 };
        let brush = if background <= COLOR_MAX_PLUS_ONE {
            Some(Brush::Color(pixel(base_nt::metrics::system_color(background as i32 - 1))))
        } else {
            let color = self.brush_color(background as u32, None).map(|color| Brush::Color(self.ink(&dc, color)));
            color.or_else(|| self.tiled(background as u32, &dc, false))
        };
        if let Some(brush) = brush {
            let Some(client) = self.windows.with(hwnd, |w| w.client) else { return 1 };
            // 自己窗口的 DC：客户区在这个 DC 里的位置（整个窗口的 DC 要挪一下）；内存 DC、别的窗口的 DC（文档「WM_PRINT」，
            // 控件叫父窗口替它擦底）从 DC 现在的原点起，客户区那么大（真 Windows 的 `Window/defproc_print_where`）
            let own = !dc.memory && dc.window != 0 && self.windows.full(hwnd) == Some(dc.window);
            let (x, y) = match self.dc_place(&dc) {
                Some((origin, _)) if own => origin,
                Some(_) => (client.left, client.top),
                None => return 1,
            };
            self.brush_on(&dc, client.seen_from(x, y), &brush, 0xf0);
        }
        1
    }

    /// 用画刷照光栅操作（不要来源的）涂 `rect`（DC 坐标），裁剪照算
    fn brush_on(&self, dc: &Dc, rect: Rect, brush: &Brush, rop: u8) {
        if dc.map.is_some() {
            return self.paint_rects(&dc.flat(), dc.device_region(rect, self.rows_of(dc)).rects(), brush, rop);
        }
        self.paint_rects(dc, &[rect], brush, rop);
    }

    /// `r`（画的那块像素的坐标）左上角在 DC 的设备坐标里是哪儿；`to` 是 [`Self::pixels_of`] 答的偏移（带着挪过的原点，图案不跟它走）
    fn device_of(dc: &Dc, to: (i32, i32), r: &Rect) -> (i32, i32) {
        base_nt::metrics::less((r.left, r.top), (to.0.wrapping_sub(dc.shift.0), to.1.wrapping_sub(dc.shift.1)))
    }

    /// 画刷的颜色：实心的答颜色（DC 画刷答 DC 属性里的），空画刷、认不得的答 None
    fn brush_color(&self, brush: u32, dc: Option<&Dc>) -> Option<u32> {
        const DC_BRUSH: u32 = 18;
        let gdi = self.gdi.lock().unwrap_or_else(PoisonError::into_inner);
        let table = gdi.as_ref()?;
        let is_dc_brush = brush & 0xffff == Self::stock_handle(table, DC_BRUSH) & 0xffff;
        let found = table.find(brush);
        drop(gdi);
        match found? {
            GdiObject::Brush { style: base_nt::gdi::BS_SOLID, color } => match dc {
                Some(dc) if is_dc_brush => {
                    let mut b = [0u8; 4];
                    let at = dc.attr + crate::wine::dc_attr::BRUSH_COLOR as u64;
                    Some(if self.memory.read(at, &mut b) { u32::from_le_bytes(b) } else { color })
                }
                _ => Some(color),
            },
            _ => None,
        }
    }

    /// GetDC、GetWindowDC、GetDCEx 的窗口：0 和桌面窗口都是整个屏幕（答 0），不在的答 None、错误码 1400
    fn window_for_dc(&self, hwnd: u64) -> Option<u32> {
        if hwnd == 0 || hwnd as u32 == base_nt::window::DESKTOP {
            return Some(0);
        }
        let window = self.windows.full(hwnd).or_else(|| self.window_afar(hwnd));
        if window.is_none() {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
        }
        window
    }

    /// `NtUserGetDCEx(窗口, 裁剪区域, 标志)`（文档「GetDCEx」）：窗口是 0 的是整个屏幕；DCX_WINDOW 的原点在窗口左上角；
    /// 没有 DCX_USESTYLE 的，去不去掉子窗口看 DCX_CLIPCHILDREN，不看窗口样式（真 Windows 的 `Window/sx_kid_clipped`：读得到子窗口的点）。
    /// 领到 DC 才接管交来取交集或扣除的区域。窗口不在答 0、错误码 1400
    pub(super) fn get_dc(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(window) = self.window_for_dc(a.get(0)) else { return Status(0) };
        let flags = a.get(2) as u32;
        // 文档「GetDCEx」：DCX_CACHE 强制用公用 DC。只接普通客户区，其余带特殊裁剪的仍单开。
        let whole = flags & DCX_WINDOW != 0;
        let made = if flags == 0 || flags == DCX_USESTYLE {
            self.client_dc(window, None, None)
        } else if Self::draws_when_locked(flags) {
            self.make_dc(Dc { window, whole, ..Dc::default() })
        } else {
            self.new_dc(window, whole, None, false)
        };
        let Some(handle) = made else { return Status(0) };
        let region = a.get(1) as u32;
        // Window/show_detail 的 WM_NCPAINT 给 1，表示整个窗口，不是区域句柄。
        if region > 1 {
            match flags & (DCX_INTERSECTRGN | DCX_EXCLUDERGN) {
                DCX_INTERSECTRGN => self.take_dc_region(handle, region, RGN_AND),
                DCX_EXCLUDERGN => self.take_dc_region(handle, region, base_nt::region::RGN_DIFF),
                _ => {}
            }
        }
        if flags & DCX_USESTYLE == 0 {
            if let Some(dc) = self.dcs().get_mut(&(handle & 0xffff)).filter(|d| d.handle == handle && !d.private) {
                dc.clip_children = Some(flags & DCX_CLIPCHILDREN != 0);
            }
        }
        Status(handle)
    }

    /// `NtUserGetDC(窗口)`（文档「GetDC」）：窗口是 0 的是整个屏幕，不然是客户区。窗口不在答 0、错误码 1400
    pub(super) fn get_dc_simple(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(window) = self.window_for_dc(a.get(0)) else { return Status(0) };
        Status(self.client_dc(window, None, None).unwrap_or(0))
    }

    /// `NtUserDispatchMessage(MSG *)`（文档「DispatchMessageW」）：借来的 user32 只拿 WM_PAINT、WM_SYSTIMER 来（别的它自己调窗口过程）。
    /// 交给窗口过程，答它答的；窗口是 0 的答 0，窗口不在答 0、错误码 1400
    pub(super) fn dispatch_message(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let mut msg = [0u8; 32];
        if a.get(0) == 0 || !self.memory.read(a.get(0), &mut msg) {
            return Status(0);
        }
        let word = |i: usize| u64::from_le_bytes(msg[i..i + 8].try_into().unwrap());
        let (hwnd, message, wparam, lparam) = (word(0), word(8) as u32, word(16), word(24));
        if hwnd == 0 {
            return Status(0);
        }
        let Some(full) = self.windows.full(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let answer = self.send(full, message, wparam, lparam).unwrap_or(0);
        if message == base_nt::window::WM_PAINT {
            self.painted(full);
        }
        // 答的是 LRESULT：64 位整个交回去（和 SendMessage 一样）
        Status(answer as u64 as u32)
    }

    /// `NtUserGetWindowDC(窗口)`：整个窗口的 DC（文档「GetWindowDC」）
    pub(super) fn get_window_dc(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let Some(window) = self.window_for_dc(a.get(0)) else { return Status(0) };
        Status(self.new_dc(window, true, None, false).unwrap_or(0))
    }

    /// `NtUserReleaseDC(窗口, DC)`（文档「ReleaseDC」）：放掉答 1，认不得答 0
    pub(super) fn release_dc(&self, a: &Arguments) -> Status {
        Status(u32::from(self.free_dc(a.get(1))))
    }

    /// `NtUserBeginPaint(窗口, PAINTSTRUCT *)`（文档「BeginPaint」）：给一个只画在要画的那块里的 DC，要画的清掉；
    /// 要擦的先发 WM_ERASEBKGND，fErase 是「还得程序自己擦」（`Window/paint_erase_*`）；没有要画的也给 DC，rcPaint 是空的
    /// （`Window/paint_valid`）。窗口不在答 0
    pub(super) fn begin_paint(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        let Some(full) = self.windows.full(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        let Some((hdc, paint, erase)) = self.start_paint(full) else { return Status(0) };
        let mut ps = [0u8; PAINT_STRUCT_SIZE];
        ps[0..8].copy_from_slice(&u64::from(hdc).to_le_bytes());
        ps[8..12].copy_from_slice(&u32::from(erase).to_le_bytes());
        ps[12..28].copy_from_slice(&rect_bytes(&paint.in_scale(self.window_scale(hwnd), self.client_units(hwnd))));
        if a.get(1) == 0 || !self.memory.write(a.get(1), &ps) {
            self.finish_drawing(hdc.into());
            return Status(0);
        }
        Status(hdc)
    }

    /// 开始画：要画的清掉，欠着的边框、背景先发（WM_NCPAINT、WM_ERASEBKGND），答一个只画在要画的那块里的 DC、包住它的矩形
    /// （客户区坐标）、还得程序自己擦吗。要画的地方整个被子窗口、兄弟窗口盖住的是空的，也不擦（`Window/redraw_clip_part`）；
    /// 锁着不画的也是（[`locked`]）。窗口没了答 None
    fn start_paint(&self, full: u32) -> Option<(u32, Rect, bool)> {
        let hwnd = u64::from(full);
        let mut update = self.windows.with(hwnd, |w| {
            let update = w.update.clone();
            w.off_card().update.clear();
            // 画面是程序交来的窗口：WM_PAINT 照来，可是没有能画的地方，也不擦背景（真 Windows 的 `Window/layered_update_begin`）
            if w.layer.is_updated() {
                base_nt::paint::Update::default()
            } else {
                update
            }
        })?;
        if self.is_locked(full) {
            update.region = base_nt::region::Region::empty();
            update.erase = false;
        }
        self.sync_paint(full);
        self.caret_begin_paint(full);
        let (asked, region) = (update.rect(), update.region.clone());
        if let Some(border) = update.take_frame() {
            self.send_border(full, border)?;
        }
        self.leftover_child_borders(full);
        let hdc = self.client_dc(full, Some(asked), Some(&region))?;
        // 看得见的那块在屏幕上，答的是客户区坐标
        let seen = self.find_dc(u64::from(hdc)).map(|dc| self.system_region(&dc).bounds()).unwrap_or_default();
        // 擦背景和画用同一个 DC：程序擦的时候改的颜色、字体、原点，画的时候还在（EraseDc/common_*）
        if update.erases() && !is_empty(&seen) && self.send_erase(full, hdc).is_none() {
            self.finish_drawing(hdc.into());
            return None;
        }
        let (erase, client) = self.windows.with(hwnd, |w| (w.update.unerased, w.client))?;
        let paint = if is_empty(&seen) { Rect::default() } else { seen.seen_from(client.left, client.top) };
        Some((hdc, paint, erase))
    }

    /// `NtUserEndPaint(窗口, PAINTSTRUCT *)`（文档「EndPaint」）：放掉 BeginPaint 给的 DC，画的交给 Mac。答 1
    pub(super) fn end_paint(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let mut hdc = [0u8; 8];
        if a.get(1) != 0 && self.memory.read(a.get(1), &mut hdc) {
            self.finish_drawing(u64::from_le_bytes(hdc));
        }
        self.caret_end_paint(a.get(0));
        Status(1)
    }

    /// DefWindowProc 的 WM_PAINT：BeginPaint、EndPaint，要画的就清掉了（`Window/paint_default`）
    pub(super) fn default_paint(&self, hwnd: u64) {
        let Some(full) = self.windows.full(hwnd) else { return };
        let Some((hdc, ..)) = self.start_paint(full) else { return };
        self.finish_drawing(hdc.into());
        self.caret_end_paint(hwnd);
        if let Some(top) = self.windows.top_level(hwnd) {
            self.present(top);
        }
    }

    /// `NtUserGetUpdateRect(窗口, RECT *, 擦不擦)`（文档「GetUpdateRect」）：有要画的答 1，矩形写包住它的（客户区坐标），
    /// 没有的写全 0；说要擦的，欠着的边框、背景先画（[`Calls::pay_owed`]，`Window/out_rect_erase`），不要擦的，欠着的边框也算
    /// （[`base_nt::paint::Update::asked`]）。窗口不在答 0、错误码 1400
    pub(super) fn get_update_rect(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        let Some(full) = self.windows.full(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        if a.get(2) as u32 != 0 && self.pay_owed(full).is_none() {
            return Status(0);
        }
        let look = |w: &mut base_nt::window::Held| {
            let window = w.window.seen_from(w.client.left, w.client.top);
            (w.update.asked(w.window, w.client), w.update.owes_border(), window)
        };
        let Some((rect, border, window)) = self.windows.with(hwnd, look) else { return Status(0) };
        let rect = self.inside_parents(full, rect).map_or(rect, |inside| intersect(&rect, &inside));
        // 整个伸在父窗口外面的，边框也不算（`UpdateClip/out`）
        let border = border && self.inside_parents(full, window).is_none_or(|inside| !is_empty(&inside));
        let rect = rect.in_scale(self.window_scale(hwnd), self.client_units(hwnd));
        if a.get(1) != 0 && !self.memory.write(a.get(1), &rect_bytes(&rect)) {
            return Status(0);
        }
        // 只露出边框、一点也不在客户区里的：矩形是空的，也答有（`Window/sk_border_only`）
        Status(u32::from(border || !is_empty(&rect)))
    }

    /// 子窗口 `hwnd` 的 `part`（客户区坐标）落在它每一层父窗口的客户区里的那块（包住它的矩形）：问还要画哪里的时候，伸在外面的不算（真 Windows 2025 的
    /// `UpdateClip/cut`、`deep`、`out`；记着的还是整块，挪进来就都要画，`cut_moved_in`）；上面的兄弟盖着的照样算（`lower`）。
    /// 顶层窗口的不裁，答 None
    pub(super) fn inside_parents(&self, hwnd: u32, part: Rect) -> Option<Rect> {
        let (mut parent, client, scale) = self.windows.with(u64::from(hwnd), |w| (w.parent, w.client, w.scale()))?;
        if parent == 0 {
            return None;
        }
        let mut left = offset(&part, client.left, client.top);
        // 两边同时换父时看见的可能不是同一刻的树，最多走窗口总数那么多步。
        for _ in 0..0x8000 {
            if parent == 0 {
                break;
            }
            let (above, area) = self
                .windows
                .with(u64::from(parent), |w| (w.parent, w.client.in_scale(w.scale(), scale)))
                .or_else(|| self.windows.raw_card(parent.into()).map(|p| (p.parent, p.viewed(scale).client)))?;
            left = intersect(&left, &area);
            parent = above;
        }
        Some(if is_empty(&left) { Rect::default() } else { left.seen_from(client.left, client.top) })
    }

    /// `NtUserGetUpdateRgn(窗口, 区域, 擦不擦)`（文档「GetUpdateRgn」）：要画的地方（客户区坐标）拷进区域，答它的种类；
    /// 说要擦的，欠着的边框、背景先画（同 GetUpdateRect）；只欠着边框的答 NULLREGION（`Window/redraw_free_valid`）。
    /// 窗口不在答 ERROR、错误码 1400
    pub(super) fn get_update_rgn(&self, a: &Arguments) -> Status {
        if !self.wine_checked.load(Ordering::Relaxed) {
            return Status::NOT_IMPLEMENTED;
        }
        let hwnd = a.get(0);
        let Some(full) = self.windows.full(hwnd) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        if a.get(2) as u32 != 0 && self.pay_owed(full).is_none() {
            return Status(0);
        }
        let Some(mut region) = self.windows.with(hwnd, |w| w.update.region.clone()) else { return Status(0) };
        if let Some(inside) = self.inside_parents(full, region.bounds()) {
            region = region.combine(&Region::rect(inside), RGN_AND).unwrap_or(region);
        }
        let region = region.in_scale(self.window_scale(hwnd), self.client_units(hwnd));
        let kind = region.kind() as u32;
        if !self.replace_region(a.get(1) as u32, region) {
            return Status(0);
        }
        Status(kind)
    }

    /// 投递的 WM_PAINT 窗口过程处理完了：没有 BeginPaint 的（只 ValidateRect 的常见），欠着的边框、背景现在画，不然 WM_PAINT 一直来
    /// （真 Windows 2025 的 `Window/out_paint_only_valid`、`out_paint_nothing`）
    pub(super) fn painted(&self, full: u32) {
        if self.windows.with(u64::from(full), |w| w.update.frame) == Some(true) {
            let _ = self.pay_owed(full);
        }
    }

    /// `NtGdiGetDCObject(DC, 哪一类)`（文档「GetCurrentObject」；类是 Wine 的 NTGDI_OBJ_*）：选着的那个；认不得的 DC、类答 0
    pub(super) fn dc_object(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        Status(match a.get(1) as u32 {
            0x10_0000 => dc.brush,
            0x30_0000 => dc.pen,
            0x0a_0000 => dc.font,
            0x05_0000 => dc.bitmap,
            0x08_0000 => dc.palette,
            _ => 0,
        })
    }

    /// 选进 DC：`kind` 是 GetObjectType 的类（画刷、画笔、字体），对象不是这一类答 0；答原来选着的
    fn select(&self, a: &Arguments, kind: u32) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let object = a.get(1) as u32;
        let full = {
            let gdi = self.gdi.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(table) = gdi.as_ref() else { return Status(0) };
            match table.find(object) {
                // 画笔这一类也收 ExtCreatePen 的（OBJ_EXTPEN）
                Some(found)
                    if found.kind() == kind
                        || (kind == base_nt::gdi::OBJ_PEN && found.kind() == base_nt::gdi::OBJ_EXTPEN) =>
                {
                    table.full(object).unwrap_or(object)
                }
                _ => return Status(0),
            }
        };
        let mut dcs = self.dcs();
        let Some(kept) = dcs.get_mut(&(dc.handle & 0xffff)) else { return Status(0) };
        let old = match kind {
            base_nt::gdi::OBJ_BRUSH => std::mem::replace(&mut kept.brush, full),
            base_nt::gdi::OBJ_FONT => std::mem::replace(&mut kept.font, full),
            _ => std::mem::replace(&mut kept.pen, full),
        };
        Status(old)
    }

    /// `NtGdiSelectBrush(DC, 画刷)`（文档「SelectObject」）
    pub(super) fn select_brush(&self, a: &Arguments) -> Status {
        self.select(a, base_nt::gdi::OBJ_BRUSH)
    }

    /// `NtGdiSelectPen(DC, 画笔)`（文档「SelectObject」）
    pub(super) fn select_pen(&self, a: &Arguments) -> Status {
        self.select(a, base_nt::gdi::OBJ_PEN)
    }

    /// `NtGdiSelectFont(DC, 字体)`（文档「SelectObject」，ADR 0284）
    pub(super) fn select_font(&self, a: &Arguments) -> Status {
        self.select(a, base_nt::gdi::OBJ_FONT)
    }

    /// `NtGdiPatBlt(DC, 左, 上, 宽, 高, 光栅操作)`（文档「PatBlt」）：用选着的画刷照光栅操作涂一块（FillRect 就是这个；
    /// 不要来源的 256 种里哪种都行，[`base_nt::paint::ternary`]）。宽高是负的往左、往上算；要图案的、画刷是空的什么也不画。
    /// 认不得的 DC 答 0；要来源的光栅操作说一次、答 0
    pub(super) fn pat_blt(&self, a: &Arguments) -> Status {
        let Some(dc) = self.find_dc(a.get(0)) else { return Status(0) };
        let at = |i: usize| a.get(i) as u32 as i32;
        let (left, top, width, height, rop) = (at(1), at(2), at(3), at(4), (a.get(5) as u32 >> 16) as u8);
        // 另一头照真机绕圈（farshape.c 的 patblt_w_*、patblt_x_*）
        let (right, bottom) = (left.wrapping_add(width), top.wrapping_add(height));
        let (x0, x1, y0, y1) = (left.min(right), left.max(right), top.min(bottom), top.max(bottom));
        if uses_source(rop) {
            self.not_done("NtGdiPatBlt", a.get(5) as u32, Some("要来源的光栅操作"));
            return Status(0);
        }
        let brush = if uses_pattern(rop) {
            let Some(brush) = self.brush_of(dc.brush, &dc) else { return Status(1) };
            brush
        } else {
            Brush::Color(0)
        };
        self.brush_on(&dc, Rect { left: x0, top: y0, right: x1, bottom: y1 }, &brush, rop);
        Status(1)
    }

    /// DC 属性在程序内存里的地方（测试用，gdi32 自己读写的那一块）
    pub fn dc_attr_of(&self, hdc: u64) -> Option<u64> {
        self.find_dc(hdc).map(|dc| dc.attr)
    }

    /// 窗口画面里 (`x`, `y`)（顶层窗口客户区坐标）的颜色（测试用）；还没画过的答 None
    pub fn canvas_color(&self, top: u32, x: i32, y: i32) -> Option<u32> {
        let (area, client) = (self.canvas_area(top)?, self.windows.with(u64::from(top), |w| w.client)?);
        let canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
        canvases.get(&top)?.surface.as_ref()?.color_at(x + client.left - area.left, y + client.top - area.top)
    }

    /// 顶层窗口的画面盖住哪一块（屏幕坐标）：窗口去掉边框、标题栏剩下的（[`base_nt::window::inner_rect`]：菜单栏、滚动条、
    /// 客户区），Mac 窗口露出来的也是这一块；边框、标题栏 Mac 那一半自己画。客户区伸进了标题栏的（程序自己画标题栏）连那里一起
    /// （[`base_nt::window::canvas_rect`]）
    pub(crate) fn canvas_area(&self, top: u32) -> Option<Rect> {
        self.windows.with(u64::from(top), |w| w.canvas())
    }

    /// 发 WM_NCPAINT：`whole` 的 wParam 是 1（整个窗口），不然是一个窗口那么大的区域（屏幕坐标），发完删掉
    /// （真 Windows：刚显示的是 1，挪了、改了大小的是区域，`Window/show_detail`、`move_detail`）
    pub(super) fn send_nc_paint(&self, hwnd: u32, whole: bool) -> Option<()> {
        if whole {
            return self.send_border(hwnd, None);
        }
        let size = self.windows.with(u64::from(hwnd), |w| (w.window.width(), w.window.height()))?;
        let all = Rect { left: 0, top: 0, right: size.0, bottom: size.1 };
        self.send_border(hwnd, Some(base_nt::region::Region::rect(all)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_rects() {
        assert_eq!(millimetres(1024), 271);
        assert_eq!(rect_from(&rect_bytes(&Rect { left: -1, top: 2, right: 3, bottom: 4 })).left, -1);
    }
}
