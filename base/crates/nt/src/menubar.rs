// SPDX-License-Identifier: MIT
//! 菜单栏：每项多宽、多高，图和字写在哪，靠右的，MDI 子窗口最大化时的三个小按钮。照真 Windows 2025 的 `Window/menubar_items`、
//! `barpic_*`、`barmdi_*`（`tools/nt-answers/w_menubar.h`、`w_barpic.h`）；小按钮用线和块画，不带谁的图。

use crate::menu::{
    Item, HBMMENU_CALLBACK, HBMMENU_MBAR_CLOSE, HBMMENU_MBAR_CLOSE_D, HBMMENU_MBAR_MINIMIZE, HBMMENU_MBAR_MINIMIZE_D,
    HBMMENU_MBAR_RESTORE, HBMMENU_POPUP_MINIMIZE, HBMMENU_SYSTEM, MFT_OWNERDRAW, MFT_RIGHTJUSTIFY,
};
use crate::menulook::Mark;

/// 平常多高：SM_CYMENU 少一行，那一行空在下面
pub const ROW: i32 = 19;
/// 图、字的两边各空多少
pub const SIDE: i32 = 7;
/// HBMMENU_SYSTEM 的图标多大
pub const ICON: i32 = 16;

/// 文档「GetSystemMetricsForDpi」：SM_CYMENU 减一行、SM_CXSMICON。程序交来的位图按原像素。
pub fn row() -> i32 {
    ROW * crate::metrics::layout_scale()
}
pub fn side() -> i32 {
    SIDE * crate::metrics::layout_scale()
}
pub fn icon() -> i32 {
    ICON * crate::metrics::layout_scale()
}

/// 新样式的底（COLORREF，真 Windows 的 `Window/barlook_*`）：白的，最下面一行深一点，再下面空着的那一行又深一点；选中的那项
pub const BACK: u32 = 0xff_ffff;
pub const LINE: u32 = 0xf2_f2f2;
pub const BELOW: u32 = 0xf0_f0f0;
pub const LIT: u32 = 0xf9_f9f9;
const LIT_LINE: u32 = 0xec_ecec;

/// 新样式里宽 `w`、高 `h` 的一项涂哪几块（项的左上角起，左、上、宽、高、颜色）；选中的四个角上的点还是底色（`barlook_f10`、`_open`）
pub fn ground(w: i32, h: i32, lit: bool) -> Vec<(i32, i32, i32, i32, u32)> {
    let mut out = vec![(0, 0, w, h - 1, BACK), (0, h - 1, w, 1, LINE)];
    if lit {
        out.extend([(0, 1, w, h - 2, LIT), (1, 0, w - 2, 1, LIT), (1, h - 1, w - 2, 1, LIT_LINE)]);
    }
    out
}

/// 量好的一项：多宽，图要多高，字从项的左边多远写起
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cell {
    pub width: i32,
    pub high: i32,
    pub text_left: i32,
}

/// 整条菜单栏的样子
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look {
    /// 旧样式：有自己画的项、自己画的图；系统的小图是方的（`barpic_callback_second`）
    pub classic: bool,
    /// 三个小按钮带框、是方的：MDI 的框架窗口（`barmdi_items`）
    pub framed: bool,
}

/// 三个小按钮（HBMMENU_MBAR_*）里的图；别的答 None
pub fn button(bitmap: u64) -> Option<Mark> {
    match bitmap {
        HBMMENU_MBAR_RESTORE => Some(Mark::Restore),
        HBMMENU_MBAR_MINIMIZE | HBMMENU_MBAR_MINIMIZE_D => Some(Mark::Minimize),
        HBMMENU_MBAR_CLOSE | HBMMENU_MBAR_CLOSE_D => Some(Mark::Close),
        _ => None,
    }
}

/// 一项多宽：写出来的字宽 `text`（没有字是 0），图（位图的大小、窗口答 WM_MEASUREITEM 的）`picture`；`pad` 是只有字的两边各空多少
pub fn cell(item: &Item, text: i32, picture: (i32, i32), pad: i32, look: Look) -> Cell {
    let after = |picture: i32, gap: i32| {
        let gap = gap * crate::metrics::layout_scale();
        let more = if text > 0 { gap + text } else { 0 };
        Cell { width: picture + more + 2 * side(), high: row(), text_left: side() + picture + gap }
    };
    match item.bitmap {
        // 自己画的：答的宽加 14，高不看（`ownmenu_bar_rects`）
        _ if item.kind & MFT_OWNERDRAW != 0 => Cell { width: picture.0 + 2 * side(), high: row(), text_left: side() },
        0 => Cell { width: text + 2 * pad, high: row(), text_left: pad },
        // 自己画的图比位图宽 2（`barpic_callback`）；没有字的，窗口答多宽就多宽（`OwnPicture/bar_bare`）
        HBMMENU_CALLBACK if text == 0 => Cell { width: picture.0, high: picture.1, text_left: side() },
        HBMMENU_CALLBACK => Cell { high: picture.1, ..after(picture.0 + 2, 0) },
        HBMMENU_SYSTEM => after(icon() - side(), 4),
        // 没有图的 4 号总是方的
        b if b == 4 || look.classic && b <= HBMMENU_POPUP_MINIMIZE || look.framed && button(b).is_some() => {
            after(row() - 2 * side(), 4)
        }
        b if b <= HBMMENU_POPUP_MINIMIZE => after(0, 4),
        _ => Cell { high: picture.1, ..after(picture.0, 4) },
    }
}

