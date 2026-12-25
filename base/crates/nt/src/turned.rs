// SPDX-License-Identifier: LGPL-2.1-or-later
//! 转过、斜过、倒过来的坐标里的字（文档「SetGraphicsMode」的 GM_ADVANCED：轮廓字体整个跟着世界变换走）：字高多少、一个字往前走多少、
//! 字格摆在哪、画完当前位置到哪。都照真 Windows 2025 的 `Window/tn_*`（`tools/nt-answers/w_turned.h`）和多问的六种字体、
//! 1 到 440 每个字号量的。
//!
//! 长度有两种：逻辑单位（程序的坐标）和像素（转之前量的，横着的照基线方向、竖着的照往下的方向放大过）。

use crate::font::{self, Face};
use crate::path::PIXEL;
use crate::region::Region;
use crate::xform::{fixed, round, Xform};

/// 差得比这还小的当没转（程序拿单精度的正弦余弦摆的直角，差千万分之一）
const NOTHING: f64 = 1e-5;

/// 字往哪边走、往哪边是下
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    /// 沿基线往前、往下一个像素，在设备坐标里挪多少
    right: (f64, f64),
    down: (f64, f64),
    /// 一个逻辑单位横着、竖着多少像素
    pub scale: (f64, f64),
}

impl Way {
    /// 照 `map`（逻辑坐标到设备坐标）；压扁了的答 None
    pub fn of(map: &Xform) -> Option<Way> {
        let scale = map.scale();
        if map.inverse().is_none() || scale.0 <= 0.0 || scale.1 <= 0.0 {
            return None;
        }
        let unit = |x: f64, y: f64, long: f64| {
            let near = |v: f64| if (v - v.round()).abs() < NOTHING { v.round() } else { v };
            (near(x / long), near(y / long))
        };
        Some(Way { right: unit(map.m11, map.m12, scale.0), down: unit(map.m21, map.m22, scale.1), scale })
    }

    /// 字还是正着的（没有转、没有倒）：照平常的画
    pub fn is_plain(&self) -> bool {
        self.right == (1.0, 0.0) && self.down == (0.0, 1.0)
    }

    /// 横的竖的都还在格子上：转了四分之一圈、半圈、翻过来的
    pub fn is_square(&self) -> bool {
        let straight = |v: (f64, f64)| v.0 == 0.0 || v.1 == 0.0;
        straight(self.right) && straight(self.down)
    }

    /// 选的字体是 `escapement`（十分之一度，逆时针）斜着写的（文档「LOGFONT」的 lfEscapement）：`before` 时在程序的坐标里转、
    /// 再换到设备坐标，不然在设备坐标里转
    pub fn leaning(map: &Xform, escapement: i32, before: bool) -> Option<Way> {
        let (sin, cos) = (f64::from(escapement.rem_euclid(3600)) / 10.0).to_radians().sin_cos();
        let turn = Xform { m11: cos, m12: -sin, m21: sin, m22: cos, dx: 0.0, dy: 0.0 };
        Way::of(&if before { turn.then(map) } else { map.then(&turn) })
    }

    /// 字高 `ppem` 像素（能不是整数）时基线上、下各多少像素。转了四分之一圈的、左右翻过来的照 usWinAscent、usWinDescent 再各多
    /// 1/64 em，斜着的照 head 表里整个字体的框、也各多 1/64 em，都先落在 1/16 像素上再往大取整；转半圈的、上下翻过来的照 usWin 的
    /// 四舍五入（`Window/tn_flip_*`）
    pub fn heights(&self, face: &Face, ppem: f64) -> (i32, i32) {
        let units = f64::from(face.units.max(1));
        let pixels = |v: f64| fixed(v * ppem / units) / PIXEL;
        let win = (f64::from(face.win_ascent), f64::from(face.win_descent));
        let more = |v: f64| pixels(v + units / 64.0).ceil() as i32;
        if self.down == (0.0, -1.0) && self.right.1 == 0.0 {
            let whole = |v: f64| (v * ppem / units + 0.5).floor() as i32;
            return (whole(win.0), whole(win.1));
        }
        if !self.is_square() {
            return (more(f64::from(face.y_max)), more(-f64::from(face.y_min)));
        }
        (more(win.0), more(win.1))
    }

