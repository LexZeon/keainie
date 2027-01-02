// SPDX-License-Identifier: LGPL-2.1-or-later
//! 透明的窗口（文档「Window Features」的 Layered Windows、「SetLayeredWindowAttributes」「UpdateLayeredWindow」「BLENDFUNCTION」）：
//! 带 WS_EX_LAYERED 的窗口，一种照平常那样画、上屏时整扇乘一个透明度、一种颜色当透明（SetLayeredWindowAttributes），
//! 一种整张画面由程序交来、每个像素自己带透明度（UpdateLayeredWindow）。
//! 答什么、混出来是什么颜色、点在透明的地方算谁的，都照真 Windows 2025 的 `Window/layered_*`（`tools/nt-answers/w_layered.h`）。

/// SetLayeredWindowAttributes 的标志
pub const LWA_COLORKEY: u32 = 1;
pub const LWA_ALPHA: u32 = 2;
/// UpdateLayeredWindow 的标志
pub const ULW_COLORKEY: u32 = 1;
pub const ULW_ALPHA: u32 = 2;
pub const ULW_OPAQUE: u32 = 4;
pub const ULW_EX_NORESIZE: u32 = 8;
/// 文档「BLENDFUNCTION」的 AlphaFormat：来源每个像素带着透明度
const AC_SRC_ALPHA: u8 = 1;

const ERROR_GEN_FAILURE: u32 = 31;
const ERROR_INVALID_PARAMETER: u32 = 87;

/// SetLayeredWindowAttributes 记下的（GetLayeredWindowAttributes 原样答）：当透明的颜色（COLORREF）、透明度、哪样有效
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attributes {
    pub key: u32,
    pub alpha: u8,
    pub flags: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    /// 没有 WS_EX_LAYERED
    #[default]
    Plain,
    /// 有，可是还没说怎么透明：看不见，点得到
    Untouched,
    /// 整扇一个透明度。`given`：是程序说的（那以后 UpdateLayeredWindow 不行，要拿掉样式再加上）
    Attributes(Attributes, bool),
    /// 画面是程序交来的；`solid`：不带 ULW_ALPHA、ULW_COLORKEY 的，透明的地方也点得到
    /// 图原样存着，整扇的透明度 `alpha` 和图自己带的透明度算不算（`flat`：不算，每个像素都不透明）是窗口的两格，上屏时才乘：
    /// 程序以后不带图、只换这两格，淡入淡出就是这样做的（tools/nt-answers/twenty/layerfade.c）
    Updated { solid: bool, alpha: u8, flat: bool },
}

/// 一扇窗口透明的样子
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layer {
    mode: Mode,
    /// 以前说过怎么透明：样式拿掉再加上时答的不一样
    before: bool,
}

/// 乘 `by` / 255，四舍五入
fn scale(value: u32, by: u32) -> u32 {
    (value * by + 127) / 255
}

/// 像素（0xAARRGGBB）的四格各自乘 `by` / 255
pub fn scaled(pixel: u32, by: u8) -> u32 {
    (0..4).fold(0, |all, i| all | scale(pixel >> (i * 8) & 0xff, u32::from(by)) << (i * 8))
}

/// 颜色已经乘过透明度的像素（0xAARRGGBB）放到 `back`（0x00RRGGBB）上面：back 乘剩下的加上去，加过了 255 的是 255
/// （真 Windows 的 `layered_ramp`、`layered_faint_*`；`layered_from_24_alpha`：没有透明度的来源颜色照样加上去）
pub fn over(pixel: u32, back: u32) -> u32 {
    let left = 255 - (pixel >> 24);
    (0..3).fold(0, |all, i| {
        let at = i * 8;
        all | ((pixel >> at & 0xff) + scale(back >> at & 0xff, left)).min(255) << at
    })
}

impl Layer {
    /// 建窗口时就带 WS_EX_LAYERED 的
    pub fn created(layered: bool) -> Layer {
        Layer { mode: if layered { Mode::Untouched } else { Mode::Plain }, before: false }
    }

    /// 样式里加上、拿掉了 WS_EX_LAYERED。看不见时加的和建时就带的一样；看得见时加的照样看得见，
    /// GetLayeredWindowAttributes 头一回答全是 0，以前说过怎么透明的答不透明（`layered_added_shown`、`layered_again`、`layered_added_hidden`）
    pub fn restyled(self, layered: bool, visible: bool) -> Layer {
        let mode = match (self.mode, layered) {
            (_, false) => Mode::Plain,
            (Mode::Plain, true) if !visible => Mode::Untouched,
            (Mode::Plain, true) if self.before => {
                Mode::Attributes(Attributes { key: 0, alpha: 255, flags: LWA_ALPHA }, false)
            }
            (Mode::Plain, true) => Mode::Attributes(Attributes::default(), false),
            (mode, true) => mode,
        };
        Layer { mode, before: self.before }
    }

    /// 是不是平常的窗口（没有 WS_EX_LAYERED）
    pub fn is_plain(&self) -> bool {
        self.mode == Mode::Plain
    }

    /// 画面是不是程序整张交来的（UpdateLayeredWindow）
    pub fn is_updated(&self) -> bool {
        matches!(self.mode, Mode::Updated { .. })
    }