/// 菜单栏多高：最高的图多高就多高，最少一行（`barpic_40x30`）
pub fn height(highs: impl Iterator<Item = i32>) -> i32 {
    highs.max().unwrap_or(0).clamp(row(), 0x7fff)
}

/// 从菜单栏（左、上、右、下）左边起挨着排，都和它一样高（真 Windows 的 `Window/menubar_items`：File、Edit、Help 是 0-32、32-66、66-105，
/// 高 19）；头一个 MFT_RIGHTJUSTIFY 的和它后面的整个挪到右边，次序不变（`barpic_right`）
pub fn place(bar: (i32, i32, i32, i32), items: &[Item], cells: &[Cell]) -> Vec<(i32, i32, i32, i32)> {
    let (left, top, right, bottom) = bar;
    let mut x = left;
    let mut out: Vec<_> = cells
        .iter()
        .map(|cell| {
            let item = (x, top, x.saturating_add(cell.width), bottom);
            x = item.2;
            item
        })
        .collect();
    let spare = right.saturating_sub(x).max(0);
    if let Some(first) = items.iter().position(|item| item.kind & MFT_RIGHTJUSTIFY != 0) {
        for item in out.iter_mut().skip(first) {
            (item.0, item.2) = (item.0.saturating_add(spare), item.2.saturating_add(spare));
        }
    }
    out
}

