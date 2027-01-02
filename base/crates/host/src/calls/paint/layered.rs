// SPDX-License-Identifier: LGPL-2.1-or-later
//! 透明的窗口（文档「SetLayeredWindowAttributes」「GetLayeredWindowAttributes」「UpdateLayeredWindow」，规矩在 [`base_nt::layered`]）：
//! 记在窗口上（[`base_nt::window::Window::layer`]），上屏、截图、点选时照它算。程序整张交来的画面就放在窗口的画面缓冲里，
//! 像素是乘过透明度的，盖住整个窗口（边框、标题栏那里也是它的）。参数的摆法照 Wine 的 ntuser.h（线索）。
//!
//! 子窗口的透明（Windows 8 起有）只做了没有自己底图的那几种（[`base_nt::window::Window::unpainted`]）：GDI 画的看不见，
//! 合成的内容照叠、照乘透明度。没做的：自己画了又要半透明、挖颜色的子窗口（我们一个顶层窗口才有一份画面），照不透明的画，说一次。
//! 不一样的：ULW_COLORKEY 和 ULW_ALPHA 一起给时，当透明的颜色真 Windows 看不见可是点得到（`Window/layered_update_key_alpha`），我们点到底下去。

use super::bitmap::Target;
use super::*;
use base_nt::layered::{over, Layer, Update};
use base_nt::metrics::{less, plus};
use base_nt::window::{WS_EX_LAYERED, WS_EX_TRANSPARENT, WS_VISIBLE};

