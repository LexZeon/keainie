// SPDX-License-Identifier: LGPL-2.1-or-later
//! 盯鼠标（文档「TrackMouseEvent」「TRACKMOUSEEVENT」「WM_MOUSELEAVE」「WM_MOUSEHOVER」「WM_NCMOUSELEAVE」「WM_NCMOUSEHOVER」）：
//! 每条线程盯一个窗口，放在消息队列里（[`crate::queue::Queue::hover`]）。只盯一次：说过离开、停住就不盯了，要再叫。
//! 答什么照真 Windows 2025 的 `Window/mo_track*`（`tools/nt-answers/w_more.h`）。

pub const TME_HOVER: u32 = 0x1;
pub const TME_LEAVE: u32 = 0x2;
pub const TME_NONCLIENT: u32 = 0x10;
pub const TME_QUERY: u32 = 0x4000_0000;
pub const TME_CANCEL: u32 = 0x8000_0000;
/// 文档「TrackMouseEvent」：停留时间用系统的
pub const HOVER_DEFAULT: u32 = u32::MAX;
/// 文档「SystemParametersInfo」的 SPI_GETMOUSEHOVERTIME、SPI_GETMOUSEHOVERWIDTH / HEIGHT：默认 400 毫秒、4 乘 4
pub const HOVER_TIME: u32 = 400;
const HOVER_SIZE: i32 = 4;

pub const WM_NCMOUSEHOVER: u32 = 0x02A0;
pub const WM_MOUSEHOVER: u32 = 0x02A1;
pub const WM_NCMOUSELEAVE: u32 = 0x02A2;
pub const WM_MOUSELEAVE: u32 = 0x02A3;

/// 鼠标消息此刻给谁：窗口、是不是在它的客户区里
pub type Under = Option<(u32, bool)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Track {
    window: u32,
    /// TME_HOVER、TME_LEAVE、TME_NONCLIENT
    flags: u32,
    /// 停多久（毫秒）
    time: u32,
    /// 从哪一点起算停住（屏幕坐标）、到什么时候（100 纳秒为单位）
    from: (i32, i32),
    due: u64,
}

impl Track {
    fn on(&self, under: Under) -> bool {
        under == Some((self.window, self.flags & TME_NONCLIENT == 0))
    }