    /// 窗口上画的看不看得见：没说过怎么透明的、画面是程序交来的，窗口的 DC 一点也画不上，也不擦背景、不画边框
    /// （`layered_untouched_seen`、`layered_update_dc`、`layered_update_begin`）
    pub fn draws(&self) -> bool {
        matches!(self.mode, Mode::Plain | Mode::Attributes(..))
    }

    /// SetLayeredWindowAttributes：只记 `flags` 说的那几样，别的照旧。错的答错误码
    pub fn set(self, key: u32, alpha: u8, flags: u32) -> Result<Layer, u32> {
        if self.is_plain() || flags & !(LWA_COLORKEY | LWA_ALPHA) != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let mut now = match self.mode {
            Mode::Attributes(now, _) => now,
            _ => Attributes::default(),
        };
        if flags & LWA_COLORKEY != 0 {
            now.key = key;
        }
        if flags & LWA_ALPHA != 0 {
            now.alpha = alpha;
        }
        now.flags = flags;
        Ok(Layer { mode: Mode::Attributes(now, true), before: true })
    }

    /// GetLayeredWindowAttributes：没有样式的错误 87，还没说过的、画面是交来的答不成、错误 0
    pub fn attributes(&self) -> Result<Attributes, u32> {
        match self.mode {
            Mode::Plain => Err(ERROR_INVALID_PARAMETER),
            Mode::Attributes(now, _) => Ok(now),
            Mode::Untouched | Mode::Updated { .. } => Err(0),
        }
    }

    /// UpdateLayeredWindow 行不行；行的答以后的样子
    pub fn update(self, update: &Update) -> Result<Layer, u32> {
        let flags = update.flags;
        if flags & !(ULW_COLORKEY | ULW_ALPHA | ULW_OPAQUE | ULW_EX_NORESIZE) != 0
            || matches!(self.mode, Mode::Plain | Mode::Attributes(_, true))
        {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let resized = update.size.is_some_and(|size| size != update.now);
        if update.size.is_some_and(|(w, h)| w <= 0 || h <= 0 || !update.source)
            || (update.source && flags & ULW_ALPHA != 0 && update.blend.is_none())
            || (flags & ULW_EX_NORESIZE != 0 && resized)
        {
            return Err(ERROR_GEN_FAILURE);
        }
        let (alpha, format) = update.blend.unwrap_or((255, AC_SRC_ALPHA));
        if !update.source {
            // 不带图的（fade.c 的 steps、format、flags）：标志是 0 的一样不换；带 ULW_ALPHA 的照 BLENDFUNCTION，没给的错；别的标志回到不透明
            let Mode::Updated { solid, flat, .. } = self.mode else { return Ok(self) };
            let mode = match flags & (ULW_ALPHA | ULW_COLORKEY | ULW_OPAQUE) {
                0 => self.mode,
                kind if kind & ULW_ALPHA == 0 => Mode::Updated { solid, alpha: 255, flat },
                _ if update.blend.is_none() => return Err(ERROR_GEN_FAILURE),
                _ => Mode::Updated { solid, alpha, flat: format != AC_SRC_ALPHA },
            };
            return Ok(Layer { mode, ..self });
        }
        let solid = flags & (ULW_ALPHA | ULW_COLORKEY) == 0;
        let alpha = if flags & ULW_ALPHA != 0 { alpha } else { 255 };
        // 有当透明的颜色的，交图时就换好了（[`Update::pixel`]）
        let flat = flags & (ULW_ALPHA | ULW_COLORKEY) == ULW_ALPHA && format != AC_SRC_ALPHA;
        Ok(Layer { mode: Mode::Updated { solid, alpha, flat }, before: true })
    }

    #[cfg(test)]
    fn shown(&self, pixel: u32) -> u32 {
        Look { layer: *self, ..Look::default() }.shown(pixel, (0, 0), (1, 1))
    }

    /// 画面的像素上屏时要不要带透明度（整扇一个透明度的不用，[`Layer::whole_alpha`]）
    pub fn has_clear_pixels(&self) -> bool {
        match self.mode {
            Mode::Plain | Mode::Untouched => false,
            Mode::Updated { .. } => true,
            Mode::Attributes(now, _) => now.flags & LWA_COLORKEY != 0,
        }
    }

    /// 程序整张交来的图，自己带的透明度不算数
    pub fn is_flat(&self) -> bool {
        matches!(self.mode, Mode::Updated { flat: true, .. })
    }

    /// 整扇乘的透明度；还没说怎么透明的看不见，是 0
    pub fn whole_alpha(&self) -> u8 {
        match self.mode {
            Mode::Untouched => 0,
            Mode::Attributes(now, _) if now.flags & LWA_ALPHA != 0 => now.alpha,
            Mode::Updated { alpha, .. } => alpha,
            _ => 255,
        }
    }

    /// 合成、交换链的内容整扇乘的透明度：还没说怎么透明的，自己画的看不见，它们照样看得见（barewin.cpp 的 layered none）
    pub fn content_alpha(&self) -> u8 {
        if self.mode == Mode::Untouched {
            255
        } else {
            self.whole_alpha()
        }
    }

    /// 带透明度上屏的像素（整扇的透明度不算在里面，Mac 的窗口自己乘）：当透明的颜色是 0，别的不透明；程序交来的原样
    pub fn cut(&self, pixel: u32) -> u32 {
        match self.mode {
            Mode::Updated { flat: false, .. } => pixel,
            Mode::Attributes(now, _) if now.flags & LWA_COLORKEY != 0 && same_color(pixel, now.key) => 0,
            _ => pixel | 0xff00_0000,
        }
    }

    /// 点在画面里这个像素上（还没有画面的是 None）算不算点在这扇窗口上。带 WS_EX_TRANSPARENT 的怎么点都不算，由叫的人看
    pub fn takes(&self, pixel: Option<u32>) -> bool {
        match self.mode {
            Mode::Plain | Mode::Untouched | Mode::Updated { solid: true, .. } => true,
            Mode::Updated { alpha, .. } => pixel.is_some_and(|p| scaled(self.cut(p), alpha) >> 24 != 0),
            Mode::Attributes(now, _) => {
                (now.flags & LWA_ALPHA == 0 || now.alpha != 0)
                    && (now.flags & LWA_COLORKEY == 0 || !pixel.is_some_and(|p| same_color(p, now.key)))
            }
        }
    }
}

/// 玻璃（文档「DwmExtendFrameIntoClientArea」「DwmEnableBlurBehindWindow」）：平常的窗口，这几条边里头的像素上屏时照自己的透明度混，
/// 别处不透明。答什么照真 Windows 2025 的 `Glass/*`（`tools/nt-answers/glass.c`）
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Glass {
    /// 从客户区的左、右、上、下各往里多少（文档「MARGINS」的次序）
    edges: [i32; 4],
    /// 整扇都是：有一条边是负的（`popup_one_minus`、`popup_minus_two`）
    sheet: bool,
    /// 要模糊背后的：整扇都照像素的透明度，区域只管哪里模糊（`blur_region_below`）。模糊本身没做，看得见背后、是清楚的
    blur: bool,
    /// 没有自己的画面（文档「Extended Window Styles」的 WS_EX_NOREDIRECTIONBITMAP）：只看得见交换链和合成的内容，
    /// 别处是背后的窗口（tools/nt-answers/comprt 的 window 段）
    bare: bool,
}

impl Glass {
    pub fn bared(self, bare: bool) -> Glass {
        Glass { bare, ..self }
    }

