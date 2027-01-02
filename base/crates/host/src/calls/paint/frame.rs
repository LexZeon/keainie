// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口的边框和标题栏里 Mac 那一半不管的（子窗口的、没标题栏也不能拖大小的弹出窗口的），还有 DefWindowProc 的 WM_PRINT。
//! 颜色、一圈一圈怎么摆照真 Windows 2025 的 `Window/frame_*`（[`base_nt::defproc::border_rings`]）；
//! WM_PRINT 发什么、画在哪照 `Window/defproc_print_*`、`frame_print_order`。

use base_nt::defproc::*;

use super::*;

/// 文档「GetSysColor」
const COLOR_ACTIVECAPTION: i32 = 2;
const COLOR_INACTIVECAPTION: i32 = 3;
const COLOR_CAPTIONTEXT: i32 = 9;
const COLOR_GRADIENTACTIVECAPTION: i32 = 27;
const COLOR_GRADIENTINACTIVECAPTION: i32 = 28;

/// 画在窗口上的一层：一块块颜色、一串字、一个图标（窗口坐标）
#[derive(Default)]
struct Frame {
    pieces: Vec<(Rect, u32)>,
    title: Option<((i32, i32), Vec<u16>, u32)>,
    icon: Option<(u64, i32, i32)>,
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect { left, top, right, bottom }
}

/// ncclip.c 的 Clip/bare_*：整窗都给了客户区，默认过程仍画其中几样。
/// 只管重算过的整窗。只改样式、局部伸进标题栏、程序另给形状的仍按原客户区裁。
#[derive(Clone, Copy)]
struct FullClient {
    style: u32,
    ex_style: u32,
    bounds: Rect,
    menu: u64,
}

impl FullClient {
    fn of(w: &base_nt::window::Window) -> Option<Self> {
        use base_nt::window::*;
        const PARTS: u32 = WS_CHILD | WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_VSCROLL | WS_HSCROLL;
        // 另有客户区凹边、镜像布局或自带外框的摆位待真机，仍不覆盖客户区。
        const EXTRA: u32 = WS_EX_CLIENTEDGE | WS_EX_DLGMODALFRAME | WS_EX_STATICEDGE | WS_EX_LAYOUTRTL;
        if w.window != w.client
            || w.shape.is_some()
            || w.kept.full_client_style == 0
            || w.ex_style & EXTRA != 0
            || (w.style ^ w.kept.full_client_style) & PARTS != 0
        {
            return None;
        }
        Some(Self {
            style: w.style,
            ex_style: w.ex_style,
            bounds: w.window,
            menu: if w.style & WS_CHILD == 0 { w.menu } else { 0 },
        })
    }
}

/// 没有标题栏的各圈颜色（Window/frame_*）。
fn border_colors(style: u32, ex_style: u32, window: Rect) -> Vec<(Rect, u32)> {
    ring_pieces(&border_rings(style, ex_style), window.width(), window.height())
        .into_iter()
        .map(|(r, index)| (r, base_nt::metrics::system_color(index)))
        .collect()
}

/// 只有一圈的方框
fn outline(pieces: &mut Vec<(Rect, u32)>, r: Rect, color: u32) {
    pieces.push((Rect { bottom: r.top + 1, ..r }, color));
    pieces.push((Rect { top: r.bottom - 1, ..r }, color));
    pieces.push((Rect { right: r.left + 1, ..r }, color));
    pieces.push((Rect { left: r.right - 1, ..r }, color));
}

/// 两个颜色（0x00BBGGRR）之间第 `i` 格（一共 `n` 格）
fn between(from: u32, to: u32, i: i32, n: i32) -> u32 {
    let part = |shift: u32| {
        let (a, b) = ((from >> shift & 0xff) as i32, (to >> shift & 0xff) as i32);
        ((a + (b - a) * i / n.max(1)) as u32 & 0xff) << shift
    };
    part(0) | part(8) | part(16)
}

