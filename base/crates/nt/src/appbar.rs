// SPDX-License-Identifier: LGPL-2.1-or-later
//! 任务栏和停靠在屏幕边上的条：谁让谁、工作区剩多少，和 shell32 的 `SHAppBarMessage` 之间怎么传。
//! 走 `NtPowerInformation`，号是底座自己的，真 Windows 没有；两种位数的程序交来的一样宽。
//! 规矩照文档「SHAppBarMessage」「Using Application Desktop Toolbars」和真 Windows 的答案
//! （`tools/nt-answers/twenty/appbar.c`）。

use crate::metrics::Rect;

/// `NtPowerInformation` 的号
pub const NUMBER: u32 = 0x4b41_5050;
/// [`Ask`] 多大，交回去的一样大（头四个字节换成答案）
pub const ASKED: usize = 40;

pub const ABM_NEW: u32 = 0;
pub const ABM_REMOVE: u32 = 1;
pub const ABM_QUERYPOS: u32 = 2;
pub const ABM_SETPOS: u32 = 3;
pub const ABM_GETSTATE: u32 = 4;
pub const ABM_GETTASKBARPOS: u32 = 5;
pub const ABM_ACTIVATE: u32 = 6;
pub const ABM_GETAUTOHIDEBAR: u32 = 7;
pub const ABM_SETAUTOHIDEBAR: u32 = 8;
pub const ABM_WINDOWPOSCHANGED: u32 = 9;
pub const ABM_SETSTATE: u32 = 10;
pub const ABM_GETAUTOHIDEBAREX: u32 = 11;
pub const ABM_SETAUTOHIDEBAREX: u32 = 12;
/// 投给条的通知（`wParam`）：别的条挪过，再问一遍自己该在哪
pub const ABN_POSCHANGED: u64 = 1;

pub const LEFT: u32 = 0;
pub const TOP: u32 = 1;
pub const RIGHT: u32 = 2;
pub const BOTTOM: u32 = 3;

/// 最多几条、几条自动藏的，多出来的登记不上
pub const BARS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Ask {
    pub what: u32,
    pub hwnd: u32,
    pub callback: u32,
    pub edge: u32,
    pub rect: Rect,
    pub param: u64,
}

pub fn read(bytes: &[u8; ASKED]) -> Ask {
    let word = |n: usize| u32::from_le_bytes(std::array::from_fn(|i| bytes[n * 4 + i]));
    Ask {
        what: word(0),
        hwnd: word(1),
        callback: word(2),
        edge: word(3),
        rect: Rect { left: word(4) as i32, top: word(5) as i32, right: word(6) as i32, bottom: word(7) as i32 },
        param: u64::from(word(8)) | u64::from(word(9)) << 32,
    }
}

pub fn written(answer: u32, ask: &Ask) -> [u8; ASKED] {
    let r = ask.rect;
    let words =
        [answer, ask.hwnd, ask.callback, ask.edge, r.left as u32, r.top as u32, r.right as u32, r.bottom as u32];
    let mut out = [0; ASKED];
    for (to, from) in out.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *to = from.to_le_bytes();
    }
    out[32..].copy_from_slice(&ask.param.to_le_bytes());
    out
}

/// 登记了的一条。`edge` 是 None 的还没说停在哪
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Bar {
    pub hwnd: u32,
    pub callback: u32,
    /// 哪个进程登记的，底座自己记
    pub process: u32,
    pub edge: Option<u32>,
    pub rect: Rect,
}

/// 占着 `edge` 这条边的条把 `rect` 推开：只挪靠着它的那一边，别的三边不动
fn push(rect: &mut Rect, edge: u32, bar: Rect) {
    match edge {
        LEFT => rect.left = rect.left.max(bar.right),
        TOP => rect.top = rect.top.max(bar.bottom),
        RIGHT => rect.right = rect.right.min(bar.left),
        BOTTOM => rect.bottom = rect.bottom.min(bar.top),
        _ => {}
    }
}

/// 想停在 `edge` 边上 `rect` 那里的条 `hwnd` 该停在哪。系统的任务栏（屏幕里工作区以外的那几边）谁都让；
/// 左右的让上下的，不管谁先来；上下的不让左右的；同是上下、同是左右的让先登记的。没登记过的只让任务栏
pub fn placed(bars: &[Bar], hwnd: u32, edge: u32, rect: Rect, screen: Rect, work: Rect) -> Rect {
    let mut out = rect;
    // 没有超出屏幕的那一边不夹：真机把 (-100,-50) 到 (20,2000) 只在底边夹到工作区（`query outside at the left`）
    for (edge, taken) in [
        (LEFT, work.left > screen.left),
        (TOP, work.top > screen.top),
        (RIGHT, work.right < screen.right),
        (BOTTOM, work.bottom < screen.bottom),
    ] {
        if taken {
            let bar = Rect { left: work.right, top: work.bottom, right: work.left, bottom: work.top };
            push(&mut out, edge, bar);
        }
    }
    let Some(me) = bars.iter().position(|b| b.hwnd == hwnd) else { return out };
    let sideways = |edge: u32| edge == LEFT || edge == RIGHT;
    for (n, bar) in bars.iter().enumerate() {
        let Some(theirs) = bar.edge.filter(|_| n != me && edge <= BOTTOM) else { continue };
        let first = if sideways(theirs) == sideways(edge) { n < me } else { sideways(edge) };
        if first {
            push(&mut out, theirs, bar.rect);
        }
    }
    out
}

