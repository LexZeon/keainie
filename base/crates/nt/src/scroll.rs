// SPDX-License-Identifier: LGPL-2.1-or-later
//! 窗口自己的滚动条（WS_VSCROLL、WS_HSCROLL；文档「SetScrollInfo」「GetScrollInfo」「SCROLLINFO」「ShowScrollBar」，里程碑 M2）。
//! 每条记范围、页大小、位置；怎么夹、什么时候自己显示和藏起来，照真 Windows 2022、2025 的 `Window/scroll_*`
//! （`tools/nt-answers/w_scroll.h`）：
//! - 带滚动条样式建的窗口两条都有，范围 0～100、页 0、位置 0（`scroll_fresh`、`scroll_fresh_horz`）；没有的问它答 1447
//!   （`scroll_fresh_plain`），设过一次以后就有了（`scroll_set_plain_horz_fits`）；
//! - 先设页、范围（max 比 min 小的当和 min 一样，`scroll_set_range_backwards`），页夹到范围那么大（`scroll_set_page_big`），
//!   再设位置，位置夹在 min 到 max - 页 + 1 之间（页是 0 的当 1，`scroll_set_pos_high`、`scroll_pos`）；拖动位置跟着位置；
//! - 用得着（max 比 min 大、页不超过 max - min）就显示，用不着就藏起来；带 SIF_DISABLENOSCROLL 的用不着也不藏（`scroll_set_disable`）；
//!   范围和页都没变的不动它，程序自己用 ShowScrollBar 显示、藏起来的留着（`kept_*`，`tools/nt-answers/w_kept.h`，见 [`after_set`]）。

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

/// 文档「EnableScrollBar」的 wArrows
pub const ESB_DISABLE_LTUP: u32 = 1;
pub const ESB_DISABLE_RTDN: u32 = 2;
pub const ESB_DISABLE_BOTH: u32 = 3;
/// 文档「WM_VSCROLL」的 LOWORD(wParam)
pub const SB_THUMBPOSITION: u32 = 4;
pub const SB_THUMBTRACK: u32 = 5;
pub const SB_TOP: u32 = 6;
pub const SB_BOTTOM: u32 = 7;
pub const SB_ENDSCROLL: u32 = 8;
/// 按住箭头、槽不放：头一回停多久、以后隔多久再来一次（毫秒）。真 Windows 的 `Window/ba_hold_*`：按住 350 毫秒 1 次、650 毫秒 5 次、
/// 1050 毫秒 12 次（计时器一格 15.6 毫秒，50 毫秒的到 62.4 才响）
pub const HOLD_FIRST: u64 = 400;
pub const HOLD_AGAIN: u64 = 62;

/// 一条滚动条
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    pub min: i32,
    pub max: i32,
    pub page: u32,
    pub pos: i32,
    pub track: i32,
    /// 禁用了哪头（ESB_DISABLE_*，EnableScrollBar）
    pub disabled: u32,
}

impl Bar {
    /// 滚动条控件刚建好的样子（`Window/ba_ctl_fresh`：范围 0～0）
    pub const CONTROL: Bar = Bar { min: 0, max: 0, page: 0, pos: 0, track: 0, disabled: 0 };
}