/// 文档「DrawFrameControl」的 DFC_CAPTION。直线按整像素排，两倍屏斜线逐行走一个像素。
fn glyph(pieces: &mut Vec<(Rect, u32)>, r: Rect, hit: u8, zoomed: bool, s: i32, ink: u32) {
    let (cx, cy) = (r.left.midpoint(r.right), r.top.midpoint(r.bottom));
    let mut line = |l, t, r, b| pieces.push((rect(cx + l * s, cy + t * s, cx + r * s, cy + b * s), ink));
    match hit {
        8 => line(-5, 2, 5, 4),
        9 => {
            let d = if zoomed { 2 } else { 0 };
            line(-5, -4 + d, 5 - d, -3 + d);
            line(-5, 3, 5 - d, 4);
            line(-5, -3 + d, -4, 3);
            line(4 - d, -3 + d, 5 - d, 3);
            if zoomed {
                line(-3, -4, 5, -3);
                line(-3, -3, -2, -2);
                line(4, -3, 5, 2);
                line(3, 1, 4, 2);
            }
        }
        _ => {
            for d in 0..7 * s {
                let y = cy - 3 * s + d;
                pieces.push((rect(cx - 4 * s + d, y, cx - 2 * s + d, y + 1), ink));
                pieces.push((rect(cx + 2 * s - d, y, cx + 4 * s - d, y + 1), ink));
            }
        }
    }
}

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 窗口的边框、标题栏要画的；Mac 那一半画的（[`base_nt::window::Window::draws_frame`] 答 false）是空的
    fn frame_of(&self, hwnd: u32) -> Frame {
        let _units = base_nt::metrics::layout_at(self.window_scale(hwnd.into()));
        use base_nt::window::*;
        let mut out = Frame::default();
        let look = |w: &mut Held| {
            (w.style, w.ex_style, w.window, w.kept.caption_active, w.kept.caption_button, w.draws_frame())
        };
        let Some((style, ex_style, window, active, button, ours)) = self.windows.with(u64::from(hwnd), look) else {
            return out;
        };
        if !ours {
            return out;
        }
        let (width, height) = (window.width(), window.height());
        let color = base_nt::metrics::system_color;
        if !has_caption(style) {
            out.pieces = border_colors(style, ex_style, window);
            return out;
        }
        // 带标题栏的子窗口（MDI 的文档窗口）：最外面一圈深的、里面一圈浅的（真 Windows 主题里的颜色，`frame_caption`、`frame_mdi`），
        // 标题栏从上到下由 COLOR_ACTIVECAPTION 变到 COLOR_GRADIENTACTIVECAPTION（不活动的是另一对），边框和下面的一样
        let inner = inner_rect(style, ex_style, window);
        let (left, top) = window.local((inner.left, inner.top));
        let (dark, light, from, to) = if active {
            (0x34_3434, 0xff_ffff, color(COLOR_ACTIVECAPTION), color(COLOR_GRADIENTACTIVECAPTION))
        } else {
            (0x4d_4d4d, 0xf3_ece9, color(COLOR_INACTIVECAPTION), color(COLOR_GRADIENTINACTIVECAPTION))
        };
        for y in 2..top.min(height) {
            out.pieces.push((rect(0, y, width, y + 1), between(from, to, y - 2, top - 3)));
        }
        out.pieces.push((rect(0, top, left, height), to));
        out.pieces.push((rect(width - left, top, width, height), to));
        out.pieces
            .push((rect(0, height.saturating_sub(window.bottom.saturating_sub(inner.bottom)), width, height), to));
        // 真机 edit/rings.c 的 s00c00000 x20000：浅边少左边最外一圈。
        // ScrollSmall/caption_vh_60x16：高度不够时标题栏直接裁断，下边不反盖到标题上。
        let start = if static_edge(ex_style) && style & WS_THICKFRAME == 0 { -1 } else { 0 };
        let end = height.max(top + 2);
        outline(&mut out.pieces, rect(start + 1, 1, width - 1, end - 1), light);
        outline(&mut out.pieces, rect(start, 0, width, end), dark);
        // 真机 edit/rings.c 和 ScrollSmall/caption_vh_60x30：非活动窗口的标题两侧
        // 是 4d，标题以下的左右和底边是 4c。客户区凹边仍用系统颜色。
        if !active && height > top {
            let side = 0x4c_4c4c;
            out.pieces.push((rect(start, top, start + 1, height), side));
            out.pieces.push((rect(width - 1, top, width, height), side));
            out.pieces.push((rect(0, height - 1, width, height), side));
        }
        if ex_style & WS_EX_CLIENTEDGE != 0 {
            let edges = ring_pieces(&border_rings(0, WS_EX_CLIENTEDGE), inner.width(), inner.height());
            out.pieces.extend(edges.into_iter().map(|(r, index)| (offset(&r, left, top), color(index))));
        }

        // 文档「High DPI Desktop Application Development on Windows」：按 DPI 排按钮，斜线按像素重画。
        let s = base_nt::metrics::layout_scale();
        let small = ex_style & WS_EX_TOOLWINDOW != 0;
        let mut room = width - left.max(4 * s);
        if style & WS_SYSMENU != 0 {
            // 文档「Parts and States」的 CBS_NORMAL、HOT、PUSHED、DISABLED。配色沿用底座，
            // CB/rect_* 给按钮占的地方，像素照窗口 DPI 重画，不把一倍图放大。
            let edge = if active { 0x8a_7160 } else { 0xa9_8f84 };
            let buttons = caption::buttons(style, ex_style, rect(0, 0, width, height), false);
            let gray = self.close_disabled(hwnd);
            for (i, hit) in [(5, 20), (3, 9), (2, 8)] {
                let b = buttons[i];
                if b.rect.width() <= 0 {
                    continue;
                }
                let r = rect(b.rect.left + s, b.rect.top.max(2 * s), b.rect.right - s, b.rect.bottom - 2 * s);
                let disabled = b.state != 0 || (hit == 20 && gray);
                let hot = !disabled && button.0 == hit;
                let red = hit == 20 && !disabled && (hot || active && !small);
                let fill = match (red, hot, button.1) {
                    (true, true, true) => Some(0x28_328b),
                    (true, true, false) => Some(0x33_43e5),
                    (true, false, _) => Some(0x3c_4cc9),
                    (false, true, true) => Some(0xab_8763),
                    (false, true, false) => Some(0xe9_d3b8),
                    _ => None,
                };
                if let Some(color) = fill {
                    out.pieces.push((r, color));
                }
                outline(&mut out.pieces, r, edge);
                let ink = if disabled {
                    color(17)
                } else if red {
                    0xff_ffff
                } else {
                    0x53_4a42
                };
                glyph(&mut out.pieces, r, hit, style & WS_MAXIMIZE != 0, s, ink);
                room = room.min(r.left - 2 * s);
            }
        }
        let mut x = left.max(3 * s) + 2 * s;
        if style & WS_SYSMENU != 0 && !small {
            if let Some(icon) = self.small_icon(hwnd) {
                out.icon = Some((icon, x, 2 * s + (top - 18 * s) / 2 + 2 * s));
                x += 20 * s;
            }
        }
        let text = self.windows.with(u64::from(hwnd), |w| w.text.clone()).unwrap_or_default();
        let lf = base_nt::params::menu_font();
        if let Some(chosen) = crate::fonts::choose(&lf).filter(|_| !text.is_empty()) {
            let (text, _) = fit(&text, room - x, |t| chosen.layout(t, false).iter().map(|l| l.2).sum());
            let ink = if active { color(COLOR_CAPTIONTEXT) } else { 0x99_9999 };
            out.title = Some(((x, (top + 2 - chosen.sized().height()) / 2 + 2), text, ink));
        }
        out
    }

    /// 标题栏上的小图标：WM_SETICON 给的小的、大的，类的小的、大的，头一个有的（文档「WM_GETICON」「WNDCLASSEXW」的 hIconSm）
    pub(in crate::calls) fn small_icon(&self, hwnd: u32) -> Option<u64> {
        let (kept, class, instance) = self
            .windows
            .with(u64::from(hwnd), |w| ((w.kept.icon_small, w.kept.icon_copy, w.kept.icon_big), w.class, w.instance))?;
        let class = self.classes.by_atom(class, instance).map_or((0, 0), |c| (c.fields.small_icon, c.fields.icon));
        [kept.0, kept.1, kept.2, class.0, class.1].into_iter().find(|&icon| icon != 0)
    }

    /// 在 `hdc` 的 (`x`, `y`) 画系统小图标（SM_CXSMICON）
    pub(in crate::calls) fn draw_small_icon(&self, hdc: u32, icon: u64, (x, y): (i32, i32)) {
        const DI_NORMAL: u64 = 3;
        let size = (16 * base_nt::metrics::layout_scale()) as u64;
        self.draw_icon_ex(&Arguments::over(&[u64::from(hdc), x as u64, y as u64, icon, size, size, 0, 0, DI_NORMAL]));
    }

    /// 把边框画在 `dc` 上，窗口左上角在 DC 的 (0, 0)
    fn draw_frame_on(&self, dc: &Dc, frame: &Frame) {
        let _units = base_nt::metrics::layout_at(self.window_scale(dc.window.into()));
        self.fill_colors(dc, &frame.pieces);
        if let Some((icon, x, y)) = frame.icon {
            self.draw_small_icon(dc.handle, icon, (x, y));
        }
        if let Some((at, text, color)) = &frame.title {
            self.plain_text(dc, *at, text, &base_nt::params::menu_font(), *color, None);
        }
    }

    pub(in crate::calls) fn paint_nonclient(&self, hwnd: u32, asked: u64) {
        let look = |w: &mut base_nt::window::Held| w.paints_outside().then(|| FullClient::of(w));
        let Some(Some(full)) = self.windows.with(hwnd.into(), look) else { return };
        if let Some(full) = full {
            self.paint_over_client(hwnd, full, asked, false);
            return;
        }
        let part = self.frame_part(hwnd, asked);
        if !part.is_empty() {
            self.draw_frame(hwnd, &part);
            self.draw_scroll_bars(hwnd, &part);
            self.draw_menu_bar(hwnd, &part);
        }
    }

    /// 真机 Clip/bare_bars_two、bare_borderbar_corner、bare_over_menu_corner：
    /// 给定区域是屏幕坐标，先在屏幕上相交，再按窗口原点换算。整窗客户区不交给自绘回调。
    fn paint_over_client(&self, hwnd: u32, full: FullClient, asked: u64, activating: bool) {
        use base_nt::region::{RGN_AND, RGN_DIFF};
        use base_nt::window::*;
        let FullClient { style, ex_style, bounds, menu } = full;
        let _units = base_nt::metrics::layout_at(self.window_scale(hwnd.into()));
        let caption = has_caption(style);
        let bars = style & (WS_HSCROLL | WS_VSCROLL) != 0;
        // bare_caption_all 画子窗标题和边框，bare_over_all 不画顶层的标题。
        // bare_thick 只有激活才画，bare_borderbar 则连同竖条一起要求画细边。
        if !(caption || bars || activating && style & WS_THICKFRAME != 0) {
            return;
        }
        let part = self.requested_frame(bounds, Region::rect(bounds), asked);
        if part.is_empty() {
            return;
        }
        let window = rect(0, 0, bounds.width(), bounds.height());
        let inner = inner_rect(style, ex_style, window);
        let edge = part.combine(&Region::rect(inner), RGN_DIFF).unwrap_or_default();
        if !edge.is_empty() {
            if has_own_frame(style) {
                self.draw_frame(hwnd, &edge);
            } else if !caption && activating {
                // bare_top_thick_activate：Mac 画的边框在客户区外，窗口 DC 里也要有这一圈。
                self.fill_window(hwnd, Some(&edge), &border_colors(style, ex_style, window));
            }
        }
        // bare_bars_all、bare_top_bars_two 只改右下角 17×17，条本身仍在客户区以外。
        if style & (WS_HSCROLL | WS_VSCROLL) == WS_HSCROLL | WS_VSCROLL
            && bars_fit(style, ex_style, menu != 0, window) == [true, true]
        {
            let c = client_rect(style, ex_style, menu != 0, window);
            let corner = rect(c.right, c.bottom, inner.right, inner.bottom);
            self.fill_window(hwnd, Some(&part), &[(corner, scroll::bar::TRACK)]);
        }
        // bare_over_menu_all 是菜单栏连下面一行，bare_menu_all 没有标题栏，不画。
        if caption && menu != 0 && self.plain_bar(menu) {
            let mut bar = menu_bar_rect(style, ex_style, window, self.menu_bar_height(menu));
            bar.bottom = bar.bottom.saturating_add(1);
            let clip = part.combine(&Region::rect(bar), RGN_AND).unwrap_or_default();
            if !clip.is_empty() {
                self.draw_menu_items(hwnd, &clip, None);
            }
        }
    }

    /// 真机 ncclip.c 的 `Clip/*_activate`：换活动状态时，标题栏、粗框和带滚动条的边框重画，
    /// 单独的细边、对话框边、客户区凹边不动。menu_activate 只画菜单栏的 178×20。
    pub(in crate::calls) fn activate_frame(&self, hwnd: u32, active: bool, redraw: bool) {
        use base_nt::window::*;
        let change = |w: &mut Held| {
            let changed = std::mem::replace(&mut w.off_card().kept.caption_active, active) != active;
            let bars = w.style & (WS_VSCROLL | WS_HSCROLL) != 0;
            let frame = w.draws_frame() && (bars || has_caption(w.style) || w.style & WS_THICKFRAME != 0);
            let menu = w.style & WS_CHILD == 0 && w.menu != 0;
            (changed && redraw, frame, bars, menu, FullClient::of(w))
        };
        let Some((true, frame, bars, menu, full)) = self.windows.with(hwnd.into(), change) else { return };
        if let Some(full) = full {
            self.paint_over_client(hwnd, full, 1, true);
            return;
        }
        if !frame && !bars && !menu {
            return;
        }
        let part = self.frame_part(hwnd, 1);
        if part.is_empty() {
            return;
        }
        if frame {
            self.draw_frame(hwnd, &part);
        }
        if bars {
            self.draw_scroll_bars(hwnd, &part);
        }
        // 真机卷只量了普通菜单。自绘项会回调程序，何时问它仍待真机。
        if menu && self.window_menu(hwnd.into()).is_some_and(|m| self.plain_bar(m)) {
            self.draw_menu_items(hwnd, &part, None);
        }
    }

    fn plain_bar(&self, menu: u64) -> bool {
        self.icons.with_menu(menu, |m| m.items.iter().all(|i| !i.is_owned())) == Some(true)
    }

    /// 普通边框、滚动条、菜单栏能画在哪（窗口坐标）：窗口去掉客户区。
    /// `asked` 是 WM_NCPAINT 的 wParam：1 是整个，区域的只画它里头的（文档「WM_NCPAINT」），0 的只有带标题栏、滚动条的才画。
    /// 真 Windows 2025 的 `Clip/*`、`Keep/*`（tools/nt-answers/ncclip.c）。整窗客户区的例外见 [`Self::paint_over_client`]。
    pub(in crate::calls) fn frame_part(&self, hwnd: u32, asked: u64) -> Region {
        use base_nt::region::RGN_DIFF;
        use base_nt::window::*;
        let look = |w: &mut Held| {
            let parts = has_caption(w.style) || w.style & (WS_VSCROLL | WS_HSCROLL) != 0;
            (w.window, w.client, parts)
        };
        let Some((window, client, parts)) = self.windows.with(u64::from(hwnd), look) else { return Region::empty() };
        if asked == 0 && !parts {
            return Region::empty();
        }
        let ring = Region::rect(window).combine(&Region::rect(client), RGN_DIFF).unwrap_or_default();
        self.requested_frame(window, ring, asked)
    }

    /// 文档 WM_NCPAINT：wParam 是区域时，普通边框和铺满窗口的客户区都只画交集。
    fn requested_frame(&self, window: Rect, area: Region, asked: u64) -> Region {
        let clip = match asked {
            0 | 1 => None,
            _ => self.region_of(asked as u32),
        };
        let area = match clip {
            Some(r) => area.combine(&r, base_nt::region::RGN_AND).unwrap_or_default(),
            None => area,
        };
        area.offset(window.left.saturating_neg(), window.top.saturating_neg())
    }

    /// 窗口 `hwnd` 整个窗口的 DC，只画在 `part`（窗口坐标）里，不管的给 None
    pub(in crate::calls) fn part_dc(&self, hwnd: u32, part: Option<&Region>) -> Option<u32> {
        let hdc = self.new_dc(hwnd, true, part.map(Region::bounds), false)?;
        if let Some(part) = part.filter(|part| part.rects().len() > 1) {
            self.set_paint_region(hdc, part.clone());
        }
        Some(hdc)
    }

    /// 窗口自己的边框、标题栏，画在 `part` 里（[`Self::frame_part`]）
    pub(in crate::calls) fn draw_frame(&self, hwnd: u32, part: &Region) {
        self.draw_frame_in(hwnd, || part.clone());
    }

    /// 同 [`Self::draw_frame`]，`part` 有东西要画才问（顶层窗口有标题栏的边框是 Mac 那一半画，换前台时这里没有要画的）
    pub(in crate::calls) fn draw_frame_in(&self, hwnd: u32, part: impl FnOnce() -> Region) {
        let frame = self.frame_of(hwnd);
        if frame.pieces.is_empty() {
            return;
        }
        let part = part();
        if part.is_empty() {
            return;
        }
        let Some(hdc) = self.part_dc(hwnd, Some(&part)) else { return };
        if let Some(dc) = self.find_dc(u64::from(hdc)) {
            self.draw_frame_on(&dc, &frame);
        }
        self.free_dc(u64::from(hdc));
    }

    /// 把 `hdc` 的原点挪 (`dx`, `dy`)、裁到 `clip`（挪以前的逻辑坐标，不裁给 None），叫 `run`，再摆回去
    pub(in crate::calls) fn with_origin(&self, hdc: u64, (dx, dy): (i32, i32), clip: Option<Rect>, run: impl FnOnce()) {
        use crate::wine::dc_attr::VPORT_ORG;
        use base_nt::region::RGN_AND;
        let Some(dc) = self.find_dc(hdc) else { return };
        let at = dc.attr + VPORT_ORG as u64;
        let mut before = [0u8; 8];
        if !self.memory.read(at, &mut before) {
            return;
        }
        let old = self.clipping(&dc);
        let (x, y) =
            (i32::from_le_bytes(before[..4].try_into().unwrap()), i32::from_le_bytes(before[4..].try_into().unwrap()));
        let mut now = [0u8; 8];
        now[..4].copy_from_slice(&x.wrapping_add(dx).to_le_bytes());
        now[4..].copy_from_slice(&y.wrapping_add(dy).to_le_bytes());
        self.memory.write(at, &now);
        if let Some(r) = clip {
            let r = dc.device_region(r, self.clip_rows(&dc));
            let clip = match &old.clip {
                Some(c) => c.combine(&r, RGN_AND).unwrap_or_default(),
                None => r,
            };
            self.set_clipping(&dc, Some(clip), old.meta.clone());
        }
        self.refresh_map(dc.handle);
        run();
        // 程序自己存着、没还原的不管：原点、裁剪照进来时的
        if self.find_dc(hdc).is_some() {
            self.memory.write(at, &before);
            self.refresh_map(dc.handle);
            self.set_clipping(&dc, old.clip, old.meta);
        }
    }

    /// DefWindowProc 的 WM_PRINT（文档「WM_PRINT」「WM_PRINTCLIENT」，真 Windows 的 `Window/defproc_print_*`）：
    /// - PRF_CHECKVISIBLE 而且看不见：答 0，什么也不画；
    /// - PRF_NONCLIENT：边框画在原点，客户区挪到边框里面；没给的客户区就在原点（`print_border`）；
    /// - PRF_CLIENT：给了 PRF_ERASEBKGND 的先 WM_ERASEBKGND，再 WM_PRINTCLIENT（标志原样带着）；
    /// - PRF_CHILDREN（要和 PRF_CLIENT 一起）：看得见的子窗口从 Z 序最上面的起（`frame_print_order`）各发 WM_PRINT，
    ///   标志加上 PRF_ERASEBKGND 和 PRF_NONCLIENT。子窗口摆在它离父窗口（连边框）左上角多远的地方，不管给没给 PRF_NONCLIENT
    ///   （`print_border` 的 from_parent），裁到子窗口那么大（clipped）。
    ///
    /// PRF_OWNED 没有动静（`print_owned`）。答 1
    pub(in crate::calls) fn default_print(&self, hwnd: u32, hdc: u64, flags: u64) -> i64 {
        use base_nt::window::*;
        let full = u64::from(hwnd);
        if flags & PRF_CHECKVISIBLE != 0 && !self.visible(full) {
            return 0;
        }
        let Some((window, client)) = self.windows.with(full, |w| (w.window, w.client)) else { return 0 };
        let mut inset = (0, 0);
        if flags & PRF_NONCLIENT != 0 {
            if let Some(dc) = self.find_dc(hdc) {
                self.draw_frame_on(&dc, &self.frame_of(hwnd));
                self.fill_colors(&dc, &self.scroll_pieces(hwnd));
            }
            inset = window.local((client.left, client.top));
        }
        if flags & PRF_CLIENT == 0 {
            return 1;
        }
        self.with_origin(hdc, inset, None, || {
            if flags & PRF_ERASEBKGND != 0 && self.send(hwnd, WM_ERASEBKGND, hdc, 0).is_none() {
                return;
            }
            let _ = self.send(hwnd, WM_PRINTCLIENT, hdc, flags);
        });
        if flags & PRF_CHILDREN == 0 {
            return 1;
        }
        for child in self.windows.family(hwnd) {
            let shown = |w: &Window| (w.style & WS_VISIBLE != 0).then_some(w.window);
            let Some(at) = self.windows.with(u64::from(child), |w| shown(w)) else {
                // 别的进程的照样收到，画布到那边用不了（twenty/embedded.c 的 printed）
                if self.windows.see(child.into(), |w| w.style & WS_VISIBLE != 0) == Some(true) {
                    let _ = self.family_message(child, WM_PRINT, hdc, flags | PRF_ERASEBKGND | PRF_NONCLIENT);
                }
                continue;
            };
            let Some(at) = at else { continue };
            let place = at.seen_from(window.left, window.top);
            self.with_origin(hdc, (place.left, place.top), Some(place), || {
                let _ = self.send(child, WM_PRINT, hdc, flags | PRF_ERASEBKGND | PRF_NONCLIENT);
            });
        }
        1
    }
}

