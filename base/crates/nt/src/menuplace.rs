// SPDX-License-Identifier: MIT
//! 弹出菜单摆在哪、比屏幕高的怎么滚。照真 Windows 2025 的 `Window/menutall_*`（`tools/nt-answers/w_menutall.h`）。
//! 屏幕都是菜单所在的那一台，不是几台合起来的。

use crate::metrics::Rect;

/// 窗口四边各多宽
pub const EDGE: i32 = 3;
/// 两头的箭头各多高
pub const ARROW: i32 = 17;
/// 箭头那一小块从窗口左边多远起（宽、高都是 [`ARROW`]），和菜单多宽没关系（`menutall_ink_*`）
pub const ARROW_LEFT: i32 = 18;

/// 文档「TrackPopupMenuEx」的 uFlags
pub const TPM_CENTERALIGN: u32 = 0x4;
pub const TPM_RIGHTALIGN: u32 = 0x8;
pub const TPM_VCENTERALIGN: u32 = 0x10;
pub const TPM_BOTTOMALIGN: u32 = 0x20;
pub const TPM_VERTICAL: u32 = 0x40;

/// 一项的上边、下边（从头一项的上边数）
pub type Span = (i32, i32);

/// 窗口多高、放不下时看得见的那一段多高：内容（高 `content`）加两边不超过 `most` 的放得下；不然两头各留一个箭头，
/// 中间是从头数放得下的整项（`menutall_max_446` 正好、`_445` 少两项，`_uneven` 有分隔线的）
pub fn fit(items: &[Span], content: i32, most: i32) -> (i32, Option<i32>) {
    if content + 2 * EDGE <= most {
        return (content + 2 * EDGE, None);
    }
    let ends = 2 * (EDGE + ARROW);
    let room = items.iter().map(|i| i.1).filter(|&bottom| bottom <= most - ends).max().unwrap_or(0);
    (room + ends, Some(room))
}

/// 最多滚多远：总停在一项的上边，后面的都露得出来就不再滚（`menutall_uneven`：下面空着一点）
fn furthest(items: &[Span], room: i32) -> i32 {
    let end = items.iter().map(|i| i.1).max().unwrap_or(0);
    let last = items.iter().map(|i| i.0).max().unwrap_or(0);
    items.iter().map(|i| i.0).filter(|&top| end - top <= room).min().unwrap_or(last)
}

/// 上回滚到第 `first` 项（[`first_shown`]），再弹出来停在哪：记的是第几项，中间换过、高矮变了的也从那一项起（`menutall_max`）
pub fn settle(items: &[Span], room: i32, first: usize) -> i32 {
    items.get(first).map_or(i32::MAX, |i| i.0).min(furthest(items, room))
}

/// 滚到 `at` 时最上面是第几项
pub fn first_shown(items: &[Span], at: i32) -> usize {
    items.iter().position(|i| i.0 == at).unwrap_or(0)
}

/// 点一下箭头：往下（`down`）、往上滚一项；到头了还是 `at`
pub fn step(items: &[Span], room: i32, at: i32, down: bool) -> i32 {
    let tops = items.iter().map(|i| i.0);
    if down {
        tops.filter(|&top| top > at).min().unwrap_or(at).min(furthest(items, room)).max(at)
    } else {
        tops.filter(|&top| top < at).max().unwrap_or(at)
    }
}

/// 键盘选到了 `item`：滚最少的，让它整个露出来
pub fn reveal(items: &[Span], room: i32, at: i32, item: Span) -> i32 {
    if item.0 < at {
        return item.0;
    }
    if item.1 <= at + room {
        return at;
    }
    items.iter().map(|i| i.0).filter(|&top| item.1 - top <= room).min().unwrap_or(item.0).min(item.0)
}

/// 往上、往下还能不能滚（箭头画深的还是灰的）
pub fn can_roll(items: &[Span], room: i32, at: i32) -> (bool, bool) {
    (at > 0, at < furthest(items, room))
}