/// 桌面：不是这个程序的窗口的地方，截图里涂成这样
pub(in crate::calls) const DESKTOP: u32 = 0x3a_6e_a5;
/// 窗口的标题栏、边框底座不画（Mac 自己画），截图里涂成这样
pub(in crate::calls) const FRAME: u32 = 0x80_80_80;
/// 坐标夹在正负这么多里
const FAR: i32 = 0x0800_0000;
/// 画面最多这么多个像素（1 GB）：再大的不去要内存（Mac 的窗口也摆不下）
const MOST_PIXELS: i64 = 1 << 28;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    fn layer_of(&self, hwnd: u32) -> Layer {
        self.windows.with(u64::from(hwnd), |w| w.layer).unwrap_or_default()
    }

    /// `NtUserSetLayeredWindowAttributes(窗口, 颜色, 透明度, 标志)`：成了答 1；错的答 0 和错误码
    pub(in crate::calls) fn set_layered(&self, a: &Arguments) -> Status {
        let Some((hwnd, old)) = self.windows.full(a.get(0)).map(|h| (h, self.layer_of(h))) else {
            self.set_last_error(ERROR_INVALID_WINDOW_HANDLE);
            return Status(0);
        };
        match old.set(a.get(1) as u32, a.get(2) as u8, a.get(3) as u32) {
            Ok(new) => self.relayer(hwnd, new),
            Err(code) => {
                self.set_last_error(code);
                return Status(0);
            }
        }
        Status(1)
    }

    /// `NtUserGetLayeredWindowAttributes(窗口, 颜色 *, 透明度 *, 标志 *)`：指针都可以不给
    pub(in crate::calls) fn get_layered(&self, a: &Arguments) -> Status {
        let answer = self.windows.with(a.get(0), |w| w.layer.attributes()).unwrap_or(Err(ERROR_INVALID_WINDOW_HANDLE));
        match answer {
            Ok(now) => {
                let give = |i: usize, bytes: &[u8]| a.get(i) == 0 || self.memory.write(a.get(i), bytes);
                let done =
                    give(1, &now.key.to_le_bytes()) && give(2, &[now.alpha]) && give(3, &now.flags.to_le_bytes());
                Status(u32::from(done))
            }
            // 还没说过怎么透明的答不成，错误码不动（`Window/layered_untouched`）
            Err(0) => Status(0),
            Err(code) => {
                self.set_last_error(code);
                Status(0)
            }
        }
    }

    /// `NtUserUpdateLayeredWindow(窗口, 目标 DC, 摆到哪 *, 多大 *, 来源 DC, 从来源哪里 *, 颜色, BLENDFUNCTION *, 标志, 变过的地方 *)`：
    /// 挪、改大小、换画面一次做完，窗口什么消息也收不到（`Window/layered_move`、`layered_resize`）；客户区的边照旧。
    /// 来源盖不满的地方是透明的；给了变过的地方的只换那里
    pub(in crate::calls) fn update_layered(&self, a: &Arguments) -> Status {
        let fail = |code| {
            self.set_last_error(code);
            Status(0)
        };
        let Some((hwnd, (old, window, client))) = self
            .windows
            .full(a.get(0))
            .and_then(|h| self.windows.with(u64::from(h), |w| (h, (w.layer, w.window, w.client))))
        else {
            return fail(ERROR_INVALID_WINDOW_HANDLE);
        };
        let units = self.placement_units(hwnd);
        let pair = |i: usize| {
            let mut b = [0u8; 8];
            // 离谱的坐标夹住：后面加减不会溢出，反正都在屏幕外面
            let one = |b: &[u8]| i32::from_le_bytes([b[0], b[1], b[2], b[3]]).clamp(-FAR, FAR);
            (a.get(i) != 0 && self.memory.read(a.get(i), &mut b)).then(|| {
                let (x, y) = (one(&b[..4]), one(&b[4..]));
                if i == 2 && self.physical_desktop() {
                    self.inside_point(hwnd, (x, y))
                } else if i == 3 && self.physical_desktop() {
                    (x, y)
                } else if i == 2 || i == 3 {
                    (units(x), units(y))
                } else {
                    (x, y)
                }
            })
        };
        // 文档「BLENDFUNCTION」：BlendOp、BlendFlags、SourceConstantAlpha、AlphaFormat 各一个字节
        let mut blend = [0u8; 4];
        let blend = (a.get(7) != 0 && self.memory.read(a.get(7), &mut blend)).then_some((blend[2], blend[3]));
        let update = Update {
            flags: a.get(8) as u32,
            now: (window.width(), window.height()),
            size: pair(3),
            source: a.get(4) != 0,
            blend,
            key: a.get(6) as u32,
        };
        let layer = match old.update(&update) {
            Ok(layer) => layer,
            Err(code) => return fail(code),
        };
        let source = match update.source {
            true => match self.find_dc(a.get(4)).and_then(|dc| self.source_pixels_of(&dc)) {
                Some(source) => Some(source),
                None => return fail(ERROR_INVALID_HANDLE),
            },
            false => None,
        };
        let (left, top) = pair(2).unwrap_or((window.left, window.top));
        let (width, height) = update.size.unwrap_or(update.now);
        if i64::from(width) * i64::from(height) > MOST_PIXELS {
            return fail(ERROR_NOT_ENOUGH_MEMORY);
        }
        let (dx, dy) = window.local((left, top));
        let place = Rect::sized(left, top, width, height);
        let (wider, taller) = less((width, height), (window.width(), window.height()));
        self.windows.with(u64::from(hwnd), |w| {
            w.window = place;
            w.client = offset(&client, dx, dy);
            w.client.right = w.client.right.saturating_add(wider).max(w.client.left);
            w.client.bottom = w.client.bottom.saturating_add(taller).max(w.client.top);
        });
        self.shift_branch(hwnd, dx, dy);
        if layer.is_updated() != old.is_updated() {
            self.relayer(hwnd, layer);
        } else {
            self.windows.with(u64::from(hwnd), |w| w.layer = layer);
        }
        if let Some((target, (ox, oy), bounds)) = source {
            let (sx, sy) = pair(5).unwrap_or((0, 0));
            let whole = Rect { left: 0, top: 0, right: width, bottom: height };
            let mut dirty = [0u8; 16];
            let dirty = match a.get(9) != 0 && self.memory.read(a.get(9), &mut dirty) {
                true => intersect(&rect_from(&dirty), &whole),
                false => whole,
            };
            self.take_picture(hwnd, &update, (width, height), dirty, target, plus((ox, oy), (sx, sy)), bounds);
        } else {
            self.resize_picture(hwnd);
        }
        // 「图自己的透明度算不算」换了的，没换图的地方上屏的样子也变了
        if layer.is_flat() != old.is_flat() {
            let mut canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(surface) = canvases.get_mut(&hwnd).and_then(|canvas| canvas.surface.as_mut()) {
                surface.touch(Rect { left: 0, top: 0, right: surface.width, bottom: surface.height });
            }
        }
        if place != window || layer.is_updated() != old.is_updated() || layer.whole_alpha() != old.whole_alpha() {
            self.dress(hwnd);
            self.check_covering();
            self.settle_drawn(None);
        }
        self.present(hwnd);
        if place != window && crate::display::dynamic() {
            self.reconsider_dpi(hwnd);
        }
        Status(1)
    }

    /// 来源里从 (`x`, `y`) 起的画面换进窗口画面的 `dirty`
    #[allow(clippy::too_many_arguments)]
    fn take_picture(
        &self,
        hwnd: u32,
        update: &Update,
        (width, height): (i32, i32),
        dirty: Rect,
        target: Target,
        (x, y): (i32, i32),
        bounds: Rect,
    ) {
        // 来源里真有的那块；别处是透明的
        let from = intersect(&offset(&dirty, x, y), &bounds);
        let there = if is_empty(&from) { from } else { from.seen_from(x, y) };
        let pixels = if is_empty(&from) { Vec::new() } else { self.pixels_in(target, from) };
        let mut canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
        let canvas = canvases.entry(hwnd).or_default();
        canvas.whole = None;
        let surface = canvas.surface.get_or_insert_with(|| Surface::blank(width, height, 0));
        surface.resize_with(width, height, 0);
        for row in dirty.top.max(0)..dirty.bottom {
            let at = (row * width) as usize;
            surface.pixels[at + dirty.left as usize..at + dirty.right as usize].fill(0);
            if row < there.top || row >= there.bottom || is_empty(&there) {
                continue;
            }
            let count = there.width() as usize;
            let line = &pixels[(row - there.top) as usize * count..][..count];
            let into = &mut surface.pixels[at + there.left as usize..at + there.right as usize];
            if update.is_plain_copy() {
                into.copy_from_slice(line);
            } else {
                into.iter_mut().zip(line).for_each(|(d, s)| *d = update.pixel(*s));
            }
        }
        surface.touch(dirty);
    }

    /// 画面是程序交来的窗口改了大小：露出来的是透明的，改小了再改大，原来那块还在（`Window/layered_shrunk`、`layered_back_again`）。
    /// 程序不会再画，换好的这张要由改大小的人交给 Mac（[`Self::present_picture`]）
    pub(in crate::calls) fn resize_picture(&self, hwnd: u32) {
        let Some((true, window)) = self.windows.with(u64::from(hwnd), |w| (w.layer.is_updated(), w.canvas())) else {
            return;
        };
        let mut canvases = self.paint.canvases.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(canvas) = canvases.get_mut(&hwnd) else { return };
        let Some(surface) = canvas.surface.as_mut() else { return };
        let (width, height) = (window.width().max(0), window.height().max(0));
        if (width, height) == (surface.width, surface.height) {
            return;
        }
        *surface = canvas.whole.get_or_insert_with(|| surface.clone()).part(width, height, 0);
    }

    /// 画面是程序交来的窗口，换好的那张交给 Mac；别的窗口什么也不做（它们自己会重画）
    pub(in crate::calls) fn present_picture(&self, hwnd: u32) {
        if self.layer_of(hwnd).is_updated() {
            self.present(hwnd);
        }
    }

    /// 窗口透明的样子换成 `new`：记下，Mac 那一半跟着换；从程序自己交画面换过来、换过去的画面从头来；
    /// 窗口上画的从看不见变成看得见的，整个重画（真 Windows 的 `Window/layered_switch_seen`：WM_PAINT 里带边框、背景）
    fn relayer(&self, hwnd: u32, new: Layer) {
        let Some((old, visible, child, client, unpainted)) = self.windows.with(u64::from(hwnd), |w| {
            let old = std::mem::replace(&mut w.layer, new);
            (old, w.style & WS_VISIBLE != 0, w.parent != 0, w.client, w.unpainted())
        }) else {
            return;
        };
        if old == new {
            return;
        }
        if child && !unpainted && (new.whole_alpha() != 255 || new.has_clear_pixels()) {
            self.not_done("NtUserSetLayeredWindowAttributes", 0, Some("自己画的子窗口的透明（照不透明的画）"));
        }
        if old.is_updated() != new.is_updated() {
            self.forget_canvas(hwnd);
        }
        if new.draws() && !old.draws() && visible {
            let whole = Rect { left: 0, top: 0, right: client.width(), bottom: client.height() };
            self.windows.with(u64::from(hwnd), |w| {
                w.update.invalidate(whole, true);
                w.update.owe_whole_frame();
            });
            self.sync_paint(hwnd);
            self.invalidate_children(hwnd);
        }
        if child {
            self.settle_drawn(None);
            return;
        }
        self.dress(hwnd);
        self.present_all(hwnd);
    }

    /// 样式里的 WS_EX_LAYERED、WS_EX_TRANSPARENT 从 `old` 变成 `new` 了
    pub(in crate::calls) fn layer_restyled(&self, hwnd: u32, old: u32, new: u32) {
        if (old ^ new) & WS_EX_LAYERED != 0 {
            let visible = self.windows.with(u64::from(hwnd), |w| w.style & WS_VISIBLE != 0).unwrap_or(false);
            self.relayer(hwnd, self.layer_of(hwnd).restyled(new & WS_EX_LAYERED != 0, visible));
        } else if (old ^ new) & WS_EX_TRANSPARENT != 0 && new & WS_EX_LAYERED != 0 {
            self.dress(hwnd);
        }
    }

    /// 哪里是玻璃（文档「DwmExtendFrameIntoClientArea」「DwmEnableBlurBehindWindow」，规矩在 [`base_nt::layered::Glass`]）：借来的 dwmapi
    /// 经 base/wine-patches/0012 问的。`what` 是 MARGINS 的地址，或者要不要模糊背后。子窗口、不在的窗口答 0
    /// （`Glass/child_set`、`gone`），dwmapi 答 E_INVALIDARG
    pub(in crate::calls) fn set_glass(&self, hwnd: u64, code: u32, what: u64) -> Status {
        let Some((true, old)) = self.windows.with(hwnd, |w| (w.parent == 0, w.glass)) else { return Status(0) };
        let hwnd = hwnd as u32;
        let new = if code == crate::wine::CALL_HWND_PARAM_SET_GLASS_BLUR {
            old.blurred(what != 0)
        } else {
            let mut edges = [0u8; 16];
            if !self.memory.read(what, &mut edges) {
                return Status(0);
            }
            old.extended(std::array::from_fn(|i| i32::from_le_bytes(std::array::from_fn(|b| edges[i * 4 + b]))))
        };
        if new != old {
            self.windows.with(u64::from(hwnd), |w| w.glass = new);
            self.dress(hwnd);
            self.present_all(hwnd);
        }
        Status(1)
    }

    /// Mac 的窗口该怎么透明；平常的窗口答 None
    pub(in crate::calls) fn clear_of(&self, hwnd: u32) -> Option<crate::cocoa::Clear> {
        let (look, ex_style) = self.windows.with(u64::from(hwnd), |w| (w.look(), w.ex_style))?;
        let layer = look.layer;
        (!look.is_plain()).then(|| crate::cocoa::Clear {
            pixels: look.has_clear_pixels(),
            alpha: f64::from(look.whole_alpha()) / 255.0,
            // WS_EX_TRANSPARENT 只有分层的窗口才点不到（`Glass/click_through`）
            // 还没说怎么透明的，有合成内容的地方点得到；别处是透明的像素，AppKit 自己让过去
            passes: look.is_cloaked()
                || !layer.is_plain() && (ex_style & WS_EX_TRANSPARENT != 0 || layer.content_alpha() == 0),
            solid: look.solid(),
            content: look.sees_through(),
        })
    }

    /// Mac 那一半照窗口透明的样子摆：整扇的透明度、像素带不带透明度、点不点得到、边框（画面是程序交来的没有 Mac 的边框）、位置
    pub(in crate::calls) fn dress(&self, hwnd: u32) {
        if crate::cocoa::headless() {
            let clear = self.windows.with(u64::from(hwnd), |w| w.look().sees_through()).unwrap_or(false);
            crate::cocoa::offscreen::tell_clear(hwnd, clear);
        }
        let Some(mac) = self.cocoa.lock().unwrap_or_else(PoisonError::into_inner).get(&hwnd).cloned() else { return };
        if let Some(mask) = self.windows.with(u64::from(hwnd), |w| crate::calls::mac_style(w)) {
            mac.restyle(mask);
        }
        mac.set_clear(self.clear_of(hwnd).unwrap_or_default());
        if let Some((area, client)) = self.mac_area(hwnd) {
            mac.place(area.left, area.top, area.width(), area.height(), client);
        }
    }

    /// 微软「BitBlt」「GetPixel」：每显示器感知的桌面 DC 用各屏实际像素。
    /// 先在屏幕接缝切开，再交给原来的合成器，系统感知的画面在这里随目标屏重采样。
    pub(in crate::calls) fn desktop_pixels(&self, area: Rect) -> Vec<u32> {
        let map = crate::display::layout();
        let width = area.width().max(0) as usize;
        let mut out = vec![DESKTOP; width * area.height().max(0) as usize];
        for (n, m) in map.physical.iter().enumerate() {
            let part = intersect(&area, &m.area);
            if is_empty(&part) {
                continue;
            }
            let scale = map.scales[n];
            let pixels = self.screen_pixels(map.inside(part, n, scale), scale);
            for (y, line) in (part.top..).zip(pixels.chunks_exact(part.width() as usize)) {
                let at = (y - area.top) as usize * width + (part.left - area.left) as usize;
                out[at..at + line.len()].copy_from_slice(line);
            }
        }
        out
    }

    /// 屏幕上那一点在哪个窗口上（WindowFromPoint、鼠标消息）：透明的窗口在那一点上点不到的（[`Layer::takes`]，带
    /// WS_EX_TRANSPARENT 的全点不到），往底下找
    pub(in crate::calls) fn window_under(&self, x: i32, y: i32) -> Option<u32> {
        self.window_under_but(x, y, &[])
    }

    /// 同 [`Self::window_under`]，`skip` 这几个不算（它们答了「透过去」，[`Calls::pass_through`]）
    pub(in crate::calls) fn window_under_but(&self, x: i32, y: i32, skip: &[u32]) -> Option<u32> {
        self.under_with_guests(x, y, skip).map(|(h, _)| h)
    }

    pub(in crate::calls) fn under_with_guests(&self, x: i32, y: i32, skip: &[u32]) -> Option<(u32, bool)> {
        let mut clear = skip.to_vec();
        loop {
            let found = self.windows.window_under_at(x, y, crate::display::input_scale(), &clear)?;
            let (top, guests) = self.windows.top_and_guests(found)?;
            // 没有底图的没有颜色可挖（barewin.cpp 的 popup both key）；还没说怎么透明的点得到
            let (layer, ex_style, unpainted) =
                self.windows.with(u64::from(top), |w| (w.layer, w.ex_style, w.unpainted()))?;
            if layer.is_plain() || unpainted && layer.content_alpha() != 0 && ex_style & WS_EX_TRANSPARENT == 0 {
                return Some((found, guests));
            }
            let area = self.canvas_area(top)?;
            let (x, y) = self.window_point(top, (x, y));
            let mut pixel = None;
            self.with_canvas(top, |s| {
                let (x, y) = area.local((x, y));
                if x >= 0 && y >= 0 && x < s.width && y < s.height {
                    pixel = s.pixels.get((y * s.width + x) as usize).copied();
                }
            });
            if ex_style & WS_EX_TRANSPARENT == 0 && layer.takes(pixel) {
                return Some((found, guests));
            }
            clear.push(top);
        }
    }

    /// 屏幕上 `area` 那块看着是什么（0x00RRGGBB，一行行从上往下）：看得见的顶层窗口从下往上叠，几个程序的一起（文档「BitBlt」：
    /// 屏幕的 DC 抄到的是用户看得见的；tools/nt-answers/two/capture.c），透明的照混出来的。没有窗口的地方是桌面的底色 [`DESKTOP`]：
    /// Mac 的桌面、别的 Mac 程序底座看不到；标题栏、边框是 Mac 画的，涂成 [`FRAME`]。那个程序没答的（停住了、刚没了）当它不在
    pub(in crate::calls) fn screen_pixels(&self, area: Rect, to: i32) -> Vec<u32> {
        let width = area.width().max(0) as usize;
        let mut out = vec![0xff00_0000 | DESKTOP; width * area.height().max(0) as usize];
        for top in self.windows.everywhere_on(self.desktop_id()).into_iter().rev() {
            if let Some((from, window)) = self.windows.with(top.into(), |w| (w.scale(), w.window)) {
                if from == to {
                    self.lay(top, area, &mut out);
                } else {
                    // 「BitBlt」：本进程各个顶层窗口也可能有不同的画面分辨率。
                    let part = intersect(&window.in_scale(from, to), &area);
                    if !is_empty(&part) {
                        let source = source_area(part, from, to);
                        let mut pixels = vec![0; source.width() as usize * source.height() as usize];
                        self.lay(top, source, &mut pixels);
                        paste_scaled(&mut out, area, part, &pixels, source, from, to);
                    }
                }
                continue;
            }
            let there = self.windows.raw_card(top.into()).filter(|card| card.style & base_nt::window::WS_VISIBLE != 0);
            let Some(card) = there else { continue };
            let from = card.scale.clamp(1, 2);
            let part = intersect(&card.viewed(to).window, &area);
            if is_empty(&part) {
                continue;
            }
            let (Some(process), Some(elsewhere)) = (self.home_of(top), self.elsewhere.get()) else {
                continue;
            };
            let mut theirs = Vec::new();
            let source = source_area(part, from, to);
            if elsewhere.read_layer(process, top, source, &mut theirs).is_err() {
                continue;
            }
            // farswap 的窗口在另一进程，已呈现的交换链在本进程。先按客户区裁好，再换比例。
            if (source.width() as usize).checked_mul(source.height() as usize) != Some(theirs.len()) {
                continue;
            }
            self.lay_metal(top, source, &mut theirs);
            if from != to {
                paste_scaled(&mut out, area, part, &theirs, source, from, to);
                continue;
            }
            let wide = part.width() as usize;
            for (y, line) in (part.top..).zip(theirs.chunks_exact(wide)) {
                let at = (y - area.top) as usize * width + (part.left - area.left) as usize;
                out[at..at + wide].iter_mut().zip(line).for_each(|(under, pixel)| match pixel >> 24 {
                    0 => {}
                    255 => *under = *pixel,
                    _ => *under = lay_over(*pixel, *under),
                });
            }
        }
        out.iter_mut().for_each(|pixel| *pixel &= 0x00ff_ffff);
        out
    }

    /// 别的程序要抄屏幕：顶层窗口 `top` 在 `area` 里的样子，单独一层（乘过透明度的 0xAARRGGBB，没有它的地方是 0）
    #[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
    pub(crate) fn give_layer(&self, top: u32, area: Rect, out: &mut [u32]) {
        out.fill(0);
        self.lay(top, area, out);
    }

    /// 把这个程序的顶层窗口 `top` 叠到 `out`（`area` 那块，0xAARRGGBB）上；看不见的不动它
    fn lay(&self, top: u32, area: Rect, out: &mut [u32]) {
        if !self.visible(u64::from(top)) {
            return;
        }
        // 半透明的窗口上有合成的内容：先叠好再整个乘（barewin.cpp 的 popup layered 128）
        let alpha = self.windows.with(u64::from(top), |w| w.look().whole_alpha()).unwrap_or(255);
        if alpha != 255 && crate::cocoa::offscreen::has_picture() {
            let mut group = vec![0; out.len()];
            self.lay_one(top, area, &mut group, true);
            for (to, pixel) in out.iter_mut().zip(group) {
                if pixel != 0 {
                    *to = lay_over(base_nt::layered::scaled(pixel, alpha), *to);
                }
            }
        } else {
            self.lay_one(top, area, out, false);
        }
    }

    /// 同上，`whole` 的不乘整扇的透明度
    fn lay_one(&self, top: u32, area: Rect, out: &mut [u32], whole: bool) {
        let width = area.width().max(0) as usize;
        let (Some(canvas), Some((window, look))) =
            (self.canvas_area(top), self.windows.with(u64::from(top), |w| (w.window, w.look())))
        else {
            return;
        };
        let shade =
            |pixel, at, size| if whole { look.before_fading(pixel, at, size) } else { look.shown(pixel, at, size) };
        // 平常的（不透明的）窗口一行行抄：录屏的一秒抄几十回整个屏幕，一点点叠一次要几十毫秒
        let plain = look.is_plain();
        if plain {
            let sides = [
                Rect { bottom: canvas.top, ..window },
                Rect { top: canvas.bottom, ..window },
                Rect { top: canvas.top, bottom: canvas.bottom, right: canvas.left, ..window },
                Rect { top: canvas.top, bottom: canvas.bottom, left: canvas.right, ..window },
            ];
            for side in sides {
                rows(out, area, side, |line, _, _| line.fill(FRAME | 0xff00_0000));
            }
            self.with_canvas(top, |surface| {
                let whole = Rect { left: 0, top: 0, right: surface.width, bottom: surface.height };
                let part = intersect(&canvas, &base_nt::paint::offset(&whole, canvas.left, canvas.top));
                rows(out, area, part, |line, x, y| {
                    let (x, y) = canvas.local((x, y));
                    let at = (y * surface.width + x) as usize;
                    let from = surface.pixels.get(at..).unwrap_or_default();
                    line.iter_mut().zip(from).for_each(|(to, pixel)| *to = pixel | 0xff00_0000);
                });
            });
        }
        let mut put = |rect: Rect, color: &dyn Fn(i32, i32) -> Option<u32>| {
            let seen = intersect(&rect, &area);
            for y in seen.top..seen.bottom {
                for x in seen.left..seen.right {
                    let (inner_x, inner_y) = rect.local((x, y));
                    if let Some(color) = color(inner_x, inner_y) {
                        let at = &mut out[(y - area.top) as usize * width + (x - area.left) as usize];
                        *at = if look.is_plain() { color | 0xff00_0000 } else { lay_over(color, *at) };
                    }
                }
            }
        };
        // 边框和画面不重叠：半透明的叠两遍就不对了
        let size = (canvas.width(), canvas.height());
        if !plain && !look.layer.is_updated() {
            put(window, &|x, y| {
                let (x, y) = plus((x, y), (window.left, window.top));
                let inside = x >= canvas.left && x < canvas.right && y >= canvas.top && y < canvas.bottom;
                // 边框不在画面里，不归玻璃管：只乘整扇的透明度
                (!inside).then(|| shade(FRAME | 0xff00_0000, (-1, -1), (0, 0)))
            });
        }
        if !plain {
            let mut painted = false;
            self.with_canvas(top, |surface| {
                painted = true;
                put(canvas, &|x, y| {
                    let pixel = surface.pixels.get((y * surface.width + x) as usize).filter(|_| x < surface.width)?;
                    Some(shade(*pixel, (x, y), size))
                });
            });
            // 一笔没画过的玻璃：有边框的看得见系统画的底（twenty/glasspaint.c 的 blt-framed-sheet），别的什么也没有
            if !painted && look.sees_through() {
                put(canvas, &|x, y| Some(shade(0, (x, y), size)));
            }
        }
        self.lay_metal(top, area, out);
    }

    /// dcomp 的 scene、wincomp 的 sprite：屏幕和 PrintWindow 都读得到最后一帧。
    /// CreateTargetForHwnd 的 topmost 指相对子窗口的位置，先叠下层，再按相反次序叠上层。
    pub(super) fn lay_metal(&self, top: u32, area: Rect, out: &mut [u32]) {
        use crate::cocoa::offscreen;
        if is_empty(&area) || !offscreen::has_picture() {
            return;
        }
        let mut draw = |hwnd, above| {
            let Some((client, seen)) = self.layer_part(hwnd, above == Some(true)) else { return };
            if !seen.rects().iter().any(|r| !is_empty(&intersect(r, &area))) {
                return;
            }
            let Some((wide, high, mut pixels)) = offscreen::picture_of(hwnd, above) else { return };
            let alpha = self.content_alpha(hwnd, top);
            if alpha != 255 {
                pixels.iter_mut().for_each(|p| *p = base_nt::layered::scaled(*p, alpha));
            }
            let (w, h) = (client.width().max(1) as usize, client.height().max(1) as usize);
            for piece in seen.rects() {
                rows(out, area, *piece, |line, x, y| {
                    let row = (y - client.top) as usize * high / h * wide;
                    let left = (x - client.left) as usize;
                    for (i, to) in line.iter_mut().enumerate() {
                        if let Some(&pixel) = pixels.get(row + (left + i) * wide / w) {
                            *to = lay_over(pixel, *to);
                        }
                    }
                });
            }
        };
        let include_swap = crate::cocoa::headless() || !self.windows.has_block(top.into());
        for (hwnd, first) in self.windows.painted_order(top) {
            if !first {
                draw(hwnd, Some(true));
                continue;
            }
            if include_swap {
                draw(hwnd, None);
            }
            draw(hwnd, Some(false));
        }
    }
}