    fn leave(&self) -> Option<(u32, u32)> {
        let message = if self.flags & TME_NONCLIENT != 0 { WM_NCMOUSELEAVE } else { WM_MOUSELEAVE };
        (self.flags & TME_LEAVE != 0).then_some((self.window, message))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hover {
    track: Option<Track>,
    /// 这条线程上一条取走的鼠标消息：给了哪个窗口、是不是在客户区里（[`Hover::landed`]）
    hit: Option<(u32, bool)>,
}

fn due(now: u64, time: u32) -> u64 {
    now + u64::from(time) * 10_000
}

impl Hover {
    /// 有没有在盯
    pub fn is_on(&self) -> bool {
        self.track.is_some()
    }

    /// 取走了一条给 `window` 的鼠标消息，它对 WM_NCHITTEST 答的是不是客户区。自己画标题栏的窗口整个都是客户区的矩形，
    /// 在标题栏上却答 HTCAPTION：在不在客户区里要照它答的（真 Windows 2025 的 `Window/wh_hover_both`）
    pub fn landed(&mut self, window: u32, inside: bool) {
        self.hit = Some((window, inside));
    }

    /// 鼠标上回在 `window` 上时是不是在客户区里；上回不在它上面答 None
    pub fn hit(&self, window: u32) -> Option<bool> {
        self.hit.filter(|h| h.0 == window).map(|h| h.1)
    }

    /// 开始盯 `window`（原来盯着同一个窗口同一块的，新旧要的合起来）。鼠标不在上面的马上说离开（`Window/mo_track` 的 leave、posted），
    /// 答要投递的（窗口、消息）
    pub fn start(
        &mut self,
        window: u32,
        flags: u32,
        time: u32,
        under: Under,
        at: (i32, i32),
        now: u64,
    ) -> Option<(u32, u32)> {
        let mut flags = flags & (TME_HOVER | TME_LEAVE | TME_NONCLIENT);
        if let Some(old) = self.track.filter(|t| t.window == window && (t.flags ^ flags) & TME_NONCLIENT == 0) {
            flags |= old.flags;
        }
        // 文档「TRACKMOUSEEVENT」的 dwHoverTime：HOVER_DEFAULT 是系统的；0 没有意义，也按系统的
        let time = if time == HOVER_DEFAULT || time == 0 { HOVER_TIME } else { time };
        let track = Track { window, flags, time, from: at, due: due(now, time) };
        self.track = track.on(under).then_some(track);
        if self.track.is_none() {
            return track.leave();
        }
        None
    }

    /// 文档「TrackMouseEvent」的 TME_CANCEL：不盯 `flags` 里的那几样了
    pub fn cancel(&mut self, window: u32, flags: u32) {
        let Some(track) = self.track.as_mut().filter(|t| t.window == window) else { return };
        if (track.flags ^ flags) & TME_NONCLIENT != 0 {
            return;
        }
        track.flags &= !(flags & (TME_HOVER | TME_LEAVE));
        if track.flags & (TME_HOVER | TME_LEAVE) == 0 {
            self.track = None;
        }
    }

    /// 文档「TrackMouseEvent」的 TME_QUERY：标志、窗口、停留时间；没盯着都是 0
    pub fn query(&self) -> (u32, u32, u32) {
        self.track.map_or((0, 0, 0), |t| (t.flags, t.window, t.time))
    }

    /// 光标到了 `at`、鼠标消息给 `under`：离开了的答要投递的，不盯了；挪出停留范围的重新算停留
    pub fn moved(&mut self, under: Under, at: (i32, i32), now: u64) -> Option<(u32, u32)> {
        let track = self.track.as_mut()?;
        if !track.on(under) {
            let gone = track.leave();
            self.track = None;
            return gone;
        }
        if (at.0 - track.from.0).abs() > HOVER_SIZE / 2 || (at.1 - track.from.1).abs() > HOVER_SIZE / 2 {
            track.from = at;
            track.due = due(now, track.time);
        }
        None
    }

    /// 停够了没有：够了答（窗口、消息），不再盯停留（离开的接着盯）
    pub fn rested(&mut self, now: u64) -> Option<(u32, u32)> {
        let track = self.track.as_mut().filter(|t| t.flags & TME_HOVER != 0 && t.due <= now)?;
        let message = if track.flags & TME_NONCLIENT != 0 { WM_NCMOUSEHOVER } else { WM_MOUSEHOVER };
        let found = (track.window, message);
        track.flags &= !TME_HOVER;
        if track.flags & TME_LEAVE == 0 {
            self.track = None;
        }
        Some(found)
    }

    /// 停留到点的时刻
    pub fn due(&self) -> Option<u64> {
        self.track.filter(|t| t.flags & TME_HOVER != 0).map(|t| t.due)
    }

    pub fn forget_window(&mut self, window: u32) {
        self.track = self.track.filter(|t| t.window != window);
        self.hit = self.hit.filter(|h| h.0 != window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: u32 = 0x1_0010;
    const MS: u64 = 10_000;

    #[test]
    fn leaving_is_said_once() {
        let mut h = Hover::default();
        assert_eq!(h.query(), (0, 0, 0));
        // 不在上面的马上说（真 Windows 2025 的 `Window/mo_track`）
        assert_eq!(h.start(W, TME_LEAVE, 0, None, (0, 0), 0), Some((W, WM_MOUSELEAVE)));
        assert_eq!(h.query(), (0, 0, 0));
        assert_eq!(h.start(W, TME_LEAVE, 0, Some((W, true)), (5, 5), 0), None);
        assert_eq!(h.moved(Some((W, true)), (50, 50), 0), None);
        assert_eq!(h.moved(Some((W, false)), (50, 1), 0), Some((W, WM_MOUSELEAVE)), "挪到标题栏上也是离开客户区");
        assert_eq!(h.moved(None, (500, 1), 0), None);
        h.start(W, TME_LEAVE | TME_NONCLIENT, 0, Some((W, false)), (5, 5), 0);
        assert_eq!(h.moved(Some((W, true)), (5, 5), 0), Some((W, WM_NCMOUSELEAVE)));
    }

    #[test]
    fn resting_needs_the_time_in_one_spot() {
        let mut h = Hover::default();
        let on = Some((W, true));
        h.start(W, TME_HOVER | TME_LEAVE, HOVER_DEFAULT, on, (10, 10), 0);
        assert_eq!(h.query(), (3, W, 400));
        assert_eq!(h.due(), Some(400 * MS));
        assert_eq!(h.moved(on, (12, 8), 100 * MS), None);
        assert_eq!(h.due(), Some(400 * MS), "4 乘 4 里动不算");
        h.moved(on, (13, 8), 200 * MS);
        assert_eq!(h.rested(599 * MS), None);
        assert_eq!(h.rested(600 * MS), Some((W, WM_MOUSEHOVER)));
        assert_eq!(h.query(), (2, W, 400), "停过了只剩离开");
        assert_eq!(h.rested(9999 * MS), None);
        assert_eq!(h.moved(None, (0, 0), 0), Some((W, WM_MOUSELEAVE)));
    }

    #[test]
    fn asking_again_adds_and_cancel_removes() {
        let mut h = Hover::default();
        let on = Some((W, true));
        h.start(W, TME_LEAVE, 0, on, (0, 0), 0);
        h.start(W, TME_HOVER, 30, on, (0, 0), 0);
        assert_eq!(h.query(), (3, W, 30));
        h.cancel(W + 1, TME_HOVER);
        h.cancel(W, TME_HOVER);
        assert_eq!(h.query().0, TME_LEAVE);
        h.cancel(W, TME_LEAVE);
        assert_eq!(h.query(), (0, 0, 0));
        h.start(W, TME_LEAVE, 0, on, (0, 0), 0);
        h.forget_window(W);
        assert_eq!(h.moved(None, (0, 0), 0), None);
    }

    #[test]
    fn where_the_mouse_landed_is_not_tracking() {
        let mut h = Hover::default();
        assert_eq!(h.hit(W), None);
        h.landed(W, false);
        assert_eq!((h.hit(W), h.hit(W + 1), h.is_on()), (Some(false), None, false));
        h.start(W, TME_LEAVE, 0, Some((W, true)), (0, 0), 0);
        assert!(h.is_on());
        h.forget_window(W + 1);
        assert_eq!(h.hit(W), Some(false));
        h.forget_window(W);
        assert_eq!((h.hit(W), h.is_on()), (None, false), "号码会再用：没了的窗口不记着");
    }
}
