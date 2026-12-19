// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口自己的滚动条（WS_VSCROLL、WS_HSCROLL；文档「SetScrollInfo」「GetScrollInfo」「SCROLLINFO」「ShowScrollBar」，里程碑 M2）。
//! 每条记范围、页大小、位置；怎么夹、什么时候自己显示和藏起来，照真 Windows 2022、2025 的 `Window/scroll_*`
//! （`tools/nt-answers/w_scroll.h`）：
//! - 带滚动条样式建的窗口两条都有，范围 0～100、页 0、位置 0（`scroll_fresh`、`scroll_fresh_horz`）；没有的问它答 1447
//!   （`scroll_fresh_plain`），设过一次以后就有了（`scroll_set_plain_horz_fits`）；
//! - 先设页、范围（max 比 min 小的当和 min 一样，`scroll_set_range_backwards`），页夹到范围那么大（`scroll_set_page_big`），
//!   再设位置，位置夹在 min 到 max - 页 + 1 之间（页是 0 的当 1，`scroll_set_pos_high`、`scroll_pos`）；拖动位置跟着位置；
//! - 用得着（max 比 min 大、页不超过 max - min）就显示，用不着就藏起来；带 SIF_DISABLENOSCROLL 的用不着也不藏（`scroll_set_disable`）。

/// 文档「SCROLLINFO」的 fMask
pub const SIF_RANGE: u32 = 0x1;
pub const SIF_PAGE: u32 = 0x2;
pub const SIF_POS: u32 = 0x4;
pub const SIF_DISABLENOSCROLL: u32 = 0x8;
pub const SIF_TRACKPOS: u32 = 0x10;
/// 借来的 user32（Wine）的 SetScrollPos 多给的一位：答以前的位置（Wine 的 ntuser.h）
pub const SIF_RETURNPREV: u32 = 0x1000;
/// SCROLLINFO 多大：7 个 4 字节
pub const SCROLL_INFO_SIZE: usize = 28;

/// 文档「ShowScrollBar」的 wBar
pub const SB_HORZ: u32 = 0;
pub const SB_VERT: u32 = 1;
pub const SB_CTL: u32 = 2;
pub const SB_BOTH: u32 = 3;

/// 一条滚动条
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    pub min: i32,
    pub max: i32,
    pub page: u32,
    pub pos: i32,
    pub track: i32,
}

impl Default for Bar {
    /// 带滚动条样式建的窗口一开始的样子（`Window/scroll_fresh`）
    fn default() -> Bar {
        Bar { min: 0, max: 100, page: 0, pos: 0, track: 0 }
    }
}

/// 程序给的、要回去的 SCROLLINFO
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Info {
    pub mask: u32,
    pub min: i32,
    pub max: i32,
    pub page: u32,
    pub pos: i32,
    pub track: i32,
}

impl Info {
    /// 照内存里的 28 个字节读（cbSize、fMask、nMin、nMax、nPage、nPos、nTrackPos）；答结构大小和内容
    pub fn from_bytes(b: &[u8; SCROLL_INFO_SIZE]) -> (u32, Info) {
        let word = |i: usize| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        let info = Info {
            mask: word(1),
            min: word(2) as i32,
            max: word(3) as i32,
            page: word(4),
            pos: word(5) as i32,
            track: word(6) as i32,
        };
        (word(0), info)
    }
}

/// 结构大小认不认：整个的，或者没有最后的 nTrackPos（文档「SCROLLINFO」早先的大小）
pub fn size_ok(size: u32) -> bool {
    size as usize == SCROLL_INFO_SIZE || size as usize == SCROLL_INFO_SIZE - 4
}

impl Bar {
    /// 位置最大能到哪：max - 页 + 1，页是 0 的当 1
    fn top(&self) -> i32 {
        self.max.saturating_sub(self.page.max(1) as i32 - 1).max(self.min)
    }

    /// SetScrollInfo 的那一份：答设完以后的位置（带 SIF_RETURNPREV 的答以前的）
    pub fn set(&mut self, info: &Info) -> i32 {
        let before = self.pos;
        if info.mask & SIF_PAGE != 0 {
            self.page = info.page;
        }
        if info.mask & SIF_RANGE != 0 {
            self.min = info.min;
            self.max = info.max.max(info.min);
        }
        let range = (i64::from(self.max) - i64::from(self.min) + 1).min(i64::from(u32::MAX)) as u32;
        self.page = self.page.min(range);
        if info.mask & SIF_POS != 0 {
            self.pos = info.pos;
        }
        self.pos = self.pos.clamp(self.min, self.top());
        self.track = self.pos;
        if info.mask & SIF_RETURNPREV != 0 {
            before
        } else {
            self.pos
        }
    }

    /// 用不用得着：max 比 min 大、页不超过 max - min
    pub fn needed(&self) -> bool {
        self.max > self.min && i64::from(self.page) <= i64::from(self.max) - i64::from(self.min)
    }