    /// 一个字往前走多少像素：还在格子上的取整（先落在 1/16 上：Courier New 高 50 的 26.487 是 27），斜着的不取（`tn_metrics_*` 每个字到哪）
    pub fn advance(&self, pixels: f64) -> f64 {
        if self.is_square() {
            f64::from(round(pixels))
        } else {
            pixels
        }
    }

    /// 从 `from`（设备坐标）沿基线往前 `along`、往下 `down` 像素是哪：`from` 和挪的都先落在 1/16 像素上再加
    pub fn at(&self, from: (f64, f64), along: f64, down: f64) -> (f64, f64) {
        let go = |from: f64, right: f64, below: f64| (fixed(from) + fixed(right * along + below * down)) / PIXEL;
        (go(from.0, self.right.0, self.down.0), go(from.1, self.right.1, self.down.1))
    }

    /// 下划线、删除线这种一条盖住哪些点：离字格的角 `from`（[`Self::corner`]）横着 `along`.0～.1、竖着往下 `down`.0～.1 像素
    pub fn strip(&self, from: (f64, f64), along: (f64, f64), down: (f64, f64), rows: (i32, i32)) -> Region {
        let corners = [(along.0, down.0), (along.1, down.0), (along.1, down.1), (along.0, down.1)]
            .map(|(u, v)| self.at(from, u, v))
            .map(|(x, y)| (fixed(x), fixed(y)));
        Region::outline(&[corners.to_vec()], false, rows)
    }

    /// 字格盖住哪些点（背景），`wide`、`tall` 像素大：斜着的照多边形的规矩；还在格子上的左到右、上到下多一个像素，看基线往哪边
    /// （`tn_place_90`、`tn_place_180`、`tn_flip_updown`：26 宽的盖住 27 列）
    pub fn cell(&self, from: (f64, f64), wide: f64, tall: f64, rows: (i32, i32)) -> Region {
        if !self.is_square() {
            return self.strip(from, (0.0, wide), (0.0, tall), rows);
        }
        let (a, b) = (self.at(from, 0.0, 0.0), self.at(from, wide, tall));
        let more = if self.right.0 == 0.0 { (0, 1) } else { (1, 0) };
        let side = |a: f64, b: f64, more: i32| (round(a.min(b)), round(a.max(b)).saturating_add(more));
        let ((left, right), (top, bottom)) = (side(a.0, b.0, more.0), side(a.1, b.1, more.1));
        Region::rect(crate::metrics::Rect { left, top, right, bottom })
    }

    /// 参考点（设备坐标）对着字格的哪里（文档「SetTextAlign」）：答字格左上的角（字的左上，转过以后在哪都行）。`wide` 是整串多宽，
    /// `up`、`low` 是基线上、下多高
    pub fn corner(&self, align: u32, from: (f64, f64), wide: f64, (up, low): (i32, i32)) -> (f64, f64) {
        let along = match align & font::TA_CENTER {
            font::TA_CENTER => -wide / 2.0,
            font::TA_RIGHT => -wide,
            _ => 0.0,
        };
        let down = match align & font::TA_BASELINE {
            font::TA_BASELINE => -f64::from(up),
            font::TA_BOTTOM => -f64::from(up) - f64::from(low),
            _ => 0.0,
        };
        self.at(from, along, down)
    }

    /// TA_UPDATECP 画完以后当前位置在设备坐标哪个像素：靠左的往前一串字，靠右的往回，居中的不动；往小取整（`tn_place_*` 的 @）
    pub fn after(&self, align: u32, from: (f64, f64), wide: f64) -> (i32, i32) {
        let along = match align & font::TA_CENTER {
            font::TA_CENTER => 0.0,
            font::TA_RIGHT => -wide,
            _ => wide,
        };
        let (x, y) = self.at(from, along, 0.0);
        let down = |v: f64| (fixed(v) / PIXEL).floor() as i32;
        (down(x), down(y))
    }

    /// 字形的轮廓（像素，y 往上）转到设备坐标（y 也往上）
    pub fn matrix(&self) -> crate::outline::Matrix {
        crate::outline::Matrix { a: self.right.0, b: -self.right.1, c: -self.down.0, d: self.down.1 }
    }
}

