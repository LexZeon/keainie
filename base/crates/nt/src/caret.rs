// SPDX-License-Identifier: LGPL-2.1-or-later
//! 插入符（文档「Carets」「CreateCaret」「ShowCaret」「HideCaret」「SetCaretPos」「GetCaretPos」「DestroyCaret」）：每条线程一个，
//! 放在消息队列里（[`crate::queue::Queue::caret`]）。答什么照真 Windows 2025 的 `Window/mo_caret*`（`tools/nt-answers/w_more.h`）。
//!
//! - 刚建的是藏着的，藏了几次要显示几次；已经显示着的再显示也答 TRUE。
//! - 位置是线程的，不是这一个插入符的：换一个、毁了，GetCaretPos 照样答原来的（`mo_caret` 的 replace、destroy）。
//! - 画法是把那块反色（`mo_caret_paint`：白底黑、红底青），再画一次就回来；所以这里只答「把哪块翻一遍」（[`Flip`]），
//!   画、擦是同一件事。
//! - 挪了、刚显示的马上亮着，从那一刻重新算闪；闪烁间隔是 INFINITE 的不闪（文档「SetCaretBlinkTime」）。

use crate::metrics::Rect;
use std::sync::Arc;

/// 插入符的样子（文档「CreateCaret」的 hBitmap）
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    /// 给 NULL：实心
    Solid,
    /// 给 1：灰的（隔一点翻一点）
    Gray,
    /// 位图：一行行的 0x00RRGGBB，和窗口上的异或
    Bitmap(Arc<Vec<u32>>),
}

/// 把窗口客户区的一块翻一遍（反色、异或）：画上去、擦掉都是它
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flip {
    pub window: u32,
    pub rect: Rect,
    pub look: Look,
}

/// 没有插入符时答的错误码（`Window/mo_caret_none`：四个都是 5）
pub const ERROR_ACCESS_DENIED: u32 = 5;
/// 文档「SetCaretBlinkTime」：不闪
const INFINITE: u32 = u32::MAX;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Caret {
    window: u32,
    width: i32,
    height: i32,
    look: Look,
    /// 藏了几层，0 是显示着
    hidden: u32,
    /// BeginPaint 藏的那一层还没放回来
    painting: bool,
    /// 此刻屏幕上亮着
    lit: bool,
    /// 下次翻的时刻（100 纳秒为单位）；None 是不闪
    due: Option<u64>,
}

/// 一条线程的插入符和它的位置
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carets {
    pos: (i32, i32),
    caret: Option<Caret>,
}

impl Carets {
    fn flip(&self) -> Option<Flip> {
        let c = self.caret.as_ref()?;
        let (x, y) = self.pos;
        let rect = Rect { left: x, top: y, right: x.saturating_add(c.width), bottom: y.saturating_add(c.height) };
        Some(Flip { window: c.window, rect, look: c.look.clone() })
    }

    /// 亮着的话灭掉：答要翻的那块
    fn put_out(&mut self) -> Option<Flip> {
        let flip = self.flip();
        let caret = self.caret.as_mut()?;
        std::mem::replace(&mut caret.lit, false).then_some(flip).flatten()
    }

    /// 没藏着的话点亮，从 `now` 起算下一次闪
    fn light(&mut self, now: u64, blink: u32) -> Option<Flip> {
        let flip = self.flip();
        let caret = self.caret.as_mut()?;
        if caret.hidden != 0 {
            caret.due = None;
            return None;
        }
        caret.due = (blink != INFINITE).then(|| now.saturating_add(u64::from(blink.max(1)) * 10_000));
        (!std::mem::replace(&mut caret.lit, true)).then_some(flip).flatten()
    }

    /// 文档「CreateCaret」：原来的毁掉（答要擦的那块），新的藏着，在原来的位置上
    pub fn create(&mut self, window: u32, width: i32, height: i32, look: Look) -> Option<Flip> {
        let old = self.put_out();
        self.caret = Some(Caret { window, width, height, look, hidden: 1, painting: false, lit: false, due: None });
        old
    }

    /// 文档「DestroyCaret」：没有答 Err
    pub fn destroy(&mut self) -> Result<Option<Flip>, u32> {
        let old = self.put_out();
        self.caret.take().map(|_| old).ok_or(ERROR_ACCESS_DENIED)
    }

    /// 窗口没了，插入符跟着没（不擦：画面也没了）
    pub fn forget_window(&mut self, window: u32) {
        if self.caret.as_ref().is_some_and(|c| c.window == window) {
            self.caret = None;
        }
    }

    /// ShowCaret、HideCaret 给的窗口对不对：0 是不管在哪个窗口。没有插入符 5；是别的窗口的答 FALSE、错误码不动（Err(None)）
    fn mine(&mut self, window: Option<u32>) -> Result<&mut Caret, Option<u32>> {
        let caret = self.caret.as_mut().ok_or(Some(ERROR_ACCESS_DENIED))?;
        match window {
            Some(window) if window != caret.window => Err(None),
            _ => Ok(caret),
        }
    }