/// 文档「BitBlt」「DPI virtualization」：先向画面主人要够用的源像素。只截半个点也要取到它。
fn source_area(part: Rect, from: i32, to: i32) -> Rect {
    if from >= to {
        return part.in_scale(to, from);
    }
    let end = |v: i32| v.div_euclid(2) + v.rem_euclid(2);
    Rect {
        left: part.left.div_euclid(2),
        top: part.top.div_euclid(2),
        right: end(part.right),
        bottom: end(part.bottom),
    }
}

/// ADR 0331：只在两边倍数不同时逐点取样。以桌面原点对齐，分块截和整张截的结果一样。
fn paste_scaled(out: &mut [u32], area: Rect, part: Rect, pixels: &[u32], source: Rect, from: i32, to: i32) {
    let pick = |v: i32, start: i32| {
        let p = if from == 2 { v.saturating_mul(2) } else { v.div_euclid(to) };
        p.saturating_sub(start) as usize
    };
    rows(out, area, part, |line, x, y| {
        let offset = pick(y, source.top) * source.width() as usize;
        for (under, at) in line.iter_mut().zip(x..) {
            if let Some(&pixel) = pixels.get(offset + pick(at, source.left)) {
                *under = lay_over(pixel, *under);
            }
        }
    });
}

/// `area` 那块像素 `out` 里，`part` 盖着的每一行：交给 `f` 这一行、它的头一点在屏幕上的 x、y
pub(in crate::calls) fn rows(out: &mut [u32], area: Rect, part: Rect, mut f: impl FnMut(&mut [u32], i32, i32)) {
    let part = intersect(&part, &area);
    if is_empty(&part) {
        return;
    }
    let (width, wide) = (area.width() as usize, part.width() as usize);
    let lines = out.chunks_exact_mut(width).skip((part.top - area.top) as usize).zip(part.top..part.bottom);
    let from = (part.left - area.left) as usize;
    lines.for_each(|(line, y)| f(&mut line[from..from + wide], part.left, y));
}