    /// DwmExtendFrameIntoClientArea：一次全换掉
    pub fn extended(self, edges: [i32; 4]) -> Glass {
        Glass { edges: edges.map(|e| e.max(0)), sheet: edges.iter().any(|e| *e < 0), ..self }
    }

    /// DwmEnableBlurBehindWindow 的 fEnable
    pub fn blurred(self, on: bool) -> Glass {
        Glass { blur: on, ..self }
    }

    fn is_none(&self) -> bool {
        !self.sheet && !self.blur && !self.bare && self.edges == [0; 4]
    }

    /// `width`×`height` 的画面里 (`x`, `y`) 是不是玻璃
    fn covers(&self, (x, y): (i32, i32), (width, height): (i32, i32)) -> bool {
        let [left, right, top, bottom] = self.edges;
        self.sheet
            || self.blur
            || x < left
            || y < top
            || x >= width.saturating_sub(right)
            || y >= height.saturating_sub(bottom)
    }
}

/// 有边框、标题栏的窗口（WS_THICKFRAME，或者 WS_CAPTION 两位都有）的玻璃后面是系统画的框，不是底下的窗口
/// （`Glass/framed_*`、`thick_*`、`caption_*` 是白的；`border_*`、`dialog_*` 看得见底下）
const FRAME: u32 = 0xff_ffff;

/// 一扇窗口上屏时每个像素看着是什么：分层的样子、玻璃、形状合起来
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub layer: Layer,
    pub glass: Glass,
    /// 窗口的形状（[`crate::window::Window::shape`]，有形状的画面盖住整个窗口，坐标是一样的）：外面什么也没有
    pub shape: Option<std::sync::Arc<crate::region::Region>>,
    /// 有边框的（[`Look::of`]）
    framed: bool,
    /// 有标题栏的
    titled: bool,
    /// 程序藏起来的（[`crate::frame::Frame`]）
    cloaked: bool,
}

impl Look {
    pub fn of(layer: Layer, glass: Glass, style: u32) -> Look {
        use crate::window::{WS_CAPTION, WS_THICKFRAME};
        let titled = style & WS_CAPTION == WS_CAPTION;
        Look { layer, glass, framed: style & WS_THICKFRAME != 0 || titled, titled, shape: None, cloaked: false }
    }

    pub fn shaped(self, shape: Option<std::sync::Arc<crate::region::Region>>) -> Look {
        Look { shape, ..self }
    }

    pub fn cloaked(self, cloaked: bool) -> Look {
        Look { cloaked, ..self }
    }

    pub fn is_cloaked(&self) -> bool {
        self.cloaked
    }

    /// 同 [`Look::shown`]，不乘整扇的透明度：先和合成的内容叠好，再整个乘
    pub fn before_fading(&self, pixel: u32, at: (i32, i32), size: (i32, i32)) -> u32 {
        if self.has(at) {
            self.cut(pixel, at, size)
        } else {
            0
        }
    }

