// SPDX-License-Identifier: MIT
//! 弹出菜单新样式的勾、圆点、小箭头、选中的圆角底，用线和圆算每个点盖住多少，不带谁的图。
//! 摆在哪、多大、什么颜色照真 Windows 2025 的 `Window/poplook_ink*`、`poplook_*_dots`、`poplook_*_corner`。

/// 新样式的颜色（COLORREF）：底、外框、分隔线、变灰的字、记号、鼠标选中的底
pub const BACK: u32 = 0xf9_f9f9;
pub const EDGE: u32 = 0xe5_e5e5;
pub const LINE: u32 = 0xd7_d7d7;
pub const GRAY: u32 = 0x9f_9f9f;
pub const INK: u32 = 0x1a_1a1a;
pub const HOT: u32 = 0xf0_f0f0;

/// 项里的记号
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Check,
    /// 单选的圆点（MFT_RADIOCHECK）
    Dot,
    /// 有子菜单
    Arrow,
    /// 系统菜单上的小图（HBMMENU_POPUP_CLOSE、_RESTORE、_MAXIMIZE、_MINIMIZE）
    Close,
    Restore,
    Maximize,
    Minimize,
    /// 旧样式的圆点、有子菜单的三角：摆在高 19 的项里（`Window/poplook_ink_own`）
    OldDot,
    OldArrow,
}

/// 盖住的一块：左、上、宽、高、盖住多少（255 是全盖住）
pub type Patch = (i32, i32, i32, i32, u8);