/// Window/menutall_low_hold、sub_low、pop_up：先让上边对齐 top，不够再让下边对齐 bottom。
/// 两种都摆不下时菜单栏还要看鼠标有没有按住。候选边可能出 LONG，选完再写回 RECT。
fn vertical(top: i64, bottom: i64, height: i32, within: Rect) -> Option<i64> {
    let h = i64::from(height);
    if top + h <= i64::from(within.bottom) {
        Some(top)
    } else if bottom - h >= i64::from(within.top) {
        Some(bottom - h)
    } else {
        None
    }
}

/// Window/menutall_edge_taller_hold、sub_side：先试右边，放不下再试左边。
fn sideways(right: i64, left: i64, width: i32, screen: Rect) -> i64 {
    let w = i64::from(width);
    if right + w <= i64::from(screen.right) {
        right
    } else {
        left - w
    }
}

/// Window/menutall_neither、sub_neither、pop_neither：两头都放不下就贴底，太高贴顶。
/// 横着越界就往回挪，太宽贴左边。
fn at(left: i64, top: Option<i64>, (w, h): (i32, i32), within: Rect) -> Rect {
    let left = left.min(i64::from(within.right) - i64::from(w)).max(i64::from(within.left));
    let top = top.unwrap_or_else(|| (i64::from(within.bottom) - i64::from(h)).max(i64::from(within.top)));
    let coord = |n: i64| n.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    Rect { left: coord(left), top: coord(top), right: coord(left + i64::from(w)), bottom: coord(top + i64::from(h)) }
}

/// 菜单栏上点开的：先下后上。都放不下且鼠标还按着时，摆到旁边，不盖住光标。
pub fn under(item: Rect, size: (i32, i32), screen: Rect, held: bool) -> Rect {
    let top = vertical(item.bottom.into(), item.top.into(), size.1, screen);
    let left = if held && top.is_none() {
        sideways(item.right.into(), item.left.into(), size.0, screen)
    } else {
        item.left.into()
    };
    at(left, top, size, screen)
}

/// Window/menutall_sub_*：子菜单摆在父菜单旁，第一项或最后一项和点的那一项对齐。
pub fn beside(parent: Rect, item: Rect, size: (i32, i32), screen: Rect) -> Rect {
    let edge = i64::from(EDGE);
    let left = sideways(i64::from(parent.right) - 2 * edge, i64::from(parent.left) + edge, size.0, screen);
    let top = vertical(i64::from(item.top) - edge, i64::from(item.bottom) + edge, size.1, screen);
    at(left, top, size, screen)
}

/// TrackPopupMenu 在 point 弹的，用那一台的工作区（menutall_pop_work：伸到任务栏上也算放不下）。
pub fn at_point(point: (i32, i32), flags: u32, size: (i32, i32), work: Rect) -> Rect {
    // 保留原先对远在屏外的点的限制。
    const FAR: i32 = 1 << 24;
    let x = i64::from(point.0.clamp(-FAR, FAR));
    let y = i64::from(point.1.clamp(-FAR, FAR));
    let aligned = |pos, length: i32, end, center| {
        if flags & end != 0 {
            pos - i64::from(length)
        } else if flags & center != 0 {
            pos - i64::from(length / 2)
        } else {
            pos
        }
    };
    let left = aligned(x, size.0, TPM_RIGHTALIGN, TPM_CENTERALIGN);
    let first = aligned(y, size.1, TPM_BOTTOMALIGN, TPM_VCENTERALIGN);
    let top = vertical(first, y, size.1, work).map(|t| t.max(i64::from(work.top)));
    at(left, top, size, work)
}