    /// 整扇乘的透明度。还没说怎么透明的，只剩合成、交换链的内容（自己画的由 [`Look::cut`] 去掉）；有标题栏的整扇看不见
    pub fn whole_alpha(&self) -> u8 {
        if self.cloaked {
            0
        } else if self.titled {
            self.layer.whole_alpha()
        } else {
            self.layer.content_alpha()
        }
    }

    /// 不透明、也不用混：画面原样上屏
    pub fn is_plain(&self) -> bool {
        self.layer.is_plain() && self.glass.is_none() && self.shape.is_none() && !self.cloaked
    }

    /// 看得透的地方后面是系统画的底，不是背后的窗口：有边框的，还没说怎么透明的除外，要模糊背后的也除外
    /// （带边框、自己接管边框的都一样，tools/nt-answers/twenty/glassframe.c；GTK 4 的阴影、GLFW 的透明画布）
    fn backed(&self) -> bool {
        self.framed && self.layer.draws() && !self.glass.blur
    }

    /// 画面的像素上屏时要不要带透明度（整扇一个透明度的不用）
    pub fn has_clear_pixels(&self) -> bool {
        self.layer.has_clear_pixels() || (!self.glass.is_none() && !self.backed()) || self.shape.is_some()
    }

    /// 上屏的不是画面里存的那些数，要一个个换（[`Look::cut`]）
    pub fn changes_pixels(&self) -> bool {
        self.shape.is_some()
            || self.layer.is_flat()
            || (!self.layer.is_updated() && (self.layer.has_clear_pixels() || !self.glass.is_none()))
    }

    /// 整扇都是玻璃：OpenGL、老式交换链、Direct3D 9 换上来的画面也照自己的透明度混（tools/nt-answers/twenty/glasspaint.c）。
    /// 只有几条边是玻璃的不算：程序这么开是为了要影子，画面照旧不透明
    pub fn sees_through(&self) -> bool {
        !self.layer.is_updated() && (self.glass.sheet || self.glass.blur)
    }

    /// 透明的地方也点得到（`Glass/popup_sheet` 的 point）：分层窗口的规矩不一样（[`Layer::takes`]），形状外面的点不到
    pub fn solid(&self) -> bool {
        self.layer.is_plain() && !self.glass.is_none() && self.shape.is_none()
    }

    /// `at` 那一点在不在形状里
    pub fn has(&self, at: (i32, i32)) -> bool {
        self.shape.as_ref().is_none_or(|shape| shape.contains(at.0, at.1))
    }

    /// `size` 大的画面里 `at` 那一点的像素上屏时是什么（0xAARRGGBB，颜色乘过透明度；整扇的透明度、形状不算在里面）
    pub fn cut(&self, pixel: u32, at: (i32, i32), size: (i32, i32)) -> u32 {
        if self.glass.bare {
            // 有边框的，没有合成内容的地方真机也看得见背后的窗口（barewin.cpp 的 framed）；Mac 带边框的窗口照旧不透明，给系统画的底
            return if self.backed() { 0xff00_0000 | FRAME } else { 0 };
        }
        let cut = self.layer.cut(pixel);
        // 分层窗口当透明的那种颜色照样透明；程序整张交来的画面不归玻璃管
        if cut == 0 || self.layer.is_updated() || self.glass.is_none() || !self.glass.covers(at, size) {
            return cut;
        }
        if self.framed && !self.glass.blur {
            return 0xff00_0000 | over(pixel, FRAME);
        }
        pixel
    }

    /// 同 [`Look::cut`]，整扇的透明度也乘上（`Glass/layered_*`），形状外面的什么也没有（`Shape/layered`、`updated`）
    pub fn shown(&self, pixel: u32, at: (i32, i32), size: (i32, i32)) -> u32 {
        if !self.has(at) {
            return 0;
        }
        match self.whole_alpha() {
            255 => self.cut(pixel, at, size),
            alpha => scaled(self.cut(pixel, at, size), alpha),
        }
    }
}

/// 像素（0x??RRGGBB）和 COLORREF（0x??BBGGRR）是不是一种颜色
fn same_color(pixel: u32, color: u32) -> bool {
    (pixel ^ crate::dib::swap(color)) & 0x00ff_ffff == 0
}

/// UpdateLayeredWindow 给的
#[derive(Clone, Copy, Debug, Default)]
pub struct Update {
    pub flags: u32,
    /// 窗口现在多大、要多大（没给是 None）
    pub now: (i32, i32),
    pub size: Option<(i32, i32)>,
    /// 给没给来源的 DC
    pub source: bool,
    /// BLENDFUNCTION 的 SourceConstantAlpha、AlphaFormat；没给是 None
    pub blend: Option<(u8, u8)>,
    /// 当透明的颜色（COLORREF）
    pub key: u32,
}

