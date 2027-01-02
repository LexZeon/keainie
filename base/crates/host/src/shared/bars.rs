// SPDX-License-Identifier: LGPL-2.1-or-later
//! 停靠在屏幕边上的条（[`base_nt::appbar`]）几个进程合用一份：谁登记过、停在哪、哪条边自动藏着谁，
//! 还有程序自己定的工作区（文档「SystemParametersInfoW」的 SPI_SETWORKAREA）。
//! 放在窗口事件那一段开头的空处（第一页只用了头 16 个字节），表的样子没变。位置都是每块屏自己的像素。

#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]

use super::{Ordering, Shared, SLOTS};
use base_nt::appbar::{Bar, BARS};
use base_nt::metrics::Rect;
use base_nt::window::block_of;

const AT: usize = super::EVENTS_AT + 1024;
/// 改过几回、程序定的工作区（有没有、两个字的矩形）、一条条的条、自动藏的
const SET: usize = AT + 8;
const FIRST: usize = SET + 24;
const BAR: usize = 32;
const HIDDEN: usize = FIRST + BARS * BAR;
const _: () = assert!(HIDDEN + BARS * 16 <= super::EVENTS_AT + 4096);

/// 自动藏起来的条：哪扇窗口、哪条边、哪块屏的左上角
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hidden {
    pub(crate) hwnd: u32,
    pub(crate) edge: u32,
    pub(crate) process: u32,
    pub(crate) screen: (i32, i32),
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct Bars {
    pub(crate) docked: Vec<Bar>,
    pub(crate) hidden: Vec<Hidden>,
    /// 程序定的工作区
    pub(crate) set: Option<Rect>,
}

fn two(low: i32, high: i32) -> u64 {
    u64::from(low as u32) | u64::from(high as u32) << 32
}

fn apart(word: u64) -> (i32, i32) {
    (word as i32, (word >> 32) as i32)
}

impl Shared {
    fn bar_word(&self, at: usize) -> u64 {
        self.word(at).load(Ordering::Relaxed)
    }

    fn set_bar_word(&self, at: usize, value: u64) {
        self.word(at).store(value, Ordering::Relaxed);
    }

    fn rect_at(&self, at: usize) -> Rect {
        let ((left, top), (right, bottom)) = (apart(self.bar_word(at)), apart(self.bar_word(at + 8)));
        Rect { left, top, right, bottom }
    }

    /// 改过几回：和上回看到的一样就不用再读
    pub(crate) fn bars_changes(&self) -> u64 {
        self.word(AT).load(Ordering::Acquire)
    }

    /// 窗口 `hwnd` 是哪个进程的；没有这样的、进程没了的答 0
    fn process_of(&self, hwnd: u32) -> u32 {
        let me = self.slot.get().copied().flatten();
        let Some(block) = block_of(hwnd.into()) else { return 0 };
        let here = |slot: &usize| *slot < SLOTS && (me == Some(*slot) || self.is_here(*slot));
        self.owner_slot(block).filter(here).and_then(|slot| self.slot_process(slot)).unwrap_or(0)
    }

    /// 登记条 `hwnd` 的进程还在不在：编号会轮到后来的进程，所以连进程号一起看。
    /// 窗口没了、进程还在的照真机留着（appbar.c 的 `dock` 段）
    pub(crate) fn bar_lives(&self, hwnd: u32, process: u32) -> bool {
        process != 0 && self.process_of(hwnd) == process
    }

    fn read_bars(&self) -> Bars {
        let docked = (0..BARS).filter_map(|n| {
            let at = FIRST + n * BAR;
            let first = self.bar_word(at);
            let (edge, process) = (self.bar_word(at + 8) as u32, (self.bar_word(at + 8) >> 32) as u32);
            (first as u32 != 0).then(|| Bar {
                hwnd: first as u32,
                callback: (first >> 32) as u32,
                process,
                edge: edge.checked_sub(1),
                rect: self.rect_at(at + 16),
            })
        });
        let hidden = (0..BARS).filter_map(|n| {
            let first = self.bar_word(HIDDEN + n * 16);
            (first as u32 != 0).then(|| Hidden {
                hwnd: first as u32,
                edge: (first >> 32) as u32 & 0xff,
                process: (first >> 40) as u32,
                screen: apart(self.bar_word(HIDDEN + n * 16 + 8)),
            })
        });
        Bars {
            docked: docked.collect(),
            hidden: hidden.collect(),
            set: (self.bar_word(SET) != 0).then(|| self.rect_at(SET + 8)),
        }
    }

    /// 现在有哪些条，进程没了的不算
    pub(crate) fn bars(&self) -> Bars {
        let mut all = self.locked(|| self.read_bars());
        all.docked.retain(|b| self.bar_lives(b.hwnd, b.process));
        all.hidden.retain(|h| self.bar_lives(h.hwnd, h.process));
        all
    }

    /// 拿着表锁改。顺手收掉进程没了的；真改了才算改过一回
    pub(crate) fn change_bars<R>(&self, change: impl FnOnce(&mut Bars) -> R) -> R {
        self.locked(|| {
            let old = self.read_bars();
            let mut new = old.clone();
            new.docked.retain(|b| self.bar_lives(b.hwnd, b.process));
            new.hidden.retain(|h| self.bar_lives(h.hwnd, h.process));
            let out = change(&mut new);
            // 新登记的补上是哪个进程的；不是哪扇窗口的留不住
            for (hwnd, process) in new
                .docked
                .iter_mut()
                .map(|b| (b.hwnd, &mut b.process))
                .chain(new.hidden.iter_mut().map(|h| (h.hwnd, &mut h.process)))
            {
                if *process == 0 {
                    *process = self.process_of(hwnd);
                }
            }
            new.docked.retain(|b| b.process != 0);
            new.hidden.retain(|h| h.process != 0);
            if new == old {
                return out;
            }
            for n in 0..BARS {
                let bar = new.docked.get(n).copied().unwrap_or_default();
                let at = FIRST + n * BAR;
                self.set_bar_word(at, two(bar.hwnd as i32, bar.callback as i32));
                self.set_bar_word(at + 8, two(bar.edge.map_or(0, |edge| edge as i32 + 1), bar.process as i32));
                self.set_bar_word(at + 16, two(bar.rect.left, bar.rect.top));
                self.set_bar_word(at + 24, two(bar.rect.right, bar.rect.bottom));
                let hidden = new.hidden.get(n);
                self.set_bar_word(
                    HIDDEN + n * 16,
                    hidden.map_or(0, |h| two(h.hwnd as i32, (h.edge | h.process << 8) as i32)),
                );
                self.set_bar_word(HIDDEN + n * 16 + 8, hidden.map_or(0, |h| two(h.screen.0, h.screen.1)));
            }
            let set = new.set.unwrap_or_default();
            self.set_bar_word(SET, new.set.is_some().into());
            self.set_bar_word(SET + 8, two(set.left, set.top));
            self.set_bar_word(SET + 16, two(set.right, set.bottom));
            self.word(AT).fetch_add(1, Ordering::Release);
            out
        })
    }
}