/// 微软「TrackPopupMenuEx」「TPMPARAMS」：避开 rcExclude，TPM_HORIZONTAL、TPM_VERTICAL
/// 指定优先方向。沿用 pointers/windows-2025.txt「躲开」各组的对齐和换边规则。
/// 用最终的弹窗（含边框和滚动箭头），不相交就不动。没有地方可避时保留原来的工作区落点。
pub fn avoid(popup: Rect, exclude: Rect, flags: u32, work: Rect) -> Rect {
    use crate::paint::{intersect, is_empty};
    if is_empty(&intersect(&popup, &exclude)) {
        return popup;
    }
    // 只试能放下整条边的位置。先在 LONG 之外算候选，避免贴近负坐标屏边时减过头。
    let place = |lo: i32, hi: i32, start: i32, end: i32, length: i64, reverse: bool| {
        let before = i64::from(start) - length;
        let after = i64::from(end);
        let order = if reverse { [before, after] } else { [after, before] };
        order.into_iter().find_map(|p| {
            (i64::from(lo) <= p && p + length <= i64::from(hi)).then_some((p as i32, (p + length) as i32))
        })
    };
    let horizontal = || {
        let w = i64::from(popup.right) - i64::from(popup.left);
        let (left, right) = place(work.left, work.right, exclude.left, exclude.right, w, flags & TPM_RIGHTALIGN != 0)?;
        Some(Rect { left, right, ..popup })
    };
    let vertical = || {
        let h = i64::from(popup.bottom) - i64::from(popup.top);
        let (top, bottom) = place(work.top, work.bottom, exclude.top, exclude.bottom, h, flags & TPM_BOTTOMALIGN != 0)?;
        Some(Rect { top, bottom, ..popup })
    };
    let moved = if flags & TPM_VERTICAL != 0 { vertical().or_else(horizontal) } else { horizontal().or_else(vertical) };
    moved.unwrap_or(popup)
}

