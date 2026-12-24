// SPDX-License-Identifier: LGPL-2.1-or-later
//! 输入法上下文（文档「Input Method Manager」「ImmGetContext」「ImmAssociateContext」「ImmAssociateContextEx」「ImmCreateContext」
//! 「ImmDestroyContext」「ImmDisableIME」）：哪条线程有哪些、哪个窗口用哪个。上下文里的东西（正在拼的字、开没开）归借来的 imm32，
//! 这里只记它放的那个指针。规矩照真 Windows 2025 的 `Window/as_imc`：
//!
//! - 每条线程有一个默认的，第一次要的时候建；窗口没另外关联的用它自己线程的。
//! - 关联 NULL 的窗口没有上下文；关联的那个毁了以后窗口回到默认的。
//! - 别的线程的、不在的上下文不能关联，答错误码 6。
//! - ImmDisableIME 以后那条线程的窗口都没有上下文。

use std::collections::{BTreeMap, BTreeSet};

/// 文档「ImmAssociateContextEx」：回到默认的；本来就没有上下文的不改
pub const IACE_DEFAULT: u32 = 0x10;
pub const IACE_IGNORENOCONTEXT: u32 = 0x20;

const FIRST: u32 = 0x0008_0001;
const STEP: u32 = 0x0001_0002;

#[derive(Debug, Clone, Copy)]
struct Context {
    thread: u64,
    /// 借来的 imm32 放的指针
    data: u64,
}

/// 一个进程的输入法上下文
#[derive(Debug, Default)]
pub struct Contexts {
    last: u32,
    list: BTreeMap<u32, Context>,
    /// 线程的默认上下文
    defaults: BTreeMap<u64, u32>,
    /// 另外关联过的窗口：0 是没有上下文
    windows: BTreeMap<u32, u32>,
    /// ImmDisableIME 关掉的线程、整个进程都关了
    off: BTreeSet<u64>,
    all_off: bool,
}

impl Contexts {
    /// 建一个；`data` 是 0 的是要线程的默认上下文（已经有的答那个）
    pub fn create(&mut self, thread: u64, data: u64) -> u32 {
        if data == 0 {
            return self.default_of(thread);
        }
        self.add(thread, data)
    }

    fn add(&mut self, thread: u64, data: u64) -> u32 {
        // 号用完了从头来，跳过还在的
        loop {
            self.last = if self.last == 0 { FIRST } else { self.last.wrapping_add(STEP).max(FIRST) };
            if !self.list.contains_key(&self.last) {
                break;
            }
        }
        self.list.insert(self.last, Context { thread, data });
        self.last
    }

    /// 线程的默认上下文，没有的建
    pub fn default_of(&mut self, thread: u64) -> u32 {
        if let Some(&handle) = self.defaults.get(&thread) {
            return handle;
        }
        let handle = self.add(thread, 0);
        self.defaults.insert(thread, handle);
        handle
    }

    /// 毁掉：默认的、不在的答 false；关联着它的窗口回到默认的
    pub fn destroy(&mut self, handle: u32) -> bool {
        if self.defaults.values().any(|&d| d == handle) || self.list.remove(&handle).is_none() {
            return false;
        }
        self.windows.retain(|_, h| *h != handle);
        true
    }

    /// （imm32 放的指针, 哪条线程的）
    pub fn query(&self, handle: u32) -> Option<(u64, u64)> {
        self.list.get(&handle).map(|c| (c.data, c.thread))
    }

    pub fn set_data(&mut self, handle: u32, data: u64) -> bool {
        self.list.get_mut(&handle).map(|c| c.data = data).is_some()
    }

    /// 窗口用哪个（`thread` 是窗口的线程），没有的是 0
    pub fn of_window(&mut self, window: u32, thread: u64) -> u32 {
        if self.all_off || self.off.contains(&thread) {
            return 0;
        }
        match self.windows.get(&window) {
            Some(&handle) => handle,
            None => self.default_of(thread),
        }
    }