/// 字高 `ppem` 像素时下划线、删除线在基线往下几行到几行（往上是负的），都是整数个像素（`Window/tn_place_*` 的 lined）
pub fn lines(face: &Face, ppem: f64) -> [(f64, f64); 2] {
    let pixels = |v: i32| (f64::from(v) * ppem / f64::from(face.units.max(1)) + 0.5).floor();
    [(-pixels(face.underline.0), face.underline.1), (-pixels(face.strikeout.1), face.strikeout.0)]
        .map(|(top, thick)| (top, top + pixels(thick).max(1.0)))
}

/// `v` 个像素是几个逻辑单位，四舍五入
pub fn logical(v: f64, scale: f64) -> i32 {
    round(v / scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真 Windows 2025 的 Arial 7.00：head 的框、usWinAscent、usWinDescent
    fn arial() -> Face {
        let mut face = Face::default();
        (face.units, face.win_ascent, face.win_descent) = (2048, 1854, 434);
        (face.y_max, face.y_min) = (2129, -665);
        (face.underline, face.strikeout) = ((-217, 150), (102, 530));
        face
    }

    fn turn(m11: f64, m12: f64, m21: f64, m22: f64) -> Way {
        Way::of(&Xform { m11, m12, m21, m22, dx: 60.0, dy: 60.0 }).unwrap()
    }

    const THIRTY: [f64; 4] = [0.8660254, 0.5, -0.5, 0.8660254];

    fn thirty() -> Way {
        turn(THIRTY[0], THIRTY[1], THIRTY[2], THIRTY[3])
    }

    /// `Window/tn_metrics_0_*`：每个字号的上、下
    #[test]
    fn heights_follow_windows() {
        let quarter = turn(0.0, 1.0, -1.0, 0.0);
        let half = turn(-1.0, 0.000_000_08, -0.000_000_08, -1.0);
        let sizes = [10.0, 16.0, 20.0, 32.0, 64.0, 100.0, 200.0, 21.0, 45.0];
        let all = |way: Way| sizes.map(|size| way.heights(&arial(), size));
        assert_eq!(
            all(thirty()),
            [(11, 4), (17, 6), (22, 7), (34, 11), (68, 22), (106, 35), (212, 69), (23, 8), (48, 16)]
        );
        assert_eq!(all(turn(0.8, 0.6, -0.6, 0.8)), all(thirty()), "转多少度都一样");
        assert_eq!(
            all(quarter),
            [(10, 3), (15, 4), (19, 5), (30, 8), (59, 15), (93, 23), (185, 46), (20, 5), (42, 11)]
        );
        assert_eq!(all(turn(0.0, -1.0, 1.0, 0.0)), all(quarter));
        assert_eq!(all(half)[..7], [(9, 2), (14, 3), (18, 4), (29, 7), (58, 14), (91, 21), (181, 42)]);
        // 字高给 24、50 的：每 em 的像素不取整，取整了转半圈的下面就不对了
        let exact = [24, 50].map(|height| arial().linear_ppem_for(height));
        assert_eq!(exact.map(|ppem| half.heights(&arial(), ppem)), [(19, 5), (41, 9)]);
        assert_eq!(exact.map(|ppem| thirty().heights(&arial(), ppem)), [(23, 8), (48, 16)]);
        // 放大一倍的：40 像素是 37、10，换回逻辑坐标一共 24、上 19（tn_metrics_0_90x2 的 h-20）
        let twice = turn(0.0, 2.0, -2.0, 0.0);
        assert_eq!((quarter.advance(26.487), thirty().advance(26.487)), (27.0, 26.487));
        let (up, low) = twice.heights(&arial(), 40.0);
        assert_eq!((logical(f64::from(up + low), 2.0), logical(f64::from(up), 2.0)), (24, 19));
        // Window/tn_flip_*：只有负号的
        let flips = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0)].map(|(x, y)| turn(x, 0.0, 0.0, y).heights(&arial(), 12.0));
        assert_eq!(flips, [(11, 3), (11, 3), (12, 3)]);
        assert_eq!(turn(0.0, 1.0, 1.0, 0.0).heights(&arial(), 12.0), (12, 3));
        assert!(turn(1.0, 0.0, 0.0, 1.0).is_plain() && !half.is_plain());
        assert_eq!(Way::of(&Xform { m11: 1.0, m12: 1.0, m21: 1.0, m22: 1.0, dx: 0.0, dy: 0.0 }), None);
    }

    /// `Window/tn_place_*`：「Hill」（Arial 20 像素）背景盖住哪、画完当前位置在哪，每种对齐
    #[test]
    fn the_cell_lands_where_windows_puts_it() {
        let exact = f64::from(1479 + 455 * 3) * 20.0 / 2048.0;
        let aligns = [0, font::TA_RIGHT, font::TA_CENTER, font::TA_BASELINE, font::TA_BOTTOM];
        let place = |way: Way, map: Xform| {
            let up_low = way.heights(&arial(), 20.0 * way.scale.1);
            let wide: f64 = if way.is_square() {
                [1479.0, 455.0, 455.0, 455.0].iter().map(|v| way.advance(v * 20.0 * way.scale.0 / 2048.0)).sum()
            } else {
                exact * way.scale.0
            };
            let from = map.apply((5.0, 2.0));
            let cells = aligns.map(|align| {
                let corner = way.corner(align, from, wide, up_low);
                sides(&way.cell(corner, wide, f64::from(up_low.0 + up_low.1), (0, 160)))
            });
            let back = map.back().unwrap();
            let after = [0, font::TA_RIGHT].map(|align| back.point(way.after(align, from, wide)));
            (cells, after)
        };
        let check = |[m11, m12, m21, m22]: [f64; 4], cells: [[i32; 4]; 5], after: [(i32, i32); 2]| {
            // 程序给的是单精度的
            let [m11, m12, m21, m22] = [m11, m12, m21, m22].map(|v| f64::from(v as f32));
            let map = Xform { m11, m12, m21, m22, dx: 60.0, dy: 60.0 };
            assert_eq!(place(Way::of(&map).unwrap(), map), (cells, after), "{map:?}");
        };
        const HALF: f64 = std::f64::consts::FRAC_1_SQRT_2;
        check(
            THIRTY,
            [[50, 65, 88, 104], [26, 51, 63, 90], [38, 58, 76, 97], [60, 46, 99, 84], [64, 40, 102, 78]],
            [(32, 2), (-23, 2)],
        );
        check(
            [HALF, HALF, -HALF, HALF],
            [[43, 66, 82, 105], [23, 46, 63, 86], [33, 56, 72, 95], [58, 50, 98, 90], [63, 45, 103, 85]],
            [(32, 2), (-23, 2)],
        );
        check(
            [0.8, 0.6, -0.6, 0.8],
            [[46, 65, 85, 105], [24, 49, 63, 88], [35, 57, 74, 96], [59, 48, 99, 87], [64, 42, 103, 82]],
            [(33, 2), (-24, 2)],
        );
        check(
            [0.0, 1.0, -1.0, 0.0],
            [[34, 65, 58, 92], [34, 39, 58, 66], [34, 52, 58, 79], [53, 65, 77, 92], [58, 65, 82, 92]],
            [(31, 2), (-21, 2)],
        );
        check(
            [0.0, -1.0, 1.0, 0.0],
            [[62, 29, 86, 56], [62, 55, 86, 82], [62, 42, 86, 69], [43, 29, 67, 56], [38, 29, 62, 56]],
            [(31, 2), (-21, 2)],
        );
        check(
            [-1.0, 0.0, 0.0, -1.0],
            [[29, 36, 56, 58], [55, 36, 82, 58], [42, 36, 69, 58], [29, 54, 56, 76], [29, 58, 56, 80]],
            [(31, 2), (-21, 2)],
        );
        check(
            [0.0, 2.0, -2.0, 0.0],
            [[9, 70, 56, 127], [9, 14, 56, 71], [9, 42, 56, 99], [46, 70, 93, 127], [56, 70, 103, 127]],
            [(33, 2), (-23, 2)],
        );
    }

    fn sides(region: &Region) -> [i32; 4] {
        let b = region.bounds();
        [b.left, b.top, b.right, b.bottom]
    }

    /// `Window/tn_place_*` 的 dx（每个字多宽是程序给的，一共 34）、lined（四个空格，下划线、删除线）
    #[test]
    fn lines_and_given_widths_land_where_windows_puts_them() {
        const HALF: f64 = std::f64::consts::FRAC_1_SQRT_2;
        for (m, given, lined) in [
            (THIRTY, [50, 65, 93, 107], [50, 80, 75, 97]),
            ([HALF, HALF, -HALF, HALF], [43, 66, 87, 110], [45, 78, 67, 100]),
            ([0.0, 1.0, -1.0, 0.0], [34, 65, 58, 100], [36, 65, 44, 89]),
            ([0.0, -1.0, 1.0, 0.0], [62, 21, 86, 56], [76, 31, 84, 55]),
            ([-1.0, 8e-8, -8e-8, -1.0], [21, 36, 56, 58], [31, 37, 55, 45]),
            ([0.0, 2.0, -2.0, 0.0], [9, 70, 56, 139], [12, 70, 29, 114]),
            ([0.8, 0.6, -0.6, 0.8], [46, 65, 90, 108], [48, 79, 71, 99]),
        ] {
            let [m11, m12, m21, m22] = m.map(|v| f64::from(v as f32));
            let map = Xform { m11, m12, m21, m22, dx: 60.0, dy: 60.0 };
            let way = Way::of(&map).unwrap();
            let ppem = 20.0 * way.scale.1;
            let (up, low) = way.heights(&arial(), ppem);
            let corner = map.apply((5.0, 2.0));
            let cell = way.cell(corner, 34.0 * way.scale.0, f64::from(up + low), (0, 160));
            assert_eq!(sides(&cell), given, "{m:?}");
            let wide = way.advance(569.0 * ppem / 2048.0) * 4.0;
            let strips = lines(&arial(), ppem)
                .map(|(a, b)| way.strip(corner, (0.0, wide), (a + f64::from(up), b + f64::from(up)), (0, 160)));
            // 斜着的两头差一两个像素，还在格子上的一个不差
            let got = sides(&Region::union_all(strips.to_vec()));
            let most = got.iter().zip(lined).map(|(a, b)| (a - b).abs()).max();
            assert!(most <= Some(if way.is_square() { 0 } else { 2 }), "{m:?} {got:?} {lined:?}");
        }
    }

    /// `Window/tn_escapement_*`：字体自己斜着写的，坐标是平常的，参考点 (65, 62)
    #[test]
    fn leaning_fonts_land_where_windows_puts_them() {
        type Cells = [[i32; 4]; 5];
        let all: [(i32, Cells, (i32, i32)); 3] = [
            (900, [[65, 36, 89, 63], [65, 62, 89, 89], [65, 49, 89, 76], [46, 36, 70, 63], [41, 36, 65, 63]], (65, 36)),
            (
                300,
                [[65, 49, 104, 87], [42, 63, 80, 101], [54, 56, 92, 94], [55, 30, 93, 68], [51, 24, 89, 62]],
                (89, 48),
            ),
            (
                -450,
                [[45, 63, 85, 103], [25, 43, 65, 83], [35, 53, 75, 93], [61, 47, 101, 87], [65, 42, 105, 82]],
                (84, 81),
            ),
        ];
        for (escapement, cells, after) in all {
            let way = Way::leaning(&Xform::IDENTITY, escapement, false).unwrap();
            let (up, low) = way.heights(&arial(), 20.0);
            let wide = [1479.0, 455.0, 455.0, 455.0].iter().map(|v| way.advance(v * 20.0 / 2048.0)).sum::<f64>();
            let got = [0, font::TA_RIGHT, font::TA_CENTER, font::TA_BASELINE, font::TA_BOTTOM].map(|align| {
                let corner = way.corner(align, (65.0, 62.0), wide, (up, low));
                sides(&way.cell(corner, wide, f64::from(up + low), (0, 160)))
            });
            assert_eq!((got, way.after(0, (65.0, 62.0), wide)), (cells, after), "{escapement}");
        }
        assert!(Way::leaning(&Xform::IDENTITY, 3600, false).unwrap().is_plain());
        let up = Way::leaning(&Xform { m22: -1.0, ..Xform::IDENTITY }, 900, true).unwrap();
        assert_eq!(up.at((0.0, 0.0), 1.0, 0.0), (0.0, 1.0), "坐标往上是正的，在程序的坐标里转");
    }

    /// 很大、很远的不溢出，只算画得到的那几行
    #[test]
    fn far_away_blocks_stay_small() {
        let way = thirty();
        let far = way.strip((1e12, -1e12), (0.0, 1e13), (-1e12, 1e12), (0, 100));
        assert!(far.rects().len() <= 100);
        let quarter = turn(0.0, 1.0, -1.0, 0.0);
        assert!(quarter.cell((1e300, 0.0), 1e300, 1.0, (0, 100)).rects().len() <= 1);
    }
}