/// 箭头画的点（在 [`ARROW`] 见方的那一块里）：上面的尖朝上，下面的尖朝下
pub fn arrow(down: bool) -> impl Iterator<Item = Rect> {
    (0..5).map(move |k| {
        let y = if down { 11 - k } else { 5 + k };
        Rect { left: 7 - k, top: y, right: 8 + k, bottom: y + 1 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { left: 0, top: 0, right: 1024, bottom: 768 };
    const WORK: Rect = Rect { bottom: 720, ..SCREEN };

    fn even(n: i32) -> Vec<Span> {
        (0..n).map(|i| (22 * i, 22 * i + 22)).collect()
    }

    /// `Window/menutall_max_*`、`_taller`、`_keys`、`_uneven`、`_arrow_click`
    #[test]
    fn tall_menus_show_whole_items_and_roll_by_items() {
        let high = |n: i32, most: i32| fit(&even(n), 22 * n, most);
        assert_eq!(high(20, 446), (446, None));
        assert_eq!(high(20, 445), (18 * 22 + 40, Some(18 * 22)));
        assert_eq!(high(20, 120), (3 * 22 + 40, Some(66)));
        assert_eq!(high(20, 60), (40, Some(0)));
        assert_eq!(high(42, 768), (766, Some(33 * 22)));
        let old: Vec<Span> = (0..90).map(|i| (19 * i, 19 * i + 19)).collect();
        assert_eq!(fit(&old, 90 * 19, 768).0, 762);
        // 键盘：绕到最后一项、往回、绕回头一项
        let (items, room) = (even(42), 33 * 22);
        let go = |at: i32, k: usize| reveal(&items, room, at, items[k]);
        assert_eq!([go(0, 41), go(9 * 22, 40), go(9 * 22, 2), go(0, 38), go(9 * 22, 0)], [198, 198, 44, 6 * 22, 0]);
        assert_eq!([step(&items, room, 0, true), step(&items, room, 198, true)], [22, 198]);
        assert_eq!([step(&items, room, 198, false), step(&items, room, 0, false)], [176, 0]);
        assert_eq!([can_roll(&items, room, 0), can_roll(&items, room, 198)], [(false, true), (true, false)]);
        assert_eq!(can_roll(&items, room, 22), (true, true));
        // 三项、两条线、六项，最高 120：高 115，滚到底下面空着 9
        let mut items = Vec::new();
        let mut y = 0;
        for h in [22, 22, 22, 9, 9, 22, 22, 22, 22, 22, 22] {
            items.push((y, y + h));
            y += h;
        }
        assert_eq!(fit(&items, y, 120), (115, Some(75)));
        assert_eq!(
            [settle(&items, 75, 99), settle(&items, 75, 9), settle(&items, 75, 6)],
            [8, 8, 6].map(|k| items[k].0)
        );
        assert_eq!([first_shown(&items, items[6].0), first_shown(&items, 0)], [6, 0]);
        assert_eq!(reveal(&items, 75, items[8].0, items[6]), items[6].0);
        assert_eq!(reveal(&items, 75, 0, items[10]), items[8].0);
        // 一项都没有、一项比看得见的还高
        assert_eq!((settle(&[], 0, 5), step(&[], 0, 0, true), fit(&[], 0, 1)), (0, 0, (40, Some(0))));
        let huge = [(0, 22), (22, 5000), (5000, 5022)];
        assert_eq!((reveal(&huge, 700, 0, huge[1]), step(&huge, 700, 22, true)), (22, 5000));
    }

    /// `Window/menutall_fits`、`_low`、`_neither`、`_neither_hold`、`_taller`、`_edge`、`_edge_taller_hold`
    #[test]
    fn menus_from_the_bar_sit_under_above_or_beside_their_item() {
        let item = Rect { left: 208, top: 151, right: 240, bottom: 170 };
        let place = |item, size, held| {
            let r = under(item, size, SCREEN, held);
            (r.left, r.top)
        };
        assert_eq!(place(item, (100, 94), false), (208, 170));
        assert_eq!(place(item, (100, 598), true), (208, 170), "正好放得下");
        assert_eq!(place(item, (100, 710), false), (208, 58));
        assert_eq!(place(item, (100, 710), true), (240, 58), "按着的不盖住光标");
        assert_eq!(place(item, (100, 766), false), (208, 2));
        let low = Rect { top: 639, bottom: 658, ..item };
        assert_eq!(place(low, (100, 182), true), (208, 639 - 182));
        let edge = Rect { left: 972, right: 1004, ..item };
        assert_eq!(place(edge, (100, 94), true), (924, 170));
        assert_eq!(place(edge, (100, 766), true), (972 - 100, 2));
        assert_eq!(place(edge, (100, 766), false), (924, 2));
        // 第二台显示器：左上角不在 0,0，上面有一截是负的
        let second = Rect { left: -900, top: -300, right: 0, bottom: 1300 };
        let r = under(Rect { left: -50, top: -200, right: -18, bottom: -181 }, (100, 1590), second, false);
        assert_eq!(r, Rect { left: -100, top: -290, right: 0, bottom: 1300 });
        assert_eq!(under(item, (2000, 94), SCREEN, false).left, 0, "比屏幕还宽");
    }

    /// `Window/menutall_sub_*`
    #[test]
    fn submenus_sit_beside_their_item() {
        let (parent, item) = (Rect { left: 300, top: 200, right: 380, bottom: 250 }, (303, 203, 377, 225));
        let item = Rect { left: item.0, top: item.1, right: item.2, bottom: item.3 };
        let place = |down: i32, across: i32, size| {
            let shift = |r: Rect| crate::paint::offset(&r, across, down);
            let r = beside(shift(parent), shift(item), size, SCREEN);
            (r.left - across, r.top - down)
        };
        assert_eq!(place(0, 0, (100, 94)), (374, 200));
        assert_eq!(place(468, 0, (100, 182)), (374, 228 - 182), "最后一项对齐");
        assert_eq!(place(0, 0, (100, 710)), (374, 58));
        assert_eq!(place(0, 0, (100, 766)), (374, 2));
        assert_eq!(place(0, 644, (100, 94)), (303 - 100, 200), "右边放不下摆左边");
    }

    /// `Window/menutall_pop_*`
    #[test]
    fn popped_up_menus_stay_in_the_work_area() {
        let place = |x, y, h, flags| {
            let r = at_point((x, y), flags, (100, h), WORK);
            (r.left, r.top)
        };
        assert_eq!(place(300, 200, 94, 0), (300, 200));
        assert_eq!(place(300, 626, 94, 0), (300, 626), "正好放得下");
        assert_eq!(place(300, 636, 94, 0), (300, 542));
        assert_eq!(place(300, 730, 94, 0), (300, 636), "点在任务栏上");
        assert_eq!(place(300, 200, 710, 0), (300, 10));
        assert_eq!(place(300, 568, 710, 0), (300, 10));
        assert_eq!(place(300, 200, 766, 0), (300, 0));
        assert_eq!(place(300, 200, 710, TPM_BOTTOMALIGN), (300, 0));
        assert_eq!(place(994, 668, 182, 0), (924, 486));
        assert_eq!(place(300, 200, 94, TPM_RIGHTALIGN | TPM_VCENTERALIGN), (200, 153));
        assert_eq!(place(20, 200, 94, TPM_CENTERALIGN), (0, 200));
    }

    /// Window/menutall_taller_hold、edge_taller_hold、low_hold：
    /// 同一组菜单随整块屏平移，放得下的方向不变。试摆时的远边可能超出 LONG，最后四边都能表示。
    #[test]
    fn bar_placement_moves_with_the_screen() {
        let item = Rect { left: 890, top: 520, right: 924, bottom: 540 };
        for (dx, dy) in [(0, 0), (-1024, -384), (i32::MAX - 1024, i32::MAX - 768), (i32::MIN, i32::MIN)] {
            let shift = |r| crate::paint::offset(&r, dx, dy);
            for (w, h, held, left, top) in [
                (100, 228, true, 890, 540), // 正好放下
                (100, 229, true, 890, 291), // 差一行，向上弹
                (100, 520, true, 890, 0),
                (100, 521, false, 890, 247),
                (100, 521, true, 924, 247), // 右边正好放下
                (101, 521, true, 789, 247), // 差一列，放左边
            ] {
                assert_eq!(
                    under(shift(item), (w, h), shift(SCREEN), held),
                    shift(Rect { left, top, right: left + w, bottom: top + h })
                );
            }
        }
    }

    /// Window/menutall_sub_*：父菜单右边让出两条边，左边只让一条。上下都要算边框。
    #[test]
    fn submenu_placement_moves_with_the_screen() {
        let parent = Rect { left: 760, top: 490, right: 930, bottom: 610 };
        let item = Rect { left: 763, top: 523, right: 927, bottom: 545 };
        for (dx, dy) in [(0, 0), (200, -768), (i32::MAX - 1024, i32::MAX - 768), (i32::MIN, i32::MIN)] {
            let shift = |r| crate::paint::offset(&r, dx, dy);
            for (w, h, left, top) in
                [(100, 248, 924, 520), (101, 249, 662, 299), (101, 548, 662, 0), (101, 549, 662, 219)]
            {
                assert_eq!(
                    beside(shift(parent), shift(item), (w, h), shift(SCREEN)),
                    shift(Rect { left, top, right: left + w, bottom: top + h })
                );
            }
        }
    }

    /// TrackPopupMenuEx 的九种对齐。Window/popup_place_*、menutall_pop_work_edge、pop_up、
    /// pop_neither_bottom：按工作区算，不能拿整屏代替。上边放不下时仍要看原来的点。
    #[test]
    fn popup_alignment_uses_the_anchor_and_work_area() {
        let work = Rect { left: -1000, top: -760, right: -24, bottom: -48 };
        for (xflag, left) in [(0, -300), (TPM_CENTERALIGN, -350), (TPM_RIGHTALIGN, -400)] {
            for (yflag, top) in [(0, -300), (TPM_VCENTERALIGN, -347), (TPM_BOTTOMALIGN, -394)] {
                let r = at_point((-300, -300), xflag | yflag, (100, 94), work);
                assert_eq!(r, Rect { left, top, right: left + 100, bottom: top + 94 });
            }
        }
        let popup = |y, flags| at_point((-70, y), flags, (100, 94), work);
        assert_eq!(popup(-142, 0), Rect { left: -124, top: -142, right: -24, bottom: -48 });
        assert_eq!(popup(-141, 0).bottom, -141);
        assert_eq!(popup(-95, TPM_VCENTERALIGN).bottom, -48);
        assert_eq!(popup(-94, TPM_VCENTERALIGN).bottom, -94);
        assert_eq!(popup(-759, TPM_BOTTOMALIGN).top, -760);
    }

    /// pointers.c 的 CalculatePopupWindowPosition「躲开」七组。再平移到左屏和上屏。
    #[test]
    fn exclude_follows_alignment_and_changes_sides_at_the_edge() {
        let r = Rect { left: 180, top: 180, right: 260, bottom: 220 };
        let up = TPM_VERTICAL | TPM_BOTTOMALIGN;
        for (point, flags, exclude, x, y) in [
            ((200, 200), TPM_VERTICAL, r, 200, 220),
            ((200, 200), 0, r, 260, 200),
            ((200, 200), up, r, 200, 140),
            ((200, 200), TPM_RIGHTALIGN, r, 130, 200),
            ((200, 230), TPM_VERTICAL, r, 200, 230),
            ((20, 20), up, Rect { left: 0, top: 10, right: 100, bottom: 30 }, 20, 30),
            ((20, 20), TPM_RIGHTALIGN, Rect { left: 10, top: 0, right: 40, bottom: 100 }, 40, 20),
        ] {
            for (dx, dy) in [(0, 0), (-1024, 80), (160, -768)] {
                let shift = |a| crate::paint::offset(&a, dx, dy);
                let work = shift(WORK);
                let popup = at_point((point.0 + dx, point.1 + dy), flags, (50, 40), work);
                let expected = shift(Rect { left: x, top: y, right: x + 50, bottom: y + 40 });
                assert_eq!(avoid(popup, shift(exclude), flags, work), expected);
            }
        }
    }

    /// TPMPARAMS 的避让约束和 RECT 的半开边界。算术测试只看是否能避开、尺寸和工作区。
    #[test]
    fn exclusion_keeps_the_whole_popup_when_there_is_room() {
        let r = Rect { left: 400, top: 300, right: 500, bottom: 380 };
        for (dx, dy) in [(0, 0), (i32::MIN, i32::MIN), (i32::MAX - WORK.right, i32::MAX - WORK.bottom)] {
            let shift = |a| crate::paint::offset(&a, dx, dy);
            let (work, popup) = (shift(WORK), shift(r));
            for flags in [0, TPM_VERTICAL, TPM_RIGHTALIGN, TPM_VERTICAL | TPM_BOTTOMALIGN] {
                for x in [0, 99, 100, 400] {
                    for y in [0, 79, 80, 300] {
                        let block = shift(Rect { left: x, top: y, right: WORK.right - x, bottom: WORK.bottom - y });
                        let result = avoid(popup, block, flags, work);
                        assert_eq!((result.width(), result.height()), (100, 80));
                        assert_eq!(crate::paint::intersect(&result, &work), result);
                        let clear = crate::paint::is_empty(&crate::paint::intersect(&result, &block));
                        assert_eq!(clear, x >= 100 || y >= 80);
                    }
                }
                for block in [Rect { right: popup.left, ..work }, Rect { top: popup.bottom, ..work }, Rect::default()] {
                    assert_eq!(avoid(popup, block, flags, work), popup);
                }
            }
        }
    }

    /// `Window/menutall_ink_*`：上面的是第 5 到 9 行，宽 1、3、5、7、9
    #[test]
    fn arrows_point_outwards() {
        let rows = |down| arrow(down).map(|r| (r.top, r.left, r.width())).collect::<Vec<_>>();
        assert_eq!(rows(false), [(5, 7, 1), (6, 6, 3), (7, 5, 5), (8, 4, 7), (9, 3, 9)]);
        assert_eq!(rows(true), [(11, 7, 1), (10, 6, 3), (9, 5, 5), (8, 4, 7), (7, 3, 9)]);
    }
}