impl Update {
    /// 来源的像素（0xAARRGGBB，AC_SRC_ALPHA 的颜色已经乘过透明度，文档「BLENDFUNCTION」）变成窗口画面里的：
    /// 整张的透明度和「图自己的透明度算不算」不在这里乘，窗口自己记着（[`Mode::Updated`]），当透明的颜色只有 ULW_COLORKEY 才看，
    /// 只有它的时候别的像素都不透明（`layered_update_key`）
    pub fn pixel(&self, source: u32) -> u32 {
        if self.is_plain_copy() {
            return source;
        }
        let format = self.blend.map_or(0, |(_, format)| format);
        let keyed = self.flags & ULW_COLORKEY != 0;
        if keyed && same_color(source, self.key) {
            return 0;
        }
        let each = format == AC_SRC_ALPHA && (!keyed || self.flags & ULW_ALPHA != 0);
        if each {
            source
        } else {
            source | 0xff00_0000
        }
    }

    /// 来源的像素原样拷就行
    pub fn is_plain_copy(&self) -> bool {
        self.flags & (ULW_COLORKEY | ULW_ALPHA) == ULW_ALPHA
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 垫在底下的颜色、窗口自己画的颜色（像素 0x00RRGGBB；题里打的是 COLORREF）
    const BACK: u32 = 0x20_4060;
    const PINK: u32 = 0xe0_1080;
    /// 题里交上去的十个像素（w_layered.h 的 `lay_steps`）
    const TEN: [u32; 10] = [
        0x0000_0000,
        0x0100_0000,
        0x8080_0000,
        0xff00_ff00,
        0x40ff_ffff,
        0x0101_0101,
        0x8000_0000,
        0xc000_00c0,
        0x00ff_ffff,
        0xff12_3456,
    ];
    const ALPHA: Update =
        Update { flags: ULW_ALPHA, now: (100, 80), size: Some((100, 80)), source: true, blend: Some((255, 1)), key: 0 };

    /// 十个像素交上去以后屏幕上是什么（COLORREF，和题里打的一样写）
    fn seen(update: Update, back: u32) -> String {
        let layer = Layer::created(true).update(&update).unwrap();
        let one = |p: &u32| format!("{:06X}", crate::dib::swap(over(layer.shown(update.pixel(*p)), back)));
        TEN.iter().map(one).collect::<Vec<_>>().join(",")
    }

    /// tools/nt-answers/twenty/layerfade.c 的 steps、format、flags：不带图的那一回换什么
    #[test]
    fn without_a_picture_only_the_fading_changes() {
        let only = |flags, blend| Update { flags, blend, source: false, size: None, ..ALPHA };
        let (solid, half) = (0xffc0_4020, 0x8060_2010);
        let see = |layer: Layer| [solid, half, 0].map(|p| over(layer.shown(p), 0xff_ffff));
        let full = Layer::created(true).update(&ALPHA).unwrap();
        assert_eq!(see(full), [0xc0_4020, 0xdf_9f8f, 0xff_ffff]);
        let faded = full.update(&only(ULW_ALPHA, Some((128, 1)))).unwrap();
        assert_eq!(see(faded), [0xdf_9f8f, 0xef_cfc7, 0xff_ffff]);
        let gone = faded.update(&only(ULW_ALPHA, Some((0, 1)))).unwrap();
        assert_eq!((see(gone), gone.takes(Some(solid))), ([0xff_ffff; 3], false));
        assert_eq!(gone.update(&only(ULW_ALPHA, Some((255, 1)))), Ok(full));
        // 图自己的透明度不算了，再算回来
        let flat = full.update(&only(ULW_ALPHA, Some((200, 0)))).unwrap();
        assert_eq!(see(flat), [0xce_6950, 0x82_5044, 0x37_3737]);
        assert_eq!(see(flat.update(&only(ULW_ALPHA, Some((200, 1)))).unwrap())[0], 0xce_6950);
        // 标志是 0 的不换；没带 ULW_ALPHA 的回到不透明；带了又没给 BLENDFUNCTION 的错 31
        assert_eq!(faded.update(&only(0, None)), Ok(faded));
        assert_eq!(faded.update(&only(ULW_OPAQUE, Some((80, 1)))), Ok(full));
        assert_eq!(faded.update(&only(ULW_COLORKEY, None)), Ok(full));
        assert_eq!(faded.update(&only(ULW_ALPHA, None)), Err(ERROR_GEN_FAILURE));
        // 从没交过图的，说成了、什么也没有
        let untouched = Layer::created(true);
        assert_eq!(untouched.update(&only(ULW_ALPHA, Some((128, 1)))), Ok(untouched));
    }

    fn hits(update: Update) -> Vec<bool> {
        let layer = Layer::created(true).update(&update).unwrap();
        TEN.iter().map(|p| layer.takes(Some(update.pixel(*p)))).collect()
    }

    #[test]
    fn pictures_with_alpha_mix_like_windows() {
        let half = Update { blend: Some((128, 1)), ..ALPHA };
        let green = Update { key: 0x00_ff00, ..ALPHA };
        // Window/layered_update_pixels、white、half、none、constant、key、key_alpha、opaque、faint_127、faint_1
        for (update, back, want) in [
            (ALPHA, BACK, "604020,604020,302090,00FF00,FFFFFF,614121,302010,D81008,FFFFFF,563412"),
            (ALPHA, 0xff_ffff, "FFFFFF,FEFEFE,7F7FFF,00FF00,FFFFFF,FFFFFF,7F7F7F,FF3F3F,FFFFFF,563412"),
            (half, BACK, "604020,604020,483058,30A010,D4B89C,614121,483018,9C2814,E0C0A0,5B3A19"),
            (
                Update { blend: Some((0, 1)), ..ALPHA },
                BACK,
                "604020,604020,604020,604020,604020,604020,604020,604020,604020,604020",
            ),
            (
                Update { blend: Some((128, 0)), ..ALPHA },
                BACK,
                "302010,302010,302050,30A010,B0A090,312111,302010,902010,B0A090,5B3A19",
            ),
            (
                Update { flags: ULW_COLORKEY, blend: Some((128, 1)), ..green },
                BACK,
                "000000,000000,000080,604020,FFFFFF,010101,000000,C00000,FFFFFF,563412",
            ),
            (
                Update { flags: ULW_COLORKEY | ULW_ALPHA, ..green },
                BACK,
                "604020,604020,302090,604020,FFFFFF,614121,302010,D81008,FFFFFF,563412",
            ),
            (
                Update { flags: ULW_OPAQUE, ..half },
                BACK,
                "604020,604020,302090,00FF00,FFFFFF,614121,302010,D81008,FFFFFF,563412",
            ),
            (
                Update { blend: Some((127, 1)), ..ALPHA },
                BACK,
                "604020,604020,483058,309F10,D3B79B,604020,483018,9C2814,DFBF9F,5B3A19",
            ),
            (
                Update { blend: Some((1, 1)), ..ALPHA },
                BACK,
                "604020,604020,604021,604120,614121,604020,604020,614020,614121,604020",
            ),
        ] {
            assert_eq!(seen(update, back), want, "{update:?}");
        }
        // Window/layered_from_24_alpha：24 位的来源没有透明度，颜色照样加上去；layered_from_24 不看透明度
        assert_eq!(over(ALPHA.pixel(0x5a_5a5a), BACK), 0x7a_9aba);
        let flat = Layer::created(true).update(&Update { blend: Some((255, 0)), ..ALPHA }).unwrap();
        assert_eq!(over(flat.shown(0x5a_5a5a), BACK), 0x5a_5a5a);
        assert!(ALPHA.is_plain_copy() && TEN.iter().all(|p| ALPHA.pixel(*p) == *p));
        assert!(half.is_plain_copy() && !Update { flags: ULW_ALPHA | ULW_COLORKEY, ..ALPHA }.is_plain_copy());
    }

    /// 透明的地方点到底下去（Window/layered_update_hit、layered_faint_*、layered_update_key、layered_update_opaque）
    #[test]
    fn clicks_go_through_clear_pixels() {
        let (me, under) = (true, false);
        assert_eq!(hits(ALPHA), [under, me, me, me, me, me, me, me, under, me]);
        let faint = |alpha| hits(Update { blend: Some((alpha, 1)), ..ALPHA });
        assert_eq!((faint(128)[1], faint(127)[1]), (me, under), "1 乘 127 / 255 是 0");
        assert_eq!(hits(Update { blend: Some((0, 1)), ..ALPHA }), [under; 10]);
        assert_eq!(hits(Update { flags: ULW_OPAQUE, ..ALPHA }), [me; 10], "不带 ULW_ALPHA 的都算");
        let key = hits(Update { flags: ULW_COLORKEY, key: 0x00_ff00, ..ALPHA });
        assert_eq!((key[0], key[3]), (me, under));
        assert!(Layer::created(true).takes(None), "还没说怎么透明的点得到（layered_untouched）");
    }

    /// Window/layered_alpha_0、_1、_2、layered_key*、layered_no_flags
    #[test]
    fn one_alpha_for_the_whole_window() {
        let with = |key, alpha, flags| Layer::created(true).set(key, alpha, flags).unwrap();
        let color = |layer: Layer, back| crate::dib::swap(over(layer.shown(PINK), back));
        for (back, want) in [
            (BACK, [0x604020, 0x614021, 0x603f22, 0x683450, 0x702880, 0x702880, 0x791bb7, 0x7f10df, 0x8010e0]),
            (0xffffff, [0xffffff, 0xfffeff, 0xfefdff, 0xdfc3f7, 0xc088f0, 0xbf87ef, 0x9b44e7, 0x8011e0, 0x8010e0]),
            (0, [0, 0x010001, 0x010002, 0x200438, 0x400870, 0x400870, 0x640db0, 0x7f10df, 0x8010e0]),
        ] {
            let got = [0, 1, 2, 64, 127, 128, 200, 254, 255].map(|a| color(with(0, a, LWA_ALPHA), back));
            assert_eq!(got, want, "{back:x}");
        }
        assert!(!with(0, 0, LWA_ALPHA).takes(Some(PINK)) && with(0, 1, LWA_ALPHA).takes(Some(PINK)));
        let key = with(0x80_10e0, 128, LWA_COLORKEY);
        assert_eq!((key.shown(PINK), key.takes(Some(PINK))), (0, false));
        assert_eq!(
            (key.shown(PINK + 0x01_0000), key.takes(Some(PINK + 0x01_0000))),
            (0xffe1_1080, true),
            "差一点就不算"
        );
        assert_eq!(key.attributes(), Ok(Attributes { key: 0x80_10e0, alpha: 0, flags: 1 }), "没说的不记");
        let both = with(0x80_10e0, 128, LWA_COLORKEY | LWA_ALPHA);
        assert_eq!((both.shown(PINK), color(both, BACK)), (0, 0x604020));
        assert_eq!(crate::dib::swap(over(both.shown(PINK + 0x01_0000), BACK)), 0x702881);
        let none = both.set(0, 7, 0).unwrap();
        assert_eq!(none.attributes(), Ok(Attributes { key: 0x80_10e0, alpha: 128, flags: 0 }));
        assert_eq!((none.shown(PINK), none.takes(Some(PINK))), (0xff00_0000 | PINK, true));
    }

    /// 平常的窗口、`glass`、`style`，十个像素上屏以后（COLORREF，和题里打的一样写），一格一个地方：横着 10 点一格，竖着是 `y`，画面 100×80
    fn through(layer: Layer, glass: Glass, style: u32, y: i32) -> String {
        let look = Look::of(layer, glass, style);
        let one = |(i, p): (usize, &u32)| {
            let shown = look.shown(*p, (i as i32 * 10 + 5, y), (100, 80));
            format!("{:06X}", crate::dib::swap(over(shown, BACK)))
        };
        TEN.iter().enumerate().map(one).collect::<Vec<_>>().join(" ")
    }

    const SEEN: &str = "604020 604020 302090 00FF00 FFFFFF 614121 302010 D81008 FFFFFF 563412";
    const SOLID: &str = "000000 000000 000080 00FF00 FFFFFF 010101 000000 C00000 FFFFFF 563412";

    #[test]
    fn glass_lets_the_pixels_through_like_windows() {
        use crate::window::{WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_POPUP, WS_THICKFRAME};
        let (plain, none) = (Layer::created(false), Glass::default());
        let sheet = none.extended([-1; 4]);
        let popup = |glass, y| through(plain, glass, WS_POPUP, y);
        assert_eq!((popup(none, 5).as_str(), popup(sheet, 5).as_str()), (SOLID, SEEN), "popup_plain、popup_sheet");
        assert_eq!(popup(sheet.extended([0; 4]), 5), SOLID, "popup_off");
        let edges = none.extended([20, 10, 10, 30]);
        assert_eq!((popup(edges, 5).as_str(), popup(edges, 75).as_str()), (SEEN, SEEN), "popup_edges_top、_bottom");
        let middle = "604020 604020 000080 00FF00 FFFFFF 010101 000000 C00000 FFFFFF 563412";
        assert_eq!(popup(edges, 25), middle, "popup_edges_middle");
        // 边上的头一行、头一列算不算：上边 10 行是 0～9，下边 30 行是 50～79
        assert_eq!((popup(edges, 9).as_str(), popup(edges, 10).as_str()), (SEEN, middle));
        assert_eq!((popup(edges, 49).as_str(), popup(edges, 50).as_str()), (middle, SEEN));
        let across = |x| none.extended([20, 10, 0, 0]).covers((x, 40), (100, 80));
        assert_eq!([19, 20, 89, 90].map(across), [true, false, false, true]);
        for all in [[-1, 0, 0, 0], [0, 0, -2, 0], [500, 0, 0, 0], [60, 60, 0, 0], [0, i32::MAX, 0, 0]] {
            assert_eq!(popup(none.extended(all), 25), SEEN, "{all:?}");
        }
        assert_eq!((popup(none.blurred(true), 65).as_str(), popup(none.blurred(false), 5).as_str()), (SEEN, SOLID));
        assert_eq!(popup(sheet.blurred(true).blurred(false), 5), SEEN, "关掉模糊，伸进来的框还在");
        // 有边框的后面是白的框
        let white = "FFFFFF FEFEFE 7F7FFF 00FF00 FFFFFF FFFFFF 7F7F7F FF3F3F FFFFFF 563412";
        for (style, want) in [(WS_CAPTION, white), (WS_THICKFRAME, white), (WS_BORDER, SEEN), (WS_DLGFRAME, SEEN)] {
            assert_eq!(through(plain, sheet, WS_POPUP | style, 5), want, "{style:x}");
        }
        let top = none.extended([0, 0, 10, 0]);
        assert_eq!(through(plain, top, WS_CAPTION | WS_THICKFRAME, 25), SOLID, "framed_top_below");
        // comprt：WS_EX_NOREDIRECTIONBITMAP 的窗口自己画的不算，露出背后；有边框的 Mac 上不透明，是白的
        let bare = none.bared(true);
        assert_eq!(popup(bare, 5), ["604020"; 10].join(" "));
        assert_eq!(through(plain, bare, WS_POPUP | WS_CAPTION, 5), ["FFFFFF"; 10].join(" "));
        // 还没说怎么透明的（barewin.cpp 的 framed）：自己画的看不见，合成的内容照样看得见；有标题栏的整扇看不见
        let (seen, hidden) = (Layer::created(true), ["604020"; 10].join(" "));
        for (style, alpha) in [(WS_POPUP, 255), (WS_POPUP | WS_THICKFRAME, 255), (WS_POPUP | WS_CAPTION, 0)] {
            let look = Look::of(seen, bare, style);
            assert_eq!((through(seen, bare, style, 5), look.whole_alpha()), (hidden.clone(), alpha), "{style:x}");
            assert!(look.has_clear_pixels(), "{style:x}");
        }
        // 分层的再乘整扇的透明度
        let half = Layer::created(true).set(0, 128, LWA_ALPHA).unwrap();
        let want = "604020 604020 483058 30A010 D4B89C 614121 483018 9C2814 E0C0A0 5B3A19";
        assert_eq!(through(half, sheet, WS_POPUP, 5), want, "layered");
    }

    #[test]
    fn a_look_says_what_the_mac_window_needs() {
        use crate::window::{WS_CAPTION, WS_EX_LAYERED, WS_POPUP};
        let (plain, sheet) = (Layer::created(false), Glass::default().extended([-1; 4]));
        let look = |layer, glass, style| {
            let look = Look::of(layer, glass, style);
            [look.is_plain(), look.has_clear_pixels(), look.changes_pixels(), look.solid()]
        };
        assert_eq!(look(plain, Glass::default(), WS_POPUP), [true, false, false, false]);
        assert_eq!(look(plain, sheet, WS_POPUP), [false, true, true, true]);
        assert_eq!(look(plain, sheet, WS_CAPTION), [false, false, true, true], "有边框的 Mac 窗口照旧不透明");
        // 画面是程序整张交来的不归玻璃管，点在透明的地方照旧点不到
        let updated = Layer::created(WS_EX_LAYERED != 0).update(&ALPHA).unwrap();
        assert_eq!(look(updated, sheet, WS_POPUP), [false, true, false, false]);
        assert_eq!(Look::of(updated, sheet, WS_CAPTION).cut(0x4010_2030, (0, 0), (9, 9)), 0x4010_2030);
        // 当透明的那种颜色在玻璃里照样透明
        let keyed = Layer::created(true).set(crate::dib::swap(PINK), 0, LWA_COLORKEY).unwrap();
        assert_eq!(Look::of(keyed, sheet, WS_CAPTION).cut(0xff00_0000 | PINK, (0, 0), (9, 9)), 0);
    }

    #[test]
    fn two_ways_do_not_mix() {
        let shown = Layer::created(false).restyled(true, true);
        assert_eq!(shown.attributes(), Ok(Attributes::default()), "layered_added_shown");
        assert_eq!(shown.shown(PINK), 0xff00_0000 | PINK);
        let hidden = Layer::created(false).restyled(true, false);
        assert_eq!((hidden.attributes(), hidden.draws()), (Err(0), false), "layered_added_hidden");
        let set = hidden.set(0, 100, LWA_ALPHA).unwrap();
        assert!(set.draws() && !set.is_updated());
        assert_eq!(set.update(&ALPHA), Err(87), "layered_set_then_update");
        let off = set.restyled(false, true);
        assert_eq!((off.attributes(), off.set(0, 1, 2), off.update(&ALPHA)), (Err(87), Err(87), Err(87)));
        let again = off.restyled(true, true);
        assert_eq!(again.attributes(), Ok(Attributes { key: 0, alpha: 255, flags: 2 }), "layered_again");
        let updated = again.update(&ALPHA).unwrap();
        assert!(updated.is_updated() && !updated.draws());
        assert_eq!(updated.attributes(), Err(0), "layered_update_get");
        assert_eq!(
            updated.set(0, 255, LWA_ALPHA).unwrap().attributes(),
            Ok(Attributes { key: 0, alpha: 255, flags: 2 })
        );
        assert_eq!(set.set(0, 0, 4), Err(87), "layered_bad_flags");
        assert_eq!(set.restyled(true, true), set, "样式没动的不变");
    }

    #[test]
    fn what_an_update_needs() {
        let new = Layer::created(true);
        let answer = |update: Update| new.update(&update).map(|l| l.is_updated());
        assert_eq!(answer(ALPHA), Ok(true));
        assert_eq!(answer(Update { flags: 0x10, ..ALPHA }), Err(87), "layered_flags_10");
        assert_eq!(answer(Update { size: Some((0, 0)), ..ALPHA }), Err(31), "layered_size_zero");
        assert_eq!(answer(Update { source: false, ..ALPHA }), Err(31), "layered_no_source");
        assert_eq!(answer(Update { blend: None, ..ALPHA }), Err(31), "layered_no_blend");
        assert_eq!(answer(Update { flags: 0, ..ALPHA }), Ok(true), "layered_flags_0");
        assert_eq!(answer(Update { size: None, ..ALPHA }), Ok(true), "layered_size_null");
        let still = Update { flags: ULW_ALPHA | ULW_EX_NORESIZE, ..ALPHA };
        assert_eq!(answer(still), Ok(true), "layered_no_resize_same");
        assert_eq!(answer(Update { size: Some((30, 80)), ..still }), Err(31), "layered_no_resize");
        assert_eq!(answer(Update { flags: 0, size: None, source: false, blend: None, ..ALPHA }), Ok(false), "只挪");
    }
}
