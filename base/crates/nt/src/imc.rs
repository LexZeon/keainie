// SPDX-License-Identifier: LGPL-2.1-or-later
//! 输入法上下文（文档「Input Method Manager」「ImmGetContext」「ImmAssociateContext」「ImmAssociateContextEx」「ImmCreateContext」
//! 「ImmDestroyContext」「ImmDisableIME」）：哪条线程有哪些、哪个窗口用哪个。上下文里的东西（正在拼的字、开没开）归借来的 imm32，
//! 这里另记显式关闭，免得把按键交给已经关掉的输入法。规矩照真 Windows 2025 的 `Window/as_imc`：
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
    closed: bool,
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
        self.list.insert(self.last, Context { thread, data, closed: false });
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
        if self.is_off(thread) {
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

    /// 文档「ImmSetOpenStatus」：同一个上下文换到别的窗口，开关跟着它。
    pub fn set_open(&mut self, himc: u32, open: bool) {
        if let Some(c) = self.list.get_mut(&himc) {
            c.closed = !open;
        }
    }

    pub fn accepts(&mut self, hwnd: u32, thread: u64) -> Option<u32> {
        let h = self.of_window(hwnd, thread);
        (!self.list.get(&h)?.closed).then_some(h)
    }

    /// 一条线程的（0 是整个进程）所有上下文
    pub fn of_thread(&self, thread: u64) -> Vec<u32> {
        self.list.iter().filter(|(_, c)| thread == 0 || c.thread == thread).map(|(h, _)| *h).collect()
    }

    /// ImmDisableIME 关掉了这条线程的（真 Windows 的 imewindow.c：关了以后默认输入法窗口也没有了）
    pub fn is_off(&self, thread: u64) -> bool {
        self.all_off || self.off.contains(&thread)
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

/// 文档「WM_IME_COMPOSITION」「Composition String Values」。NSString 和 W 版 IMM
/// 的下标同为 UTF-16 单元，光标和改动起点都不能落在代理对正中间。
pub fn boundary(s: &[u16], at: usize) -> usize {
    let i = at.min(s.len());
    if i != 0 && s.get(i).is_some_and(|u| (0xdc00..=0xdfff).contains(u)) {
        i - 1
    } else {
        i
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Mark(Vec<u16>, usize),
    /// 每个 UTF-16 单元的 IMM 属性，最高位标出子句开头，同属性也能分句。
    Segmented(Vec<u16>, usize, Box<[u8]>),
    Commit(Vec<u16>),
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub hwnd: u32,
    pub himc: u32,
    pub change: Change,
}

/// Apple「NSTextInputContext.handleEvent」：一个键可以先上字再组字，
/// 也可以只翻动候选列表。整次输入只投一条 VK_PROCESSKEY。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stroke {
    pub hwnd: u32,
    pub himc: u32,
    pub changes: Vec<Change>,
}

/// 文档「About Input Method Manager」：组字归活动上下文，切走时收掉。
/// START、END 是否要发交给 imm32，它也接程序自己的 ImmNotifyIME。
#[derive(Default, Debug)]
pub struct Composition {
    pub owner: Option<(u32, u32)>,
    text: Vec<u16>,
}

impl Composition {
    pub fn update(&mut self, input: &Input) -> Option<Vec<u8>> {
        if matches!(&input.change,Change::Mark(s,_)|Change::Segmented(s,_,_)|Change::Commit(s) if s.len()>1_048_576) {
            return None;
        }
        let owner = (input.hwnd, input.himc);
        let previous = if self.owner == Some(owner) { self.text.as_slice() } else { &[] };
        match &input.change {
            Change::Mark(s, cursor) | Change::Segmented(s, cursor, _) if !s.is_empty() => {
                let common = s.iter().zip(previous).take_while(|(a, b)| a == b).count();
                let attrs = match &input.change {
                    Change::Segmented(_, _, a) if a.len() == s.len() => a.as_ref(),
                    _ => &[],
                };
                let bytes = composition_bytes(s, Some((boundary(s, *cursor), boundary(s, common))), attrs);
                self.owner = Some(owner);
                self.text.clone_from(s);
                Some(bytes)
            }
            Change::Commit(s) if !s.is_empty() => {
                *self = Self::default();
                Some(composition_bytes(s, None, &[]))
            }
            _ if self.owner == Some(owner) => {
                *self = Self::default();
                Some(composition_bytes(&[], None, &[]))
            }
            _ => None,
        }
    }
}

// 只对接 Wine 的 immdev.h COMPOSITIONSTRING。文档「ImmGetCompositionStringW」：
// 字符串按 WCHAR，属性一格一字节，子句表本身按字节，表内是字符下标。
// 没有分段信息时把整串作为一个输入子句（ATTR_INPUT）。
fn composition_bytes(text: &[u16], mark: Option<(usize, usize)>, attrs: &[u8]) -> Vec<u8> {
    let n = text.len() as u32;
    let mut h = [0u32; 25];
    let mut buf = vec![0; 100];
    if n != 0 {
        buf.extend(0u32.to_le_bytes());
        let mut normalized = Vec::with_capacity(attrs.len());
        let mut previous = 0;
        // 微软「Composition String」「Composition String Attributes」：子句不跨属性。
        // 代理对的第二格跟第一格走，不能单独开一句。
        for (i, &run) in attrs.iter().enumerate() {
            if boundary(text, i) == i {
                let attr = run & 3;
                if i > 0 && (run & 0x80 != 0 || attr != previous) {
                    buf.extend((i as u32).to_le_bytes());
                }
                previous = attr;
            }
            normalized.push(previous);
        }
        buf.extend(n.to_le_bytes());
        let offset = buf.len() as u32;
        buf.extend(text.iter().flat_map(|u| u.to_le_bytes()));
        if let Some((cursor, delta)) = mark {
            h[7..15].copy_from_slice(&[n, offset + 2 * n, offset - 100, 100, n, offset, cursor as u32, delta as u32]);
            buf.extend(normalized);
            buf.resize((offset + 3 * n) as usize, 0);
        } else {
            h[19..23].copy_from_slice(&[8, 100, n, offset]);
        }
    }
    h[0] = buf.len() as u32;
    for (dst, word) in buf.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        *dst = word.to_le_bytes();
    }
    buf
}

#[test]
fn clauses_keep_equal_neighbours_and_whole_pairs() {
    let text: Vec<_> = "東京😀語".encode_utf16().collect();
    let data = composition_bytes(&text, Some((2, 0)), &[2, 130, 129, 130, 2]);
    assert_eq!(
        data.get(100..120),
        Some([0u32, 1, 2, 4, 5].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>().as_slice())
    );
    assert_eq!(data.get(130..), Some([2, 2, 1, 1, 2].as_slice()));
}

#[test]
fn composition_sequence() {
    let mut state = Composition::default();
    let step = |hwnd, change| Input { hwnd, himc: 3, change };
    let mark = |s: &str| Change::Mark(s.encode_utf16().collect(), 2);
    let word = |bytes: &[u8], i: usize| bytes.as_chunks::<4>().0.get(i).copied().map(u32::from_le_bytes);
    let a = state.update(&step(1, mark("n😀"))).unwrap_or_default();
    assert_eq!((word(&a, 13), word(&a, 14)), (Some(1), Some(0)));
    let b = state.update(&step(1, mark("n😃"))).unwrap_or_default();
    assert_eq!((word(&b, 7), word(&b, 14)), (Some(3), Some(1)));
    let c = state.update(&step(1, Change::Commit("你😀".encode_utf16().collect()))).unwrap_or_default();
    assert_eq!((word(&c, 11), word(&c, 21), state.owner), (Some(0), Some(3), None));
    assert!(state.update(&step(1, mark("한"))).is_some());
    assert!(state.update(&step(1, Change::Cancel)).is_some());
    assert!(state.update(&step(1, Change::Cancel)).is_none());
    state.update(&step(1, mark("か")));
    let d = state.update(&step(2, mark("かな"))).unwrap_or_default();
    assert_eq!((word(&d, 13), word(&d, 14)), (Some(2), Some(0)));
    assert!(state.update(&step(1, Change::Cancel)).is_none());
    assert_eq!(state.owner, Some((2, 3)));
}

#[test]
fn utf16_boundaries() {
    let text: Vec<_> = "中😀あ한".encode_utf16().collect();
    assert_eq!((0..=6).map(|i| boundary(&text, i)).collect::<Vec<_>>(), [0, 1, 1, 3, 4, 5, 5]);
    assert_eq!(boundary(&[], usize::MAX), 0);
}

#[test]
fn open_status_belongs_to_context() {
    let mut all = Contexts::default();
    let h = all.of_window(1, 7);
    all.set_open(h, false);
    assert_eq!(all.accepts(2, 7), None);
    let other = all.create(7, 12);
    all.associate(1, 7, other, 0);
    assert_eq!(all.accepts(1, 7), Some(other));
    all.set_open(h, true);
    assert_eq!(all.accepts(2, 7), Some(h));
    all.disable(Some(7));
    assert_eq!(all.accepts(1, 7), None);
}