    /// 文档「ShowCaret」
    pub fn show(&mut self, window: Option<u32>, now: u64, blink: u32) -> Result<Option<Flip>, Option<u32>> {
        let caret = self.mine(window)?;
        if caret.hidden == 0 {
            return Ok(None);
        }
        caret.hidden -= 1;
        Ok(self.light(now, blink))
    }

    /// 文档「HideCaret」：藏一层
    pub fn hide(&mut self, window: Option<u32>) -> Result<Option<Flip>, Option<u32>> {
        let caret = self.mine(window)?;
        caret.hidden = caret.hidden.saturating_add(1);
        caret.due = None;
        Ok(self.put_out())
    }

    /// 文档「SetCaretPos」：藏着也挪。答要翻的（原来的那块、新的那块）；没有插入符 Err
    pub fn place(&mut self, x: i32, y: i32, now: u64, blink: u32) -> Result<[Option<Flip>; 2], u32> {
        if self.caret.is_none() {
            return Err(ERROR_ACCESS_DENIED);
        }
        // 没挪的只重新算闪，不翻两遍
        if self.pos == (x, y) {
            return Ok([None, self.light(now, blink)]);
        }
        let old = self.put_out();
        self.pos = (x, y);
        Ok([old, self.light(now, blink)])
    }

    /// 文档「GetCaretPos」
    pub fn pos(&self) -> (i32, i32) {
        self.pos
    }

    /// 文档「BeginPaint」：要画的窗口上有插入符的先藏起来
    pub fn begin_paint(&mut self, window: u32) -> Option<Flip> {
        let caret = self.caret.as_mut().filter(|c| c.window == window && !c.painting)?;
        caret.painting = true;
        caret.hidden = caret.hidden.saturating_add(1);
        caret.due = None;
        self.put_out()
    }

    /// 文档「EndPaint」：BeginPaint 藏的放回来
    pub fn end_paint(&mut self, window: u32, now: u64, blink: u32) -> Option<Flip> {
        let caret = self.caret.as_mut().filter(|c| c.window == window && c.painting)?;
        caret.painting = false;
        caret.hidden = caret.hidden.saturating_sub(1);
        self.light(now, blink)
    }

    /// 「SetCaretBlinkTime」：恢复有限间隔时，原本不闪的没有到期时间。
    /// 改成常亮时让所属线程自己补画灭着的那一笔，不在改设置的线程上画。
    pub fn interval_changed(&mut self, now: u64, blink: u32) {
        if let Some(c) = self.caret.as_mut().filter(|c| c.hidden == 0) {
            c.due = if blink == INFINITE {
                (!c.lit).then_some(now)
            } else {
                Some(now.saturating_add(u64::from(blink.max(1)) * 10_000))
            };
        }
    }

    /// 到了该闪的时候：答要翻的那块，下一次从 `now` 算
    pub fn blink(&mut self, now: u64, blink: u32) -> Option<Flip> {
        let flip = self.flip();
        let caret = self.caret.as_mut().filter(|c| c.due.is_some_and(|due| due <= now))?;
        // 「GetCaretBlinkTime」：停闪时保留亮着的一笔，不能把最后一次灭当成常亮。
        if blink == INFINITE {
            return self.light(now, blink);
        }
        caret.lit = !caret.lit;
        caret.due = Some(now.saturating_add(u64::from(blink.max(1)) * 10_000));
        flip
    }

    /// 下一次闪的时刻
    pub fn due(&self) -> Option<u64> {
        self.caret.as_ref()?.due
    }