    /// 窗口关联一个。上下文不在、不是窗口线程的答 None；别的答用哪个变没变
    pub fn associate(&mut self, window: u32, thread: u64, handle: u32, flags: u32) -> Option<bool> {
        if handle != 0 && flags != IACE_DEFAULT && self.list.get(&handle).is_none_or(|c| c.thread != thread) {
            return None;
        }
        let was = self.of_window(window, thread);
        if flags == IACE_IGNORENOCONTEXT && was == 0 {
            return Some(false);
        }
        if flags == IACE_DEFAULT || self.defaults.get(&thread) == Some(&handle) {
            self.windows.remove(&window);
        } else {
            self.windows.insert(window, handle);
        }
        Some(self.of_window(window, thread) != was)
    }

    /// 关掉一条线程的输入法；`None` 是整个进程
    pub fn disable(&mut self, thread: Option<u64>) {
        match thread {
            Some(thread) => {
                self.off.insert(thread);
            }
            None => self.all_off = true,
        }
    }

    /// 一条线程的（0 是整个进程）所有上下文
    pub fn of_thread(&self, thread: u64) -> Vec<u32> {
        self.list.iter().filter(|(_, c)| thread == 0 || c.thread == thread).map(|(h, _)| *h).collect()
    }

    pub fn forget_window(&mut self, window: u32) {
        self.windows.remove(&window);
    }

    /// 线程没了：它的上下文都没了
    pub fn forget_thread(&mut self, thread: u64) {
        self.list.retain(|_, c| c.thread != thread);
        self.defaults.remove(&thread);
        self.off.remove(&thread);
        let list = &self.list;
        self.windows.retain(|_, h| *h == 0 || list.contains_key(h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contexts_like_windows() {
        // `Window/as_imc`：1 是顶层窗口，2 是它的子窗口，都是线程 7 的
        let mut c = Contexts::default();
        let first = c.of_window(1, 7);
        assert!(first != 0 && c.of_window(2, 7) == first && c.create(7, 0) == first);
        assert_ne!(c.of_window(3, 8), first);
        assert!(c.set_data(first, 0x1000) && c.query(first) == Some((0x1000, 7)));
        let made = c.create(7, 0x2000);
        assert_ne!(made, first);
        assert_eq!(c.associate(2, 7, made, 0), Some(true));
        assert_eq!((c.of_window(2, 7), c.of_window(1, 7)), (made, first));
        assert_eq!(c.associate(2, 7, made, 0), Some(false));
        assert_eq!((c.associate(2, 7, 0, 0), c.of_window(2, 7)), (Some(true), 0));
        // 本来就没有的不改；回到默认的
        assert_eq!((c.associate(2, 7, made, IACE_IGNORENOCONTEXT), c.of_window(2, 7)), (Some(false), 0));
        assert_eq!((c.associate(2, 7, 0, IACE_DEFAULT), c.of_window(2, 7)), (Some(true), first));
        // 毁了以后关联它的窗口回到默认的；再毁、毁默认的都不行
        c.associate(2, 7, made, 0);
        assert!(c.destroy(made) && !c.destroy(made) && !c.destroy(first));
        assert_eq!(c.of_window(2, 7), first);
        // 不在的、别的线程的不能关联
        assert_eq!(c.associate(2, 7, 0x1234, 0), None);
        let other = c.create(8, 0x3000);
        assert_eq!(c.associate(2, 7, other, 0), None);
        assert_eq!(c.of_thread(8).len(), 2);
        c.disable(Some(7));
        assert!(c.of_window(1, 7) == 0 && c.of_window(3, 8) != 0);
        c.disable(None);
        assert_eq!(c.of_window(3, 8), 0);
        c.forget_thread(8);
        assert!(c.of_thread(8).is_empty() && c.query(other).is_none() && c.of_thread(0) == [first]);
    }
}