impl Default for Bar {
    /// 带滚动条样式建的窗口一开始的样子（`Window/scroll_fresh`）
    fn default() -> Bar {
        Bar { min: 0, max: 100, page: 0, pos: 0, track: 0, disabled: 0 }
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

/// SetScrollInfo 设完以后，窗口样式里那一位怎么办
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterSet {
    /// 不动
    Keep,
    /// 显示出来，照边框变了重摆
    Show,
    /// 只加上样式那一位，不重摆、不发消息
    ShowLater,
    /// 藏起来，照边框变了重摆
    Hide,
}

/// 设完（`before` 变成了 `after`）那一位怎么办，`shown` 是样式里现在有没有。照真 Windows 2025 的 `Window/kept_*`：
/// - 范围、页夹过以后和以前一样的不动，只有位置变了也不动（`kept_fits_same`、`_pos`、`_page_clamped`，`kept_needed_same`、`_pos`、
///   `_page`，`kept_b_range`、`_nothing`）。树控件在 WM_SIZE 里先设再 ShowScrollBar，每次都藏、都显示就没完没了；
/// - 给了范围、min 和 max 一样的除外，没变也藏（`kept_b_zero_same`、`_zero_all`，只给页的 `kept_b_zero_page` 不藏）；
/// - 带 SIF_DISABLENOSCROLL 的用不着也不藏（`kept_gray`），该显示的只加上样式那一位、客户区不变（`kept_b_gray_needed`）。
pub fn after_set(before: &Bar, after: &Bar, info: &Info, shown: bool) -> AfterSet {
    let changed = (before.min, before.max, before.page) != (after.min, after.max, after.page);
    let emptied = info.mask & SIF_RANGE != 0 && after.min == after.max;
    let gray = info.mask & SIF_DISABLENOSCROLL != 0;
    if !changed && !emptied {
        return AfterSet::Keep;
    }
    match (after.needed(), shown) {
        (true, false) if gray => AfterSet::ShowLater,
        (true, false) => AfterSet::Show,
        (false, true) if !gray => AfterSet::Hide,
        _ => AfterSet::Keep,
    }
}

/// 结构大小认不认：整个的，或者没有最后的 nTrackPos（文档「SCROLLINFO」早先的大小）
pub fn size_ok(size: u32) -> bool {
    size as usize == SCROLL_INFO_SIZE || size as usize == SCROLL_INFO_SIZE - 4
}

impl Bar {
    /// 微软 SetScrollInfo、SCROLLINFO：页是 UINT，位置是 int。先在无符号数里
    /// 扣掉一格，再算最后一页的位置。跨零的范围能放下大于 i32::MAX 的页。
    fn top(&self) -> i32 {
        (i64::from(self.max) - i64::from(self.page.saturating_sub(1))).max(i64::from(self.min)) as i32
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
        // 差得 32 位装不下的，真机绕过来再取绝对值（farpos.c 的 bar_0_*、bar_1_*）
        self.page = self.page.min(self.max.wrapping_sub(self.min).unsigned_abs().saturating_add(1));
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

    /// 条长 `length`（竖的是高、横的是宽）时两头的箭头、滑块摆在哪（真 Windows 的 `Window/ba_thumb_*`、`ba_short_*`、`mo_sbinfo_*`）：
    /// - 箭头 17 长，放不下的各占一半；中间是槽；
    /// - 滑块长是槽长乘 页 / (max - min + 1)，四舍五入，最短 8；页是 0 的固定 17（SM_CYVTHUMB）；
    /// - 滑块开始是箭头后面 (槽长 - 滑块长) 乘 (位置 - min) / (最大的位置 - min)，四舍五入；没地方动的在箭头前面 1 个像素
    ///   （`ba_noscroll` 的 16；这时本来也不画）。条太短的照样算，滑块会压着箭头
    pub fn layout(&self, length: i32) -> Layout {
        let arrow = ARROW.min(length / 2);
        let track = length - 2 * arrow;
        // 范围 32 位装不下的没有滑块（farpos.c 的 bar_0_*、bar_1_*）
        if self.max.checked_sub(self.min).is_none() {
            return Layout { length, arrow, start: 0, end: 0 };
        }
        let range = i64::from(self.max) - i64::from(self.min) + 1;
        let size = if self.page == 0 {
            ARROW
        } else {
            (rounded(i64::from(track), i64::from(self.page), range) as i32).max(LEAST_THUMB)
        };
        let start = arrow + rounded(i64::from(track - size), self.offset(), self.span()) as i32;
        Layout { length, arrow, start, end: start + size }
    }

    /// 位置离 min 多远
    fn offset(&self) -> i64 {
        i64::from(self.pos) - i64::from(self.min)
    }

    /// 位置能动多远
    fn span(&self) -> i64 {
        i64::from(self.top()) - i64::from(self.min)
    }

    /// 滑块从 `layout` 那里拖了 `moved` 个像素，位置该是多少（`ba_drag`：从 30 拖 20、40 个像素是 42、54）
    pub fn dragged(&self, layout: &Layout, moved: i32) -> i32 {
        // Window/ba_v_thumb_click：原地按下松开仍是原位置。长文档里一格像素
        // 对应许多位置，把没动过的滑块从像素倒算一次就会跳行。
        if moved == 0 {
            return self.pos;
        }
        let room = i64::from(layout.room());
        if room <= 0 {
            return self.min;
        }
        // SCROLLINFO 的 nMin、nMax 都有符号，两者的差却不一定放得进 i32。
        let at = (i64::from(layout.start - layout.arrow) + i64::from(moved)).clamp(0, room);
        (i64::from(self.min) + rounded(at, self.span(), room)) as i32
    }

    /// `part` 能不能按：两头都禁用的整条不能按；只禁用一头的只有那个箭头不能按（`ba_disabled_*`）
    pub fn usable(&self, part: Part) -> bool {
        self.disabled & ESB_DISABLE_BOTH != ESB_DISABLE_BOTH
            && match part {
                Part::Back => self.disabled & ESB_DISABLE_LTUP == 0,
                Part::Forward => self.disabled & ESB_DISABLE_RTDN == 0,
                _ => true,
            }
    }

    /// SCROLLBARINFO 的 6 格状态：整条、往回的箭头、滑块前面的槽、滑块、后面的槽、往前的箭头（文档「SCROLLBARINFO」）。
    /// 滑块顶到头的那边槽没有了（STATE_SYSTEM_INVISIBLE，看的是像素：`ba_thumb_2` 位置还差 1 也算顶到了）；禁用的箭头连那边的槽是 STATE_SYSTEM_UNAVAILABLE，两头都禁用的整条也是
    /// （`mo_sbenable`、`ba_noscroll`）；按住的那一格是 STATE_SYSTEM_PRESSED
    pub fn states(&self, layout: &Layout, pressed: Option<Part>) -> [u32; 6] {
        const UNAVAILABLE: u32 = 1;
        const PRESSED: u32 = 8;
        const INVISIBLE: u32 = 0x8000;
        let (back, forward) = (self.disabled & ESB_DISABLE_LTUP != 0, self.disabled & ESB_DISABLE_RTDN != 0);
        let off = |on: bool| if on { UNAVAILABLE } else { 0 };
        let gone = |on: bool| if on { INVISIBLE } else { 0 };
        let (at_start, at_end) = (layout.start == layout.arrow, layout.end == layout.length - layout.arrow);
        let mut states =
            [off(back && forward), off(back), off(back) | gone(at_start), 0, off(forward) | gone(at_end), off(forward)];
        let part = match pressed {
            Some(Part::Back) => 1,
            Some(Part::PageBack) => 2,
            Some(Part::Thumb) => 3,
            Some(Part::PageForward) => 4,
            Some(Part::Forward) => 5,
            None => return states,
        };
        states[part] |= PRESSED;
        states
    }
}

/// a 乘 b 除以 c，四舍五入（文档「MulDiv」：c 是 0 的答 -1）
fn rounded(a: i64, b: i64, c: i64) -> i64 {
    if c == 0 {
        return -1;
    }
    let product = i128::from(a) * i128::from(b);
    let half = i128::from(c.abs()) / 2;
    let up = if (product < 0) == (c < 0) {
        product + half * i128::from(c.signum())
    } else {
        product - half * i128::from(c.signum())
    };
    (up / i128::from(c)) as i64
}

/// 箭头按钮、页是 0 时的滑块多长（SM_CYVSCROLL、SM_CXHSCROLL、SM_CYVTHUMB、SM_CXHTHUMB 都是 17，`ba_metrics`）
const ARROW: i32 = 17;
/// 滑块最短多长
const LEAST_THUMB: i32 = 8;

/// 滚动条上的一格：往回（上、左）的箭头、滑块前面的槽、滑块、后面的槽、往前（下、右）的箭头
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Back,
    PageBack,
    Thumb,
    PageForward,
    Forward,
}

impl Part {
    /// WM_VSCROLL、WM_HSCROLL 的种类（SB_LINEUP、SB_PAGEUP……）；滑块的另算
    pub fn code(self) -> u32 {
        match self {
            Part::Back => 0,
            Part::Forward => 1,
            Part::PageBack => 2,
            Part::PageForward => 3,
            Part::Thumb => SB_THUMBTRACK,
        }
    }
}

/// 一条滚动条上各格摆在哪（从条头算起）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub length: i32,
    pub arrow: i32,
    pub start: i32,
    pub end: i32,
}

impl Layout {
    /// 滑块能动几个像素
    fn room(&self) -> i32 {
        self.length - 2 * self.arrow - (self.end - self.start)
    }