    /// GetGUIThreadInfo 答的：在哪个窗口、是不是显示着、那块矩形（客户区坐标）
    pub fn info(&self) -> Option<(u32, bool, Rect)> {
        let flip = self.flip()?;
        let shown = self.caret.as_ref()?.hidden == 0;
        Some((flip.window, shown, flip.rect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: u32 = 0x1_0010;

    fn rect(f: &Option<Flip>) -> Option<(i32, i32, i32, i32)> {
        f.as_ref().map(|f| (f.rect.left, f.rect.top, f.rect.right, f.rect.bottom))
    }

    /// 真 Windows 2025 的 `Window/mo_caret_none`、`mo_caret`
    #[test]
    fn counts_and_position_follow_windows() {
        let mut c = Carets::default();
        assert_eq!(c.destroy(), Err(5));
        assert_eq!(c.show(Some(W), 0, 500), Err(Some(5)));
        assert_eq!(c.hide(Some(W)), Err(Some(5)));
        assert_eq!(c.place(3, 4, 0, 500), Err(5));
        assert_eq!(c.pos(), (0, 0));
        assert_eq!(c.create(W, 2, 16, Look::Solid), None);
        assert_eq!(c.place(30, 40, 0, 500), Ok([None, None]), "刚建的藏着，挪了也不画");
        assert_eq!(
            c.info().map(|(w, shown, r)| (w, shown, r.left, r.top, r.right, r.bottom)),
            Some((W, false, 30, 40, 32, 56))
        );
        assert_eq!(rect(&c.show(Some(W), 0, 500).unwrap()), Some((30, 40, 32, 56)));
        assert_eq!(c.show(Some(W), 0, 500), Ok(None), "显示着的再显示");
        assert_eq!(c.show(Some(W + 1), 0, 500), Err(None), "别的窗口的，错误码不动");
        assert!(c.hide(None).unwrap().is_some());
        assert_eq!(c.hide(Some(W)), Ok(None));
        assert_eq!(c.show(None, 0, 500), Ok(None), "藏了两次，要显示两次");
        assert!(c.show(None, 0, 500).unwrap().is_some());
        // 换一个：原来亮着的要擦，位置留着
        assert_eq!(rect(&c.create(W + 1, 3, 10, Look::Gray)), Some((30, 40, 32, 56)));
        assert_eq!(c.pos(), (30, 40));
        assert_eq!(c.destroy(), Ok(None));
        assert_eq!(c.destroy(), Err(5));
        assert_eq!(c.pos(), (30, 40));
    }

    /// 文档「Carets」：一亮一灭；挪了马上亮着、重新算；间隔 INFINITE 不闪
    #[test]
    fn blinks_until_hidden() {
        let mut c = Carets::default();
        c.create(W, 1, 8, Look::Solid);
        assert_eq!((c.due(), c.blink(9_000_000, 500)), (None, None));
        assert!(c.show(None, 1000, 500).unwrap().is_some());
        assert_eq!(c.due(), Some(1000 + 5_000_000));
        assert_eq!(c.blink(5_000_999, 500), None);
        assert!(c.blink(5_001_000, 500).is_some(), "灭");
        let [old, new] = c.place(5, 0, 6_000_000, 500).unwrap();
        assert!(old.is_none() && new.is_some(), "灭着的时候挪：不用擦，新的地方亮");
        assert_eq!(c.due(), Some(11_000_000));
        let [old, new] = c.place(5, 0, 7_000_000, 500).unwrap();
        assert!(old.is_none() && new.is_none() && c.due() == Some(12_000_000));
        c.hide(None).unwrap();
        assert_eq!(c.due(), None);
        c.show(None, 0, u32::MAX).unwrap();
        assert_eq!(c.due(), None);
    }

    /// 「GetCaretBlinkTime」：间隔改成 INFINITE 后应该一直看得见，下一次到点不能反而灭掉。
    #[test]
    fn stop_blinking_while_lit() {
        let mut c = Carets::default();
        c.create(W, 1, 8, Look::Solid);
        assert!(matches!(c.show(None, 0, 530), Ok(Some(_))));
        assert_eq!(c.blink(5_300_000, INFINITE), None);
        assert_eq!(c.due(), None);
        assert!(matches!(c.hide(None), Ok(Some(_))));
    }

    /// 「SetCaretBlinkTime」：停闪后再给有限间隔，显示着的仍要能闪。
    #[test]
    fn resume_after_infinite() {
        let mut c = Carets::default();
        c.create(W, 1, 8, Look::Solid);
        assert!(matches!(c.show(None, 0, INFINITE), Ok(Some(_))));
        assert_eq!(c.due(), None);
        c.interval_changed(100, 530);
        assert!(c.blink(5_300_100, 530).is_some());
        c.interval_changed(6_000_000, INFINITE);
        assert!(c.blink(6_000_000, INFINITE).is_some());
        assert_eq!(c.due(), None);
        assert!(c.hide(None).is_ok());
        c.interval_changed(8_000_000, 530);
        assert_eq!(c.due(), None);
    }

    /// 文档「BeginPaint」「EndPaint」：画的时候藏着，画完放回来；中间程序自己藏了的不放
    #[test]
    fn painting_hides_it() {
        let mut c = Carets::default();
        c.create(W, 1, 8, Look::Solid);
        c.show(None, 0, 500).unwrap();
        assert_eq!(c.begin_paint(W + 1), None);
        assert!(c.begin_paint(W).is_some() && c.begin_paint(W).is_none());
        assert!(c.end_paint(W, 0, 500).is_some() && c.end_paint(W, 0, 500).is_none());
        c.begin_paint(W);
        c.hide(None).unwrap();
        assert_eq!(c.end_paint(W, 0, 500), None);
        assert!(c.show(None, 0, 500).unwrap().is_some());
        c.forget_window(W);
        assert_eq!(c.info(), None);
    }
}