/// 同 [`over`]，`back` 也带着透明度（乘过的）：全透明的上面放什么就是什么，不透明的放完还是不透明
pub(in crate::calls) fn lay_over(pixel: u32, back: u32) -> u32 {
    let (above, under) = (pixel >> 24, back >> 24);
    let alpha = above + (under * (255 - above) + 127) / 255;
    alpha << 24 | over(pixel, back & 0x00ff_ffff)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// dcomp 的半透明层盖住子窗口时只乘一次透明度，全透明处露出下面的原色。
    #[test]
    fn composition_order() {
        let lower = lay_over(0x80800000, 0xff0000ff);
        assert_eq!(lower, 0xff80007f);
        let child = lay_over(0xff00ff00, lower);
        assert_eq!(lay_over(0, child), 0xff00ff00);
        assert_eq!(lay_over(0x80800000, child), 0xff807f00);
    }

    #[test]
    fn mixed_scale_capture_uses_screen_origin() {
        let area = Rect { left: -1, top: 1, right: 3, bottom: 2 };
        let source = source_area(area, 1, 2);
        assert_eq!(source, Rect { left: -1, top: 0, right: 2, bottom: 1 });
        let mut out = [0; 4];
        let [a, b, c] = [0xff010101, 0xff030303, 0xff050505];
        paste_scaled(&mut out, area, area, &[a, b, c], source, 1, 2);
        assert_eq!(out, [a, b, b, c]);
        let mut reduced = [0; 3];
        paste_scaled(
            &mut reduced,
            source,
            source,
            &[a, a, b, b, c, c, a, a, b, b, c, c],
            source_area(source, 2, 1),
            2,
            1,
        );
        assert_eq!(reduced, [a, b, c]);
    }

    /// 每一行交出去的正好是那几点，头一点在屏幕上的位置说得对；盖不着的不碰，出了界的不管
    #[test]
    fn rows_land_where_they_say() {
        let area = Rect { left: 10, top: 20, right: 16, bottom: 24 };
        let inside = |part: &Rect, x, y| part.left <= x && x < part.right && part.top <= y && y < part.bottom;
        for part in [
            Rect { left: 12, top: 21, right: 15, bottom: 23 },
            Rect { left: 0, top: 0, right: 100, bottom: 100 },
            Rect { left: 5, top: 22, right: 11, bottom: 30 },
            Rect { left: 15, top: 10, right: 40, bottom: 21 },
            Rect { left: 16, top: 20, right: 20, bottom: 24 },
            Rect { left: 12, top: 23, right: 12, bottom: 24 },
        ] {
            let mut out = vec![0; 24];
            rows(&mut out, area, part, |line, x, y| {
                line.iter_mut().zip(x..).for_each(|(pixel, x)| *pixel = (y * 1000 + x) as u32);
            });
            for (i, pixel) in out.iter().enumerate() {
                let (x, y) = (10 + i as i32 % 6, 20 + i as i32 / 6);
                assert_eq!(*pixel, if inside(&part, x, y) { (y * 1000 + x) as u32 } else { 0 }, "{part:?} ({x}, {y})");
            }
        }
    }
}