    /// 槽里画不画得下滑块
    pub fn shows_thumb(&self) -> bool {
        self.room() >= 0
    }

    /// 离条头 `at` 的那一点在哪一格；不在条上答 None
    pub fn part(&self, at: i32) -> Option<Part> {
        Some(match at {
            at if at < 0 || at >= self.length => return None,
            at if at < self.arrow => Part::Back,
            at if at >= self.length - self.arrow => Part::Forward,
            at if at < self.start => Part::PageBack,
            at if at < self.end => Part::Thumb,
            _ => Part::PageForward,
        })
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

    /// 真 Windows 2025 的 farpos.c（bar_0_*、bar_2_*）：范围 32 位装不下的，页照绕回来的量夹，没有滑块
    #[test]
    fn a_range_too_wide_has_no_thumb() {
        let mut bar = Bar::default();
        assert_eq!(bar.set(&all(i32::MIN, i32::MAX, 0x8000_0000, 5)), 5);
        assert_eq!((bar.page, bar.layout(200).start, bar.layout(200).end), (2, 0, 0));
        bar.set(&all(-32769, 0x800_0000, u32::MAX, 0));
        assert_eq!(bar.page, 134_250_498);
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
        let bar = Bar { min: 1, max: 2, page: 3, pos: 4, track: 5, disabled: 0 };
        let mut info = Info { mask: 0, min: 9, max: 9, page: 9, pos: 9, track: 9 };
        bar.fill(SIF_POS, &mut info);
        assert_eq!(info, Info { mask: 0, min: 9, max: 9, page: 9, pos: 4, track: 9 });
        assert!(size_ok(28) && size_ok(24) && !size_ok(32));
    }

    /// 真 Windows 的 `Window/ba_thumb_*`（条长 204：范围、页、位置 → 滑块从哪到哪）
    #[test]
    fn the_thumb_follows_page_and_position() {
        let cases = [
            ((0, 1000, 1, 0), (17, 25)),
            ((0, 1000, 50, 0), (17, 25)),
            ((0, 1000, 50, 950), (179, 187)),
            ((0, 1000, 50, 951), (179, 187)),
            ((0, 1000, 500, 123), (38, 123)),
            ((0, 9999, 10, 5000), (98, 106)),
            ((0, 9, 9, 1), (34, 187)),
            ((0, 9, 5, 2), (51, 136)),
            ((-50, 50, 10, 0), (101, 118)),
            ((0, 1000, 0, 500), (94, 111)),
            ((0, 2, 0, 1), (94, 111)),
            ((0, 37, 7, 13), (75, 106)),
            ((0, 1000, 60, 700), (136, 146)),
            ((0, 1000, 70, 333), (74, 86)),
            ((0, 100, 20, 30), (67, 101)),
        ];
        for ((min, max, page, pos), (start, end)) in cases {
            let mut bar = Bar::default();
            bar.set(&all(min, max, page, pos));
            assert_eq!(bar.layout(204), Layout { length: 204, arrow: 17, start, end }, "{min} {max} {page} {pos}");
        }
        // `ba_short_*`：太短的条
        let mut bar = Bar::default();
        bar.set(&all(0, 100, 20, 30));
        for (length, arrow, start) in [(54, 17, 21), (44, 17, 18), (34, 17, 14), (24, 12, 9), (14, 7, 4), (4, 2, -1)] {
            assert_eq!(bar.layout(length), Layout { length, arrow, start, end: start + 8 });
        }
        assert!(bar.layout(44).shows_thumb() && !bar.layout(34).shows_thumb());
        bar.set(&all(0, 10, 20, 0));
        assert_eq!(
            bar.layout(204),
            Layout { length: 204, arrow: 17, start: 16, end: 186 },
            "用不着的（`ba_noscroll`）"
        );
    }

    /// 微软 SCROLLINFO、SetScrollInfo：页是 UINT。最后一页从 max - (page - 1) 开始。范围装不下的见 `a_range_too_wide_has_no_thumb`
    #[test]
    fn large_pages_keep_the_last_position_in_range() {
        let mut bar = Bar::default();
        for (min, max, page, last) in [
            (0, i32::MAX, 0x8000_0000, 0),
            (i32::MIN, -1, 0x8000_0000, i32::MIN),
            (-100, i32::MAX - 100, 0, i32::MAX - 100),
        ] {
            assert_eq!(bar.set(&all(min, max, page, max)), last);
            assert_eq!((bar.track, bar.page, bar.needed()), (last, page, last > min));
            assert_eq!(bar.layout(204).end, if last > min { 187 } else { 186 });
        }
    }

    /// Window/ba_v_thumb_click：只按住再松开，不从同一像素代表的一批行中另选一行。
    #[test]
    fn clicking_a_thumb_keeps_the_exact_position() {
        let mut bar = Bar::default();
        for pos in [1, 765432, 999999, 1999950] {
            bar.set(&all(0, 2000000, 50, pos));
            let layout = bar.layout(240);
            assert_eq!(bar.dragged(&layout, 0), pos);
            assert!(bar.dragged(&layout, -1) <= pos && bar.dragged(&layout, 1) >= pos);
        }
    }

    /// 真机 Window/ba_drag 的两头和中间，按 SCROLLINFO 的有符号位置扩大范围。
    #[test]
    fn dragging_across_zero_does_not_wrap() {
        let mut bar = Bar::default();
        const HALF: i32 = 1 << 30;
        bar.set(&all(-HALF, HALF - 1, 1, -HALF));
        let layout = bar.layout(204);
        assert_eq!(bar.dragged(&layout, 81), 0);
        assert_eq!(bar.dragged(&layout, 162), HALF - 1);
        for page in [0, 1, 65537, 0x3fff_ffff, 0x4000_0000, 0x7fff_ffff] {
            bar.set(&all(-HALF, HALF - 1, page, 0));
            let layout = bar.layout(1024);
            if layout.room() > 0 {
                let mut previous = bar.min;
                for delta in -1024..=1024 {
                    let pos = bar.dragged(&layout, delta);
                    assert!((previous..=bar.top()).contains(&pos));
                    previous = pos;
                }
                assert_eq!(previous, bar.top());
                assert_eq!(bar.dragged(&layout, i32::MIN), bar.min);
                assert_eq!(bar.dragged(&layout, i32::MAX), bar.top());
            }
        }
    }

    /// 拖滑块（`Window/ba_drag*`）：从 30 往下 20、40、50、30 个像素，过头的停在两头
    #[test]
    fn dragging_scales_with_the_free_track() {
        let mut bar = Bar::default();
        bar.set(&all(0, 100, 20, 30));
        let layout = bar.layout(204);
        for (moved, pos) in [(0, 30), (20, 42), (40, 54), (30, 48), (105, 81), (-60, 0)] {
            assert_eq!(bar.dragged(&layout, moved), pos, "{moved}");
        }
    }

    /// 点在哪一格、禁用的格（`Window/ba_disabled_*`、`mo_sbinfo_*`、`mo_sbenable`）
    #[test]
    fn parts_and_their_states() {
        let mut bar = Bar::default();
        bar.set(&all(0, 100, 20, 30));
        let layout = bar.layout(204);
        let at = |y| layout.part(y);
        assert_eq!([at(-1), at(0), at(16), at(17)], [None, Some(Part::Back), Some(Part::Back), Some(Part::PageBack)]);
        assert_eq!(
            [at(66), at(67), at(100), at(101)],
            [Part::PageBack, Part::Thumb, Part::Thumb, Part::PageForward].map(Some)
        );
        assert_eq!(
            [at(186), at(187), at(203), at(204)],
            [Some(Part::PageForward), Some(Part::Forward), Some(Part::Forward), None]
        );
        assert_eq!(bar.states(&layout, None), [0; 6]);
        bar.disabled = ESB_DISABLE_RTDN;
        assert!(!bar.usable(Part::Forward) && bar.usable(Part::Back) && bar.usable(Part::PageForward));
        bar.disabled = ESB_DISABLE_BOTH;
        assert!(![Part::Back, Part::PageBack, Part::Thumb, Part::PageForward, Part::Forward]
            .iter()
            .any(|&p| bar.usable(p)));
        bar.pos = 0;
        assert_eq!(bar.states(&bar.layout(204), None), [1, 1, 0x8001, 0, 1, 1], "`mo_sbenable`：横的，位置在头上");
        bar.disabled = 0;
        bar.pos = 81;
        assert_eq!(bar.states(&bar.layout(204), Some(Part::Thumb)), [0, 0, 0, 8, 0x8000, 0]);
        bar.set(&all(0, 1000, 50, 950));
        assert_eq!(bar.states(&bar.layout(204), None), [0, 0, 0, 0, 0x8000, 0], "`ba_thumb_2`");
        bar.set(&all(0, 10, 20, 0));
        bar.disabled = ESB_DISABLE_BOTH;
        assert_eq!(bar.states(&bar.layout(204), None), [1, 1, 1, 0, 1, 1], "`ba_noscroll`");
    }

    /// 设完藏不藏、显不显示：真 Windows 2025 的 `Window/kept_*`
    #[test]
    fn setting_the_same_numbers_leaves_the_bar_as_the_program_put_it() {
        use AfterSet::*;
        let all = SIF_RANGE | SIF_PAGE | SIF_POS;
        let gray = SIF_RANGE | SIF_PAGE | SIF_DISABLENOSCROLL;
        let bar = |max, page| Bar { min: 0, max, page, ..Bar::default() };
        let set = |mask, max, page, pos| Info { mask, max, page, pos, ..Info::default() };
        for (name, mut now, info, shown, want) in [
            ("kept_fits_same", bar(2, 3), set(all, 2, 3, 0), true, Keep),
            ("kept_fits_pos", bar(2, 3), set(SIF_POS, 0, 0, 1), true, Keep),
            ("kept_fits_page_clamped", bar(2, 3), set(SIF_PAGE, 0, 7, 0), true, Keep),
            ("kept_fits_page_small", bar(2, 3), set(SIF_RANGE | SIF_PAGE, 1, 2, 0), true, Hide),
            ("kept_needed", bar(0, 1), set(all, 99, 10, 5), false, Show),
            ("kept_needed_same", bar(99, 10), set(all, 99, 10, 5), false, Keep),
            ("kept_needed_pos", bar(99, 10), set(SIF_POS, 0, 0, 6), false, Keep),
            ("kept_needed_page_other", bar(99, 10), set(SIF_PAGE, 0, 11, 0), false, Show),
            ("kept_b_range", bar(99, 10), set(SIF_RANGE, 99, 0, 0), false, Keep),
            ("kept_b_range_other", bar(99, 10), set(SIF_RANGE, 98, 0, 0), false, Show),
            ("kept_b_zero", bar(98, 10), set(SIF_RANGE, 0, 0, 0), true, Hide),
            ("kept_b_zero_same", bar(0, 1), set(SIF_RANGE, 0, 0, 0), true, Hide),
            ("kept_b_zero_all", bar(0, 1), set(all, 0, 1, 0), true, Hide),
            ("kept_b_zero_page", bar(0, 1), set(SIF_PAGE, 0, 1, 0), true, Keep),
            ("kept_b_gray", bar(0, 1), set(gray, 9, 10, 0), true, Keep),
            ("kept_b_gray_same", bar(9, 10), set(SIF_RANGE | SIF_PAGE, 9, 10, 0), true, Keep),
            ("kept_gray_hidden_other", bar(9, 10), set(gray, 8, 9, 0), false, Keep),
            ("kept_b_gray_needed", bar(9, 10), set(gray, 20, 10, 0), false, ShowLater),
            ("kept_b_nothing", bar(20, 10), set(0, 0, 0, 0), false, Keep),
            ("kept_b_flag_only", bar(20, 10), set(SIF_DISABLENOSCROLL, 0, 0, 0), false, Keep),
        ] {
            let before = now;
            now.set(&info);
            assert_eq!(after_set(&before, &now, &info, shown), want, "{name}");
        }
    }
}