fn covered(inside: f64) -> u8 {
    ((inside + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
}

/// 点到线段多远
fn from_line(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (p.0 - a.0 - along * dx).hypot(p.1 - a.1 - along * dy)
}

/// 点到圆角框的边线多远（框里外都算正的）
fn from_frame(p: (f64, f64), (left, top, right, bottom): (f64, f64, f64, f64), round: f64) -> f64 {
    let (middle, half) = (((left + right) / 2.0, (top + bottom) / 2.0), ((right - left) / 2.0, (bottom - top) / 2.0));
    let (x, y) = ((p.0 - middle.0).abs() - half.0 + round, (p.1 - middle.1).abs() - half.1 + round);
    (x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - round).abs()
}

/// 记号在宽 `width` 的项里盖住的点（项的左上角起）
pub fn mark(mark: Mark, width: i32) -> Vec<Patch> {
    // ADR 0331：轮廓仍按 96 DPI 量，每个目标像素中心单独求覆盖率。
    let span = 22 * crate::metrics::layout_scale();
    let scale = f64::from(crate::metrics::layout_scale());
    let right = f64::from(width - span) / scale;
    let lines = |points: [(f64, f64); 3], thick: f64| {
        move |p| thick / 2.0 - from_line(p, points[0], points[1]).min(from_line(p, points[1], points[2]))
    };
    let shape: Box<dyn Fn((f64, f64)) -> f64> = match mark {
        Mark::Check => Box::new(lines([(10.34, 11.58), (12.83, 13.87), (17.6, 9.11)], 0.97)),
        Mark::Arrow => Box::new(lines([(right + 5.0, 8.21), (right + 8.19, 11.38), (right + 5.0, 14.84)], 1.19)),
        Mark::Dot => Box::new(|p| 1.85 - (p.0 - 14.0f64).hypot(p.1 - 11.0)),
        Mark::OldDot => Box::new(|p| 2.85 - (p.0 - 9.0f64).hypot(p.1 - 9.0)),
        Mark::OldArrow => Box::new(move |p| {
            // 尖朝右的实心三角：左边直的在 right + 11，尖在往右 4 的地方
            let (x, y) = (p.0 - right - 11.0, (p.1 - 8.5).abs());
            x.min((3.75 - x - y) / std::f64::consts::SQRT_2)
        }),
        Mark::Close => {
            Box::new(|p| 0.65 - from_line(p, (7.2, 7.7), (13.8, 14.3)).min(from_line(p, (7.2, 14.3), (13.8, 7.7))))
        }
        Mark::Restore => Box::new(|p| {
            // 后面那个只露出上边和右边
            let back = from_line(p, (9.1, 7.7), (12.8, 7.7)).min(from_line(p, (12.8, 7.7), (13.8, 8.7)));
            let back = back.min(from_line(p, (13.8, 8.7), (13.8, 12.6)));
            0.625 - from_frame(p, (7.1, 9.1, 12.3, 14.4), 1.1).min(back)
        }),
        Mark::Maximize => Box::new(|p| 0.625 - from_frame(p, (7.1, 7.6, 13.9, 14.4), 0.9)),
        Mark::Minimize => Box::new(|p| 0.625 - from_line(p, (7.2, 10.6), (13.7, 10.6))),
    };
    let from = if matches!(mark, Mark::Arrow | Mark::OldArrow) { width - span } else { 0 };
    let mut out = Vec::new();
    for y in 0..span {
        for x in from..from + span {
            let much = covered(shape(((f64::from(x) + 0.5) / scale, (f64::from(y) + 0.5) / scale)) * scale);
            // 太淡的看不出来
            if much > 10 {
                out.push((x, y, 1, 1, much));
            }
        }
    }
    out
}

/// 选中的项（宽 `width`、高 `height`）：左右各让出 3，圆角半径 4。`outline` 是只有一圈（键盘选的），不然整块（鼠标选的）
pub fn selected(width: i32, height: i32, outline: bool) -> Vec<Patch> {
    const SIDE: i32 = 3;
    const ROUND: i32 = 4;
    let (left, right) = (SIDE, width - SIDE);
    let mut out = Vec::new();
    if right - left < 2 * ROUND || height < 2 * ROUND {
        return out;
    }
    if outline {
        out.push((left + ROUND, 0, right - left - 2 * ROUND, 1, 255));
        out.push((left + ROUND, height - 1, right - left - 2 * ROUND, 1, 255));
        out.push((left, ROUND, 1, height - 2 * ROUND, 255));
        out.push((right - 1, ROUND, 1, height - 2 * ROUND, 255));
    } else {
        out.push((left + ROUND, 0, right - left - 2 * ROUND, height, 255));
        out.push((left, ROUND, ROUND, height - 2 * ROUND, 255));
        out.push((right - ROUND, ROUND, ROUND, height - 2 * ROUND, 255));
    }
    for y in 0..ROUND {
        for x in 0..ROUND {
            let far = f64::from(ROUND - x) - 0.5;
            let far = far.hypot(f64::from(ROUND - y) - 0.5);
            let outer = f64::from(ROUND) - far;
            let much = covered(outer) - if outline { covered(outer - 1.0) } else { 0 };
            if much > 0 {
                for at in
                    [(left + x, y), (right - 1 - x, y), (left + x, height - 1 - y), (right - 1 - x, height - 1 - y)]
                {
                    out.push((at.0, at.1, 1, 1, much));
                }
            }
        }
    }
    out
}

/// 变灰的项里的图（`Window/poplook_pic_gray_*`）：像素（BGRA，乘过 alpha）换成灰的，再按 [`GRAY_PICTURE`] 盖上去。
/// 份量是 77、150、29 除以 256（ITU-R BT.601 的 0.299、0.587、0.114），红和蓝反着用，真 Windows 就是这样答的
pub fn gray_pixel(p: u32) -> u32 {
    let part = |shift: u32| p >> shift & 0xff;
    let gray = (part(16) * 29 + part(8) * 150 + part(0) * 77 + 128) >> 8;
    (p & 0xff00_0000) | (gray * 0x1_0101)
}
/// 自己画的项带子菜单的，窗口画完以后系统再画的箭头（宽 `width`、高 `height` 的项）：项的左上角起，左、上、宽、高。矮得放不下
/// 15 行的不画（真 Windows 的 `Window/menumark_arrow_*`）
pub fn own_arrow(width: i32, height: i32) -> Vec<(i32, i32, i32, i32)> {
    const BOX: i32 = 15;
    if height < BOX {
        return Vec::new();
    }
    let top = (height - BOX) / 2 + 3;
    (0..7).map(|y: i32| (width - 11, top + y, 4 - (y - 3).abs(), 1)).collect()
}

/// 旧样式里变灰的勾选图（`Window/poplook_mark_old_gray_*`）：浅的点不画，深的画成一个颜色。答深不深
pub fn dark_pixel(p: u32) -> bool {
    p >> 24 != 0 && (p >> 16 & 0xff) + (p >> 8 & 0xff) + (p & 0xff) < 3 * 0x80
}

/// 旧样式里变灰的、没有 alpha 的图：不是白的点都画成一个颜色（`Window/poplook_ddb_old_gray_*`）
pub fn is_not_white(p: u32) -> bool {
    p & 0xff_ffff != 0xff_ffff
}

/// 变灰的图盖多浓（255 是全盖住）
pub const GRAY_PICTURE: u8 = 102;

/// 底色 `back` 上盖一层 `front`
pub fn mix(back: u32, front: u32, much: u8) -> u32 {
    let part = |shift: u32| {
        let (b, f) = (back >> shift & 0xff, front >> shift & 0xff);
        ((b * (255 - u32::from(much)) + f * u32::from(much) + 127) / 255) << shift
    };
    part(0) | part(8) | part(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(patches: &[Patch], back: u32, front: u32, x: i32, y: i32) -> i32 {
        patches
            .iter()
            .filter(|p| x >= p.0 && x < p.0 + p.2 && y >= p.1 && y < p.1 + p.3)
            .fold(back, |b, p| mix(b, front, p.4)) as i32
            & 0xff
    }

    /// 真 Windows 的 `Window/poplook_ink`：勾 9,8～18,14，箭头 128,7～132,15（项宽 146）；`poplook_ink_radio`：圆点 12,9～15,12
    #[test]
    fn marks_sit_where_windows_draws_them() {
        let bounds = |m| {
            let p = mark(m, 146);
            let of = |f: fn(&Patch) -> i32| (p.iter().map(f).min().unwrap(), p.iter().map(f).max().unwrap());
            (of(|p| p.0), of(|p| p.1))
        };
        // 最右边那一列淡得看不出（真 Windows 是 eb）
        assert_eq!(bounds(Mark::Check), ((9, 17), (8, 14)));
        assert_eq!(bounds(Mark::Arrow), ((128, 132), (7, 15)));
        assert_eq!(bounds(Mark::Dot), ((12, 15), (9, 12)));
        // `poplook_glyph_*`：从 4,2 起的格子里 2,5～10,12
        assert_eq!(bounds(Mark::Close), ((6, 14), (7, 14)));
        assert_eq!(bounds(Mark::Restore), ((6, 14), (7, 14)));
        assert_eq!(bounds(Mark::Maximize), ((6, 14), (7, 14)));
        assert_eq!(bounds(Mark::Minimize), ((6, 14), (10, 11)));
        // `poplook_ink_own`：6,6～11,11；从 100（项宽 111）、5 起到 11
        assert_eq!(bounds(Mark::OldDot), ((6, 11), (6, 11)));
        assert_eq!(bounds(Mark::OldArrow), ((135, 138), (5, 11)));
        // `poplook_pic_gray_*`：红、绿、蓝、白、黑、半透的黑、半透的红，盖在新样式的底 f9、旧样式的底 f0 上，一位不差
        let gray = [0xffff_0000, 0xff00_ff00, 0xff00_00ff, 0xffff_ffff, 0xff00_0000, 0x8000_0000, 0x8080_0000];
        let new = [0xa1, 0xd1, 0xb4, 0xfb, 0x95, 0xc7, 0xcd];
        let old = [0x9c, 0xcc, 0xaf, 0xf6, 0x90, 0xc0, 0xc6];
        for (back, want) in [(0xfff9_f9f9, new), (0xfff0_f0f0, old)] {
            let got = gray.map(|p| crate::blend::over(gray_pixel(p), back, GRAY_PICTURE, true) & 0xff);
            assert_eq!(got, want, "{back:x}");
        }
        // `menumark_arrow_fill`、`_tall`、`_low`
        let arrow = |h: i32| own_arrow(64, h).iter().map(|p| (p.0 - 42, p.1, p.2)).collect::<Vec<_>>();
        assert_eq!(arrow(23), [(11, 7, 1), (11, 8, 2), (11, 9, 3), (11, 10, 4), (11, 11, 3), (11, 12, 2), (11, 13, 1)]);
        assert_eq!((arrow(40)[0], arrow(15)[0], arrow(14).len()), ((11, 15, 1), (11, 3, 1), 0));
        // `poplook_mark_old_gray_*`：黑、404040、808080、白、红、绿、黄、半透的黑，深的画
        let marks =
            [0xff00_0000, 0xff40_4040, 0xff80_8080, 0xffff_ffff, 0xffff_0000, 0xff00_ff00, 0xffff_ff00, 0x8000_0000];
        assert_eq!(marks.map(dark_pixel), [true, true, false, false, true, true, false, true]);
        assert_eq!([0xff, 0x80_8080, 0xffff_ff00, 0xffff_ffff].map(is_not_white), [true, true, true, false]);
        // 每个点和真 Windows 差得不多
        let rows: [(i32, i32, &[i32]); 5] = [
            (10, 11, &[0x37, 0xde, 0xf9, 0xf9, 0x8a, 0x44, 0xeb]),
            (11, 13, &[0xa5, 0x28, 0x44, 0xeb]),
            (15, 10, &[0x8a, 0x44, 0xeb]),
            (12, 14, &[0xcf]),
            (17, 8, &[0xa5, 0xeb]),
        ];
        let check = mark(Mark::Check, 146);
        for (x, y, row) in rows {
            for (i, want) in row.iter().enumerate() {
                let got = at(&check, BACK, INK, x + i as i32, y);
                assert!((got - want).abs() < 25, "{},{y}：{got:x} 要 {want:x}", x + i as i32);
            }
        }
        // `poplook_arrow_dots`：尖上那一行两个点都深，最深的也没到底
        let arrow = mark(Mark::Arrow, 22);
        for (x, y, row) in
            [(4, 8, [0x97, 0x28, 0xcf, 0xf9]), (6, 10, [0x8a, 0x28, 0xcf, 0xf9]), (6, 11, [0xf9, 0x52, 0x37, 0xf9])]
        {
            for (i, want) in row.iter().enumerate() {
                let got = at(&arrow, BACK, INK, x + i as i32, y);
                assert!((got - want).abs() < 25, "{},{y}：{got:x} 要 {want:x}", x + i as i32);
            }
        }
    }

    /// 真 Windows 的 `Window/poplook_selected_corner`、`poplook_hover_corner`：左上角
    #[test]
    fn selection_has_round_corners() {
        let ring = [
            [0xf9, 0xf9, 0xf9, 0xf9, 0xda, 0x3e, 0x10, 0x00],
            [0xf9, 0xf9, 0xf9, 0xda, 0x10, 0x7d, 0xe9, 0xf9],
            [0xf9, 0xf9, 0xf9, 0x4d, 0x8d, 0xf9, 0xf9, 0xf9],
            [0xf9, 0xf9, 0xf9, 0x00, 0xe9, 0xf9, 0xf9, 0xf9],
            [0xf9, 0xf9, 0xf9, 0x00, 0xf9, 0xf9, 0xf9, 0xf9],
        ];
        let drawn = selected(120, 22, true);
        for (y, row) in ring.iter().enumerate() {
            for (x, want) in row.iter().enumerate() {
                let got = at(&drawn, BACK, 0, x as i32, y as i32);
                assert!((got - want).abs() < 60, "{x},{y}：{got:x} 要 {want:x}");
                assert_eq!(got, at(&drawn, BACK, 0, 119 - x as i32, 21 - y as i32), "四个角一样");
            }
        }
        assert_eq!(at(&drawn, BACK, 0, 60, 10), 0xf9, "里头不变");
        let filled = selected(120, 22, false);
        assert_eq!((at(&filled, BACK, HOT, 60, 10), at(&filled, BACK, HOT, 3, 10)), (0xf0, 0xf0));
        assert_eq!((at(&filled, BACK, HOT, 2, 10), at(&filled, BACK, HOT, 3, 0)), (0xf9, 0xf9));
        // 太窄的不画
        assert!(selected(10, 22, true).is_empty());
    }
}
