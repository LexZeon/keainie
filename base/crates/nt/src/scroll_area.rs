// SPDX-License-Identifier: MIT
//! 滚一块画面（文档「ScrollWindowEx」「ScrollDC」）：哪些点拷得过去、哪些地方露出来要重画。
//! 文档只说「露出来的」，细处照真 Windows 2025 的 `Window/sx_*`（`tools/nt-answers/w_scrollwin.h`）和 `Window/mo_scroll*`：
//!
//! - 滚动矩形、裁剪矩形不排左右上下，反着给的是空的，什么也不做（`sx_inside_out`）；裁剪没给是整个客户区，画得到滚动矩形外面去（`sx_noclip`）。
//! - 来源和落点都得在裁剪里：从裁剪外面滚进来的不拷，算露出来的（`sx_clip`）。
//! - 来源和落点都得看得见，也不能还等着画：等着画的地方没有对的像素，拷不过来（`sx_pending`），画过去也不算画好了（`sx_pending_edge`）。
//! - 露出来的 = 滚动矩形和它挪过去的地方，裁剪里看得见的，减掉拷好的。看不见的（盖着子窗口的）不算（`sx_kid_clipped`），等着画的算。

use crate::metrics::Rect;
use crate::paint::{intersect, is_empty, offset};
use crate::region::{Region, RGN_AND, RGN_DIFF, RGN_OR};

/// 滚完的样子，和给进来的同一种坐标
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scrolled {
    /// 拷好的落点；来源是它挪回去
    pub copied: Region,
    /// 露出来要重画的
    pub exposed: Region,
}

fn mix(a: &Region, b: &Region, mode: u32) -> Region {
    a.combine(b, mode).unwrap_or_default()
}

/// 把 `part` 挪 (`dx`, `dy`)：`clip` 是裁剪矩形，`visible` 是看得见的，`pending` 是还等着画的
pub fn scroll(part: Rect, clip: Rect, visible: &Region, pending: &Region, (dx, dy): (i32, i32)) -> Scrolled {
    let part = intersect(&part, &visible.bounds());
    if is_empty(&part) || is_empty(&clip) || (dx, dy) == (0, 0) {
        return Scrolled::default();
    }
    let reach = mix(&Region::rect(part), &Region::rect(offset(&part, dx, dy)), RGN_OR);
    let seen = mix(visible, &Region::rect(clip), RGN_AND);
    let good = mix(&seen, pending, RGN_DIFF);
    let source = mix(&good, &Region::rect(part), RGN_AND);
    let copied = mix(&source.offset(dx, dy), &good, RGN_AND);
    let exposed = mix(&mix(&reach, &seen, RGN_AND), &copied, RGN_DIFF);
    Scrolled { copied, exposed }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn r(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }
    /// 题里的客户区、滚动矩形、裁剪矩形
    const ALL: Rect = r(0, 0, 200, 140);
    const PART: Rect = r(40, 20, 120, 100);
    const CLIP: Rect = r(60, 40, 140, 120);

    fn text(region: &Region) -> String {
        let one = |q: &Rect| format!("{},{},{},{}", q.left, q.top, q.right, q.bottom);
        region.rects().iter().map(one).collect::<Vec<_>>().join(";")
    }

    fn exposed(part: Rect, clip: Rect, pending: Rect, d: (i32, i32)) -> String {
        text(&scroll(part, clip, &Region::rect(ALL), &Region::rect(pending), d).exposed)
    }

    /// 真 Windows 2025 的 `Window/sx_*` 的 rgn
    #[test]
    fn what_shows_up_follows_windows() {
        let none = Rect::default();
        assert_eq!(exposed(PART, ALL, none, (40, 20)), "40,20,120,40;40,40,80,100", "noclip");
        assert_eq!(exposed(PART, ALL, none, (-40, -20)), "80,20,120,80;40,80,120,100", "noclip_back");
        assert_eq!(exposed(PART, ALL, none, (100, 0)), "40,20,120,100", "noclip_far");
        assert_eq!(exposed(PART, CLIP, none, (40, 20)), "60,40,140,60;60,60,100,100;80,100,100,120", "clip");
        assert_eq!(exposed(PART, r(140, 0, 200, 40), none, (40, 20)), "", "clip_away");
        assert_eq!(exposed(ALL, CLIP, none, (0, 20)), "60,40,140,60", "clip_only");
        assert_eq!(exposed(ALL, ALL, none, (0, 500)), "0,0,200,140", "all_far");
        assert_eq!(exposed(r(-40, -40, 400, 60), ALL, none, (20, 0)), "0,0,20,60", "big");
        assert_eq!(exposed(r(80, 80, 40, 40), ALL, none, (20, 0)), "", "inside_out");
        assert_eq!(exposed(ALL, ALL, none, (0, 0)), "", "nothing");
    }

    #[test]
    fn what_still_needs_painting_is_not_copied() {
        let inv = r(60, 40, 80, 60);
        assert_eq!(exposed(PART, ALL, inv, (40, 0)), "40,20,80,40;40,40,80,60;100,40,120,60;40,60,80,100", "pending");
        assert_eq!(exposed(PART, ALL, r(160, 100, 180, 120), (40, 0)), "40,20,80,100", "pending_out");
        assert_eq!(exposed(PART, ALL, r(100, 80, 140, 110), (0, 20)), "40,20,120,40;100,80,120,120", "pending_edge");
        assert_eq!(
            exposed(PART, CLIP, inv, (40, 20)),
            "60,40,140,60;60,60,120,80;60,80,100,100;80,100,100,120",
            "pending_clip"
        );
        assert_eq!(exposed(ALL, ALL, ALL, (0, 20)), "0,0,200,140", "pending_all");
    }

    #[test]
    fn covered_places_are_neither_copied_nor_exposed() {
        let kids = Region::from_rects(&[r(60, 40, 100, 80), r(140, 60, 180, 100)]);
        let seen = Region::rect(ALL).combine(&kids, RGN_DIFF).unwrap();
        let down = scroll(ALL, ALL, &seen, &Region::empty(), (0, 20));
        assert_eq!(text(&down.exposed), "0,0,200,20;60,80,100,100;140,100,180,120", "kid_clipped");
        assert!(down.copied.combine(&kids, RGN_AND).unwrap().is_empty());
        let part = scroll(PART, ALL, &seen, &Region::empty(), (20, 0));
        assert_eq!(text(&part.exposed), "40,20,60,40;40,40,60,80;100,40,120,80;40,80,60,100", "kid_clipped_part");
    }
}
