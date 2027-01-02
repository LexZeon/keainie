// SPDX-License-Identifier: LGPL-2.1-or-later
//! DwmSetWindowAttribute、DwmGetWindowAttribute 要窗口记着、照着办的那几样（[`base_nt::frame`]）。
//! 号认不认、给的地方够不够大由 dwmapi 自己看（base/wine-patches/1053）；这里管窗口。
use super::*;
use base_nt::frame::{self, Frame};
use base_nt::window::WS_CAPTION;

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
/// 文档「WM_DWMNCRENDERINGCHANGED」：边框改由系统画、改不由系统画了
const WM_DWMNCRENDERINGCHANGED: u32 = 0x31f;
/// 问不到
const NONE: u32 = u32::MAX;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 照 twenty/dwmattr.c 的 windows、cloak2：子窗口、只收消息的、桌面都不行；别的进程的窗口藏不了（错误 5），别的号答成、不管；
    /// 主人藏着时单独露不出来（错误 87）。藏和露都连它拥有的一起
    pub(super) fn set_frame(&self, hwnd: u64, packed: u32) -> Status {
        let (attribute, value) = (packed & 0xff, packed >> 8);
        let Some(card) = self.windows.peek(hwnd).filter(|w| w.parent == 0 && !w.message) else {
            return Status(ERROR_INVALID_HANDLE);
        };
        let hwnd = card.hwnd;
        if hwnd == base_nt::window::DESKTOP {
            return Status(ERROR_INVALID_HANDLE);
        }
        let Some(old) = self.windows.with(hwnd.into(), |w| w.frame) else {
            return Status(if attribute == frame::CLOAK { ERROR_ACCESS_DENIED } else { 0 });
        };
        let new = old.with(attribute, value);
        if attribute == frame::CLOAK {
            let held = || self.windows.see(card.owner.into(), |w| w.cloaked) == Some(true);
            if !new.cloaked && card.owner != 0 && held() {
                return Status(ERROR_INVALID_PARAMETER);
            }
            self.cloak(hwnd, new.cloaked, 0);
            return Status(0);
        }
        if new == old {
            return Status(0);
        }
        self.windows.with(hwnd.into(), |w| w.frame = new);
        if new.dark != old.dark {
            let mac = self.cocoa.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&hwnd).cloned();
            if let Some(mac) = mac {
                mac.set_dark(new.dark);
            }
        }
        if new.unframed != old.unframed && card.style & WS_CAPTION == WS_CAPTION {
            self.post(hwnd.into(), WM_DWMNCRENDERINGCHANGED, u64::from(!new.unframed), 0);
        }
        Status(0)
    }

    /// 藏、露 `hwnd` 和它拥有的那些
    fn cloak(&self, hwnd: u32, cloaked: bool, deep: usize) {
        const DEEPEST: usize = 64;
        let was = self.windows.with(hwnd.into(), |w| std::mem::replace(&mut w.frame.cloaked, cloaked));
        if was.is_some_and(|was| was != cloaked) {
            self.dress(hwnd);
            self.present_all(hwnd);
        }
        if deep < DEEPEST {
            for owned in self.windows.owned(hwnd) {
                self.cloak(owned, cloaked, deep + 1);
            }
        }
    }

    pub(super) fn get_frame(&self, hwnd: u64, attribute: u32) -> Status {
        let Some(card) = self.windows.peek(hwnd) else { return Status(NONE) };
        if attribute == frame::CLOAKED {
            if card.parent == 0 {
                return Status(frame::cloaked(card.cloaked, false));
            }
            let top = self.windows.root(hwnd).and_then(|top| self.windows.see(top.into(), |w| w.cloaked));
            return Status(frame::cloaked(top == Some(true), true));
        }
        if card.parent != 0 || card.message || card.hwnd == base_nt::window::DESKTOP {
            return Status(NONE);
        }
        let told = Frame { cloaked: card.cloaked, unframed: card.unframed, ..Frame::default() };
        let told = self.windows.with(hwnd, |w| w.frame).unwrap_or(told);
        Status(told.answer(attribute, card.style & WS_CAPTION == WS_CAPTION))
    }
}
