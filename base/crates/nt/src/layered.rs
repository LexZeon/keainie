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
    Updated { solid: bool },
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
fn scaled(pixel: u32, by: u8) -> u32 {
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
        if !update.source {
            return Ok(self);
        }
        Ok(Layer { mode: Mode::Updated { solid: flags & (ULW_ALPHA | ULW_COLORKEY) == 0 }, before: true })
    }

    /// 画面里这个像素上屏时是什么（0xAARRGGBB，颜色乘过透明度）
    pub fn shown(&self, pixel: u32) -> u32 {
        match self.whole_alpha() {
            255 => self.cut(pixel),
            alpha => scaled(self.cut(pixel), alpha),
        }
    }

    /// 画面的像素上屏时要不要带透明度（整扇一个透明度的不用，[`Layer::whole_alpha`]）
    pub fn has_clear_pixels(&self) -> bool {
        match self.mode {
            Mode::Plain | Mode::Untouched => false,
            Mode::Updated { .. } => true,
            Mode::Attributes(now, _) => now.flags & LWA_COLORKEY != 0,
        }
    }

    /// 整扇乘的透明度；还没说怎么透明的看不见，是 0
    pub fn whole_alpha(&self) -> u8 {
        match self.mode {
            Mode::Untouched => 0,
            Mode::Attributes(now, _) if now.flags & LWA_ALPHA != 0 => now.alpha,
            _ => 255,
        }
    }

    /// 带透明度上屏的像素（整扇的透明度不算在里面，Mac 的窗口自己乘）：当透明的颜色是 0，别的不透明；程序交来的原样
    pub fn cut(&self, pixel: u32) -> u32 {
        match self.mode {
            Mode::Updated { .. } => pixel,
            Mode::Attributes(now, _) if now.flags & LWA_COLORKEY != 0 && same_color(pixel, now.key) => 0,
            _ => pixel | 0xff00_0000,
        }
    }

    /// 点在画面里这个像素上（还没有画面的是 None）算不算点在这扇窗口上。带 WS_EX_TRANSPARENT 的怎么点都不算，由叫的人看
    pub fn takes(&self, pixel: Option<u32>) -> bool {
        match self.mode {
            Mode::Plain | Mode::Untouched | Mode::Updated { solid: true } => true,
            Mode::Updated { .. } => pixel.is_some_and(|p| p >> 24 != 0),
            Mode::Attributes(now, _) => {
                (now.flags & LWA_ALPHA == 0 || now.alpha != 0)
                    && (now.flags & LWA_COLORKEY == 0 || !pixel.is_some_and(|p| same_color(p, now.key)))
            }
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
    /// 只有 ULW_ALPHA 才乘整张的透明度（`layered_update_constant`、`layered_update_opaque`），当透明的颜色只有 ULW_COLORKEY 才看，
    /// 只有它的时候别的像素都不透明（`layered_update_key`）
    pub fn pixel(&self, source: u32) -> u32 {
        // 没给 BLENDFUNCTION 的（只有不带 ULW_ALPHA 才行）当不透明
        let (constant, format) = self.blend.unwrap_or((255, 0));
        let keyed = self.flags & ULW_COLORKEY != 0;
        if keyed && same_color(source, self.key) {
            return 0;
        }
        let each = format == AC_SRC_ALPHA && (!keyed || self.flags & ULW_ALPHA != 0);
        let pixel = if each { source } else { source | 0xff00_0000 };
        if self.flags & ULW_ALPHA != 0 {
            scaled(pixel, constant)
        } else {
            pixel
        }
    }

    /// 来源的像素原样拷就行（最常见的：每个像素带透明度，整张不再乘）
    pub fn is_plain_copy(&self) -> bool {
        self.flags & ULW_COLORKEY == 0 && self.blend == Some((255, AC_SRC_ALPHA))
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
        let one = |p: &u32| format!("{:06X}", crate::dib::swap(over(update.pixel(*p), back)));
        TEN.iter().map(one).collect::<Vec<_>>().join(",")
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
        assert_eq!(over(Update { blend: Some((255, 0)), ..ALPHA }.pixel(0x5a_5a5a), BACK), 0x5a_5a5a);
        assert!(ALPHA.is_plain_copy() && TEN.iter().all(|p| ALPHA.pixel(*p) == *p));
        assert!(!half.is_plain_copy() && !Update { flags: ULW_ALPHA | ULW_COLORKEY, ..ALPHA }.is_plain_copy());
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