    /// GetScrollInfo：照 `mask` 要的填（没要的原样）
    pub fn fill(&self, mask: u32, into: &mut Info) {
        if mask & SIF_RANGE != 0 {
            (into.min, into.max) = (self.min, self.max);
        }
        if mask & SIF_PAGE != 0 {
            into.page = self.page;
        }
        if mask & SIF_POS != 0 {
            into.pos = self.pos;
        }
        if mask & SIF_TRACKPOS != 0 {
            into.track = self.track;
        }
    }

    /// 画的时候滑块在哪：条长 `length`、两头的箭头按钮各 `arrow`、滑块最短 `least`，答滑块从条头算起的 (开始, 结束)。
    /// 两头按钮放不下的没有滑块（答 None）
    pub fn thumb(&self, length: i32, arrow: i32, least: i32) -> Option<(i32, i32)> {
        let track = length - 2 * arrow;
        if track <= least {
            return None;
        }
        let range = i64::from(self.max) - i64::from(self.min) + 1;
        let size = if self.page == 0 {
            least
        } else {
            ((i64::from(track) * i64::from(self.page) / range.max(1)) as i32).max(least).min(track)
        };
        let span = i64::from(self.top()) - i64::from(self.min);
        let offset = if span <= 0 {
            0
        } else {
            (i64::from(track - size) * (i64::from(self.pos) - i64::from(self.min)) / span) as i32
        };
        Some((arrow + offset, arrow + offset + size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(min: i32, max: i32, page: u32, pos: i32) -> Info {
        Info { mask: SIF_RANGE | SIF_PAGE | SIF_POS, min, max, page, pos, track: 0 }
    }

    /// 真 Windows 的 `Window/scroll_set` 到 `scroll_set_grows` 一道接一道
    #[test]
    fn a_bar_clamps_like_real_windows() {
        let mut bar = Bar::default();
        assert!(bar.needed(), "新建的范围 0～100、页 0：用得着");
        assert_eq!(bar.set(&all(0, 99, 10, 50)), 50);
        assert_eq!(bar.set(&Info { mask: SIF_POS, pos: 1000, ..Info::default() }), 90, "夹到 max - 页 + 1");
        assert_eq!(bar.set(&Info { mask: SIF_POS, pos: -5, ..Info::default() }), 0);
        assert_eq!(bar.set(&Info { mask: SIF_PAGE, page: 500, ..Info::default() }), 0);
        assert_eq!((bar.page, bar.needed()), (100, false), "页夹到范围那么大，用不着了");
        assert_eq!(bar.set(&Info { mask: SIF_RANGE, min: 50, max: 10, ..Info::default() }), 50);
        assert_eq!((bar.min, bar.max, bar.page, bar.pos), (50, 50, 1, 50), "max 比 min 小当一样，页跟着夹成 1");
        assert_eq!(bar.set(&all(0, 9, 10, 0)), 0);
        assert!(!bar.needed());
        assert_eq!(bar.set(&all(0, 199, 20, 30)), 30);
        assert!(bar.needed());
        assert_eq!(bar.track, 30, "拖动位置跟着位置");
    }

    /// SetScrollRange、SetScrollPos（`Window/scroll_pos`：范围 0～49、页 10，设 40 答以前的 20）
    #[test]
    fn the_old_functions_go_through_the_same_rules() {
        let mut bar = Bar::default();
        bar.set(&all(0, 99, 10, 20));
        bar.set(&Info { mask: SIF_RANGE, min: 0, max: 49, ..Info::default() });
        assert_eq!(bar.set(&Info { mask: SIF_POS | SIF_RETURNPREV, pos: 40, ..Info::default() }), 20);
        assert_eq!(bar.pos, 40);
        assert_eq!(bar.set(&Info { mask: SIF_POS, pos: 45, ..Info::default() }), 40, "最多 49 - 10 + 1");
    }

    /// GetScrollInfo 只填要的（`Window/scroll_get_pos_only`）；结构大小认整的和少 nTrackPos 的
    #[test]
    fn only_asked_fields_are_filled() {
        let bar = Bar { min: 1, max: 2, page: 3, pos: 4, track: 5 };
        let mut info = Info { mask: 0, min: 9, max: 9, page: 9, pos: 9, track: 9 };
        bar.fill(SIF_POS, &mut info);
        assert_eq!(info, Info { mask: 0, min: 9, max: 9, page: 9, pos: 4, track: 9 });
        assert!(size_ok(28) && size_ok(24) && !size_ok(32));
    }

    /// 滑块：页占范围的比例、最短、位置从头到尾
    #[test]
    fn the_thumb_follows_page_and_position() {
        let mut bar = Bar::default();
        bar.set(&all(0, 99, 10, 0));
        assert_eq!(bar.thumb(134, 17, 8), Some((17, 27)), "100 长的槽，一页占一成");
        bar.set(&Info { mask: SIF_POS, pos: 90, ..Info::default() });
        assert_eq!(bar.thumb(134, 17, 8), Some((107, 117)), "到底");
        bar.set(&all(0, 9999, 10, 0));
        assert_eq!(bar.thumb(134, 17, 8), Some((17, 25)), "太短的用最短");
        assert_eq!(bar.thumb(40, 17, 8), None, "放不下");
    }
}
