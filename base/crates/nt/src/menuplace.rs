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

fn at(left: i32, top: i32, (w, h): (i32, i32)) -> Rect {
    Rect { left, top, right: left + w, bottom: top + h }
}

/// 横着的 `left` 挪回 `within` 里，放不下的左边对齐
fn inside(left: i32, w: i32, within: &Rect) -> i32 {
    left.min(within.right - w).max(within.left)
}

/// 菜单栏上点开的（那一项在 `item`）：下面放得下摆下面，不然上面放得下摆上面，都放不下贴着屏幕下边、盖住菜单栏；
/// 鼠标还按着的（`held`）这时摆到那一项右边，右边放不下摆左边，不盖住光标
pub fn under(item: Rect, size: (i32, i32), screen: Rect, held: bool) -> Rect {
    let (w, h) = size;
    let mut left = inside(item.left, w, &screen);
    let top = if item.bottom + h <= screen.bottom {
        item.bottom
    } else if item.top - h >= screen.top {
        item.top - h
    } else {
        if held {
            let beside = if item.right + w <= screen.right { item.right } else { item.left - w };
            left = inside(beside, w, &screen);
        }
        (screen.bottom - h).max(screen.top)
    };
    at(left, top, size)
}

/// 子菜单：摆在上一层 `parent` 的右边，放不下摆左边；第一项和点的那一项 `item` 对齐，放不下最后一项和它对齐，
/// 都放不下贴着屏幕下边（`menutall_sub_*`）
pub fn beside(parent: Rect, item: Rect, size: (i32, i32), screen: Rect) -> Rect {
    let (w, h) = size;
    let right = parent.right - 2 * EDGE;
    let left = if right + w <= screen.right { right } else { parent.left + EDGE - w };
    let top = if item.top - EDGE + h <= screen.bottom {
        item.top - EDGE
    } else if item.bottom + EDGE - h >= screen.top {
        item.bottom + EDGE - h
    } else {
        (screen.bottom - h).max(screen.top)
    };
    at(inside(left, w, &screen), top, size)
}

/// TrackPopupMenu 在 `point` 弹的，`work` 是那一台的工作区（`menutall_pop_work`：伸到任务栏上的也算放不下）：
/// 下面放不下摆到那一点上面，都放不下贴着下边；右边放不下贴着右边
pub fn at_point(point: (i32, i32), flags: u32, size: (i32, i32), work: Rect) -> Rect {
    // 程序给的点多离谱都行，加减不溢出
    const FAR: i32 = 1 << 24;
    let ((x, y), (w, h)) = ((point.0.clamp(-FAR, FAR), point.1.clamp(-FAR, FAR)), size);
    let left = match flags {
        _ if flags & TPM_RIGHTALIGN != 0 => x - w,
        _ if flags & TPM_CENTERALIGN != 0 => x - w / 2,
        _ => x,
    };
    let top = match flags {
        _ if flags & TPM_BOTTOMALIGN != 0 => y - h,
        _ if flags & TPM_VCENTERALIGN != 0 => y - h / 2,
        _ => y,
    };
    let top = match top {
        _ if top + h <= work.bottom => top,
        _ if y - h >= work.top => y - h,
        _ => work.bottom - h,
    };
    at(inside(left, w, &work), top.max(work.top), size)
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

    /// `Window/menutall_ink_*`：上面的是第 5 到 9 行，宽 1、3、5、7、9
    #[test]
    fn arrows_point_outwards() {
        let rows = |down| arrow(down).map(|r| (r.top, r.left, r.width())).collect::<Vec<_>>();
        assert_eq!(rows(false), [(5, 7, 1), (6, 6, 3), (7, 5, 5), (8, 4, 7), (9, 3, 9)]);
        assert_eq!(rows(true), [(11, 7, 1), (10, 6, 3), (9, 5, 5), (8, 4, 7), (7, 3, 9)]);
    }
}