/// 工作区让开停着的条
pub fn work(bars: &[Bar], work: Rect) -> Rect {
    let mut out = work;
    for bar in bars {
        if let Some(edge) = bar.edge {
            push(&mut out, edge, bar.rect);
        }
    }
    // 条把屏幕占满了也不交一块倒过来的
    out.right = out.right.max(out.left);
    out.bottom = out.bottom.max(out.top);
    out
}

/// 任务栏在哪条边、占哪一块：Mac 上托盘图标在菜单栏里，有菜单栏就说它；没有的说程序坞；都没有的当上边一条没有高的
pub fn taskbar(screen: Rect, work: Rect) -> (u32, Rect) {
    if work.top > screen.top {
        (TOP, Rect { bottom: work.top, ..screen })
    } else if work.bottom < screen.bottom {
        (BOTTOM, Rect { top: work.bottom, ..screen })
    } else if work.left > screen.left {
        (LEFT, Rect { right: work.left, ..screen })
    } else if work.right < screen.right {
        (RIGHT, Rect { left: work.right, ..screen })
    } else {
        (TOP, Rect { bottom: screen.top, ..screen })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { left: 0, top: 0, right: 1024, bottom: 768 };
    const WORK: Rect = Rect { bottom: 720, ..SCREEN };

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    fn bar(hwnd: u32, edge: u32, rect: Rect) -> Bar {
        Bar { hwnd, edge: Some(edge), rect, ..Bar::default() }
    }

    // appbar.c 的 dock 段
    #[test]
    fn everybody_leaves_the_taskbar_alone() {
        let mine = [Bar { hwnd: 7, ..Bar::default() }];
        let ask = |edge, r| placed(&mine, 7, edge, r, SCREEN, WORK);
        assert_eq!(ask(LEFT, rect(0, 0, 50, 768)), rect(0, 0, 50, 720));
        assert_eq!(ask(TOP, rect(0, 0, 1024, 50)), rect(0, 0, 1024, 50));
        assert_eq!(ask(BOTTOM, rect(0, 718, 1024, 768)), rect(0, 718, 1024, 720));
        assert_eq!(ask(4, rect(0, 718, 1024, 768)), rect(0, 718, 1024, 720));
        assert_eq!(ask(LEFT, rect(-100, -50, 20, 2000)), rect(-100, -50, 20, 720));
        assert_eq!(placed(&[], 7, TOP, SCREEN, SCREEN, WORK), WORK);
    }

    // appbar.c 的 dock、order 段
    #[test]
    fn the_sides_make_room_for_the_top_and_later_ones_for_earlier_ones() {
        let left = bar(1, LEFT, rect(0, 0, 60, 720));
        let top = bar(2, TOP, rect(0, 0, 1024, 30));
        let both = [left, top];
        assert_eq!(placed(&both, 2, TOP, top.rect, SCREEN, WORK), top.rect);
        assert_eq!(placed(&both, 1, LEFT, left.rect, SCREEN, WORK), rect(0, 30, 60, 720));
        assert_eq!(work(&both, WORK), rect(60, 30, 1024, 720));
        let two = [left, bar(3, LEFT, rect(60, 0, 150, 720))];
        assert_eq!(placed(&two, 3, LEFT, rect(0, 0, 90, 720), SCREEN, WORK), rect(60, 0, 90, 720));
        assert_eq!(placed(&two, 1, LEFT, rect(0, 0, 80, 720), SCREEN, WORK), rect(0, 0, 80, 720));
        assert_eq!(work(&two, WORK), rect(150, 0, 1024, 720));
        // 没登记过的不让别的条
        assert_eq!(placed(&both, 9, LEFT, left.rect, SCREEN, WORK), left.rect);
    }

    #[test]
    fn the_taskbar_is_where_the_mac_keeps_its_own() {
        assert_eq!(taskbar(SCREEN, WORK), (BOTTOM, rect(0, 720, 1024, 768)));
        assert_eq!(taskbar(SCREEN, rect(0, 30, 1024, 700)), (TOP, rect(0, 0, 1024, 30)));
        assert_eq!(taskbar(SCREEN, rect(70, 0, 1024, 768)), (LEFT, rect(0, 0, 70, 768)));
        assert_eq!(taskbar(SCREEN, SCREEN), (TOP, rect(0, 0, 1024, 0)));
    }

    #[test]
    fn a_question_goes_over_and_back() {
        let ask = Ask { what: 2, hwnd: 0x1_0014, callback: 9, edge: 3, rect: rect(-1, 2, 3, -4), param: 5 << 40 | 7 };
        let back = written(2, &ask);
        assert_eq!(read(&back), ask);
        assert_eq!(written(1, &ask)[0], 1);
    }
}