/// 放得下 `room` 宽的字：放不下的截断、末尾加省略号（文档「DrawText」的 DT_END_ELLIPSIS）。答字和多宽
fn fit(text: &[u16], room: i32, measure: impl Fn(&[u16]) -> i32) -> (Vec<u16>, i32) {
    let whole = measure(text);
    if whole <= room {
        return (text.to_vec(), whole);
    }
    for keep in (0..text.len()).rev() {
        let cut: Vec<u16> = text[..keep].iter().copied().chain([u16::from(b'.'); 3]).collect();
        let width = measure(&cut);
        if width <= room {
            return (cut, width);
        }
    }
    (Vec::new(), 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR 0331：两倍图的叉每行挪一个像素，方框和横杠按整倍数加粗。
    #[test]
    fn caption_glyphs_at_two() {
        let mut pieces = Vec::new();
        let r = rect(0, 0, 80, 60);
        glyph(&mut pieces, r, 20, false, 2, 0);
        let strokes: Vec<_> = pieces.iter().step_by(2).map(|p| p.0).collect();
        assert_eq!(strokes.len(), 14);
        assert!(strokes.windows(2).all(|w| w[1].left == w[0].left + 1 && w[1].top == w[0].top + 1));
        pieces.clear();
        glyph(&mut pieces, r, 9, false, 2, 0);
        assert!(pieces.iter().all(|(r, _)| r.width().min(r.height()) == 2));
        pieces.clear();
        glyph(&mut pieces, r, 8, false, 2, 0);
        assert_eq!(pieces, [(rect(30, 34, 50, 38), 0)]);
    }

    #[test]
    fn titles_are_cut_to_the_room() {
        let measure = |t: &[u16]| t.len() as i32 * 6;
        let text: Vec<u16> = "Second.txt".encode_utf16().collect();
        assert_eq!(fit(&text, 60, measure).0, text);
        assert_eq!(String::from_utf16_lossy(&fit(&text, 59, measure).0), "Second...");
        assert_eq!(String::from_utf16_lossy(&fit(&text, 20, measure).0), "...");
        assert!(fit(&text, 10, measure).0.is_empty());
        // 标题栏的渐变：两头就是系统的两个颜色（真 Windows 的 look 题：d1b499 → ead1b9）
        assert_eq!((between(0xd1b499, 0xead1b9, 0, 28), between(0xd1b499, 0xead1b9, 28, 28)), (0xd1b499, 0xead1b9));
    }
}