/// 带框的小按钮：项的左上角起，左、上、宽、高、颜色，后面的盖前面的（`barmdi_min_ink`、`_restore_ink`、`_close_ink`、`_colors`）
pub fn framed(mark: Mark) -> Vec<(i32, i32, i32, i32, u32)> {
    const EDGE: u32 = 0xe5_e5e5;
    const RING: u32 = 0xfd_fdfd;
    const INSIDE: u32 = 0xff_ffff;
    /// COLORREF：RGB(7a, 88, 96)
    const LINE: u32 = 0x96_887a;
    let mut out = vec![(1, 1, 16, 18, EDGE), (0, 2, 18, 16, EDGE), (1, 2, 16, 16, RING), (2, 3, 15, 15, INSIDE)];
    let lines: &[(i32, i32, i32, i32)] = match mark {
        Mark::Minimize => &[(5, 12, 6, 2)],
        // 后面那个露出上边和右边，前面那个是整的
        Mark::Restore => {
            &[(7, 6, 6, 2), (7, 8, 1, 1), (12, 8, 1, 3), (5, 9, 6, 2), (5, 11, 1, 2), (10, 11, 1, 2), (5, 13, 6, 1)]
        }
        // 两笔交叉，一行行的
        _ => &[
            (6, 7, 2, 1),
            (11, 7, 2, 1),
            (6, 8, 3, 1),
            (10, 8, 3, 1),
            (7, 9, 5, 1),
            (8, 10, 3, 1),
            (7, 11, 5, 1),
            (6, 12, 3, 1),
            (10, 12, 3, 1),
            (6, 13, 2, 1),
            (11, 13, 2, 1),
        ],
    };
    out.extend(lines.iter().map(|l| (l.0, l.1, l.2, l.3, LINE)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(bitmap: u64, kind: u32) -> Item {
        Item { bitmap, kind, ..Item::default() }
    }

    /// 字宽 18、20、25，两边各 7：和真 Windows 的 File、Edit、Help 一样排
    #[test]
    fn items_line_up_from_the_left() {
        let items = vec![Item::default(); 3];
        let cells = [18, 20, 25].map(|text| cell(&items[0], text, (0, 0), 7, Look::default()));
        let placed = place((8, 31, 392, 50), &items, &cells);
        assert_eq!(placed, vec![(8, 31, 40, 50), (40, 31, 74, 50), (74, 31, 113, 50)]);
        assert_eq!(crate::menu::item_at(&placed, 40, 31), Some(1));
        assert_eq!(crate::menu::item_at(&placed, 113, 40), None, "最后一项右边空着");
        assert_eq!(crate::menu::item_at(&placed, 10, 50), None, "菜单栏下面那一行");
    }

    /// `Window/barpic_*`：只有图的宽 30、22、54，图后面有字的再加 4；系统的小图 14，图标 23，4 号 19，自己画的图 46
    #[test]
    fn pictures_make_room_for_themselves() {
        let of = |bitmap, size, text| cell(&picture(bitmap, 0), text, size, 7, Look::default());
        assert_eq!([16, 8, 40].map(|w| of(99, (w, w), 0).width), [30, 22, 54]);
        assert_eq!((of(99, (16, 16), 50).width, of(99, (16, 16), 50).text_left), (34 + 50, 27));
        assert_eq!([1, 2, 3, 4, 5, 8, 11].map(|b| of(b, (0, 0), 0).width), [23, 14, 14, 19, 14, 14, 14]);
        assert_eq!([50, 0].map(|text| of(HBMMENU_CALLBACK, (30, 12), text).width), [46 + 50, 30]);
        let framed = Look { framed: true, classic: false };
        assert_eq!([2, 3, 5, 9].map(|b| cell(&picture(b, 0), 0, (0, 0), 7, framed).width), [19, 19, 19, 14]);
        let classic = Look { classic: true, framed: false };
        assert_eq!([1, 2, 11].map(|b| cell(&picture(b, 0), 0, (0, 0), 7, classic).width), [23, 19, 19]);
        assert_eq!(height([19, 30, 12].into_iter()), 30);
        assert_eq!(height([12].into_iter()), ROW);
        assert_eq!(height([i32::MAX].into_iter()), 0x7fff);
    }

    /// `Window/barpic_right`：第二项靠右，后面两项跟着，最后一项贴着右边；放不下的不往左挤
    #[test]
    fn right_justified_items_take_the_rest_along() {
        let items = [picture(0, 0), picture(0, MFT_RIGHTJUSTIFY), picture(0, 0)];
        let cells = [30, 40, 20].map(|width| Cell { width, high: ROW, text_left: 7 });
        let placed = place((8, 31, 208, 50), &items, &cells);
        assert_eq!(placed.iter().map(|r| (r.0, r.2)).collect::<Vec<_>>(), [(8, 38), (148, 188), (188, 208)]);
        let tight = place((8, 31, 60, 50), &items, &cells);
        assert_eq!(tight.iter().map(|r| r.0).collect::<Vec<_>>(), [8, 38, 78]);
    }

    /// `Window/barlook_plain`、`barlook_f10`：左上角斜着六个点、上边、左边、下边
    #[test]
    fn the_new_look_is_white_with_a_line_below() {
        let at = |lit: bool, x: i32, y: i32| {
            let on = |p: &&(i32, i32, i32, i32, u32)| x >= p.0 && x < p.0 + p.2 && y >= p.1 && y < p.1 + p.3;
            ground(50, ROW, lit).iter().rfind(on).map(|p| p.4)
        };
        let spots = [(0, 0), (1, 1), (5, 5), (4, 0), (0, 9), (4, 18)];
        assert_eq!(spots.map(|(x, y)| at(false, x, y)), [BACK, BACK, BACK, BACK, BACK, LINE].map(Some));
        assert_eq!(spots.map(|(x, y)| at(true, x, y)), [BACK, LIT, LIT, LIT, LIT, LIT_LINE].map(Some));
        assert_eq!(at(true, 50, 5), None);
    }

    /// 真 Windows 的 `Window/barmdi_*_ink`：19 乘 19 里哪些点是图
    #[test]
    fn the_mdi_buttons_are_drawn_dot_for_dot() {
        let dots = |mark: Mark| {
            let mut rows = vec![vec!['.'; 19]; 19];
            for (x, y, w, h, color) in framed(mark) {
                for row in &mut rows[y as usize..(y + h) as usize] {
                    let dot = if color == 0x96_887a {
                        '#'
                    } else if color == 0xe5_e5e5 {
                        '-'
                    } else {
                        '.'
                    };
                    row[x as usize..(x + w) as usize].fill(dot);
                }
            }
            rows.into_iter().map(|r| r.into_iter().collect::<String>()).collect::<Vec<_>>()
        };
        let min = dots(Mark::Minimize);
        assert_eq!((&min[0][..], &min[1][..]), ("...................", ".----------------.."));
        assert_eq!((&min[2][..], &min[12][..]), ("-................-.", "-....######......-."));
        let restore = dots(Mark::Restore);
        let want = [
            "-......######....-.",
            "-......#....#....-.",
            "-....######.#....-.",
            "-....#....#......-.",
            "-....######......-.",
        ];
        assert_eq!([7, 8, 10, 12, 13].map(|y: usize| &restore[y][..]), want);
        let close = dots(Mark::Close);
        let want = ["-.....##...##....-.", "-.....###.###....-.", "-......#####.....-.", "-.......###......-."];
        assert_eq!([7, 8, 9, 10].map(|y: usize| &close[y][..]), want);
        assert_eq!([13, 12, 11].map(|y: usize| &close[y][..]), want[..3]);
    }
}
