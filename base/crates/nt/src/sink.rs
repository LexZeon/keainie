// SPDX-License-Identifier: MIT
//! 画面里的一块把鼠标交给别的窗口收（DirectComposition 的「输入口」，没有公开文档）。
//!
//! 照真 Windows 2025 的 `twenty/inputsink.cpp`：可视块上挂了输入口，它连同底下的子孙真画出来的地方（全透明的贴图也算，
//! 藏起来的、不透明度是 0 的、裁掉的不算）归输入口说的那个窗口；上面盖着没挂的可视块的地方，照旧归画着它的窗口。
//! 那个窗口没了的等于没挂；在的，要么是消息窗口、要么看得见，不然这一下谁也收不到。

use crate::metrics::Rect;
use crate::Status;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// 建输入口时给的那张单子多大：头一格是大小（不看），第 8 个字节起四份，头一份管鼠标
pub const SHEET: usize = 0xE8;
const EACH: usize = 0x38;
/// 合成库报来的一块多大：输入口的句柄、四条边、4×4 矩阵
pub const HIT: usize = 88;
/// 一个窗口最多报几块（多的由合成库并掉）
pub const MOST: usize = 1024;

/// 内核里的输入口：鼠标给哪个窗口（0 是没说）、编号
#[derive(Debug, Default)]
pub struct InputSink {
    pub hwnd: u32,
    pub luid: u64,
}

impl InputSink {
    /// 读单子。每份头一格是给谁的一种说法：0、1 没有要核对的，2 是后面跟着一个窗口；别的、窗口不对的不建（calls 段）
    pub fn read(sheet: &[u8; SHEET], luid: u64, window: impl Fn(u32) -> bool) -> Result<InputSink, Status> {
        let word = |at: usize| u32::from_le_bytes(sheet[at..at + 4].try_into().unwrap_or_default());
        let mut mouse = 0;
        for part in 0..4 {
            let at = 8 + part * EACH;
            match word(at) {
                0 | 1 => {}
                2 if window(word(at + 8)) => {
                    if part == 0 {
                        mouse = word(at + 8);
                    }
                }
                _ => return Err(Status::INVALID_PARAMETER),
            }
        }
        Ok(InputSink { hwnd: mouse, luid })
    }
}

/// [`Boards::pressed`]：按下的那一下谁也没收到，松开以前都没人收
pub const NOBODY: u32 = u32::MAX;

/// 一块：归哪个输入口（没有的只是盖在上面）、在窗口客户区里的四条边、挂着输入口的那个可视块自己的坐标怎么换到客户区
#[derive(Clone, Debug)]
pub struct Hit {
    pub sink: Option<Arc<InputSink>>,
    pub area: Rect,
    pub world: [f32; 16],
}

impl Hit {
    /// 从合成库报来的字节里读；`sink` 照句柄找输入口
    pub fn read(bytes: &[u8], sink: impl Fn(u64) -> Option<Arc<InputSink>>) -> Option<Hit> {
        let word = |at: usize| bytes.get(at..at + 4).map(|b| <[u8; 4]>::try_from(b).unwrap_or_default());
        let handle = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
        let side = |i: usize| word(8 + i * 4).map(i32::from_le_bytes);
        let area = Rect { left: side(0)?, top: side(1)?, right: side(2)?, bottom: side(3)? };
        let mut world = [0.0; 16];
        for (i, cell) in world.iter_mut().enumerate() {
            *cell = f32::from_le_bytes(word(24 + i * 4)?);
        }
        Some(Hit { sink: if handle == 0 { None } else { sink(handle) }, area, world })
    }

    fn holds(&self, (x, y): (i32, i32)) -> bool {
        (self.area.left..self.area.right).contains(&x) && (self.area.top..self.area.bottom).contains(&y)
    }
}

/// 一个窗口报来的，从下往上
#[derive(Debug)]
struct Board {
    hwnd: u32,
    /// 是盖在子窗口上面的那一层（文档「CreateTargetForHwnd」的 topmost）
    top: bool,
    hits: Vec<Hit>,
}

/// 这个进程里所有报过的窗口
#[derive(Debug, Default)]
pub struct Boards {
    list: Mutex<Vec<Board>>,
    any: AtomicBool,
    /// 鼠标键按下的那一下给了哪个窗口（没有窗口报过的时候不记）
    pressed: AtomicU32,
}

impl Boards {
    fn list(&self) -> std::sync::MutexGuard<'_, Vec<Board>> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 有没有窗口报过：多数程序没有，每条鼠标消息先看这一眼
    #[inline]
    pub fn any(&self) -> bool {
        self.any.load(Ordering::Relaxed)
    }

    /// 按下的那一下给了 `hwnd`
    pub fn press(&self, hwnd: u32) {
        if self.any() {
            self.pressed.store(hwnd, Ordering::Relaxed);
        }
    }

    pub fn pressed(&self) -> u32 {
        self.pressed.load(Ordering::Relaxed)
    }

    /// 窗口 `hwnd` 的这一层换成这几块；空的就是没有了
    pub fn set(&self, hwnd: u32, top: bool, hits: Vec<Hit>) {
        let mut list = self.list();
        list.retain(|b| (b.hwnd, b.top) != (hwnd, top));
        if hits.iter().any(|hit| hit.sink.is_some()) {
            // 盖在上面的那一层先看
            let at = if top { 0 } else { list.len() };
            list.insert(at, Board { hwnd, top, hits });
        }
        self.any.store(!list.is_empty(), Ordering::Relaxed);
    }

    pub fn forget_window(&self, hwnd: u32) {
        if self.any() {
            let mut list = self.list();
            list.retain(|b| b.hwnd != hwnd);
            self.any.store(!list.is_empty(), Ordering::Relaxed);
        }
    }

    /// 报过的窗口
    pub fn windows(&self) -> Vec<u32> {
        let mut all: Vec<u32> = self.list().iter().map(|b| b.hwnd).collect();
        all.dedup();
        all
    }

    /// 窗口 `hwnd` 客户区里的 `at` 这一点归哪个输入口：最上面那一块说了算，它没挂的答 None
    pub fn at(&self, hwnd: u32, at: (i32, i32)) -> Option<Hit> {
        let list = self.list();
        let first = list.iter().filter(|b| b.hwnd == hwnd).find_map(|b| b.hits.iter().rev().find(|hit| hit.holds(at)));
        first.filter(|hit| hit.sink.is_some()).cloned()
    }

    /// 哪个窗口上挂着给 `hwnd` 的输入口：按着拖到外面的时候，坐标照旧按它换
    pub fn of(&self, hwnd: u32) -> Option<(u32, Hit)> {
        let owns = |hit: &&Hit| hit.sink.as_ref().is_some_and(|sink| sink.hwnd == hwnd);
        self.list().iter().find_map(|b| b.hits.iter().rev().find(owns).map(|hit| (b.hwnd, hit.clone())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(hwnd: u32, sides: [i32; 4]) -> Hit {
        let [left, top, right, bottom] = sides;
        let sink = (hwnd != 0).then(|| Arc::new(InputSink { hwnd, luid: 1 }));
        Hit { sink, area: Rect { left, top, right, bottom }, world: [0.0; 16] }
    }

    #[test]
    fn a_sheet_names_the_window_for_the_mouse_first() {
        let sheet = |parts: [(u32, u32); 4]| {
            let mut sheet = [0; SHEET];
            for (i, (kind, hwnd)) in parts.into_iter().enumerate() {
                sheet[8 + i * EACH..][..4].copy_from_slice(&kind.to_le_bytes());
                sheet[16 + i * EACH..][..4].copy_from_slice(&hwnd.to_le_bytes());
            }
            InputSink::read(&sheet, 7, |hwnd| hwnd == 5).map(|sink| sink.hwnd)
        };
        assert_eq!(sheet([(2, 5); 4]), Ok(5));
        assert_eq!(sheet([(2, 5), (0, 0), (0, 0), (0, 0)]), Ok(5));
        assert_eq!(sheet([(0, 0), (2, 5), (0, 0), (0, 0)]), Ok(0));
        assert_eq!(sheet([(1, 9); 4]), Ok(0));
        assert_eq!(sheet([(2, 5), (2, 9), (0, 0), (0, 0)]), Err(Status::INVALID_PARAMETER));
        assert_eq!(sheet([(3, 5); 4]), Err(Status::INVALID_PARAMETER));
    }

    #[test]
    fn the_piece_on_top_decides() {
        let boards = Boards::default();
        assert!(!boards.any());
        boards.set(1, true, vec![hit(10, [0, 0, 100, 100]), hit(0, [40, 40, 60, 60]), hit(11, [50, 50, 70, 70])]);
        let who = |x, y| boards.at(1, (x, y)).and_then(|h| h.sink).map_or(0, |sink| sink.hwnd);
        assert!(boards.any());
        assert_eq!(
            [who(0, 0), who(45, 45), who(55, 55), who(65, 65), who(99, 99), who(100, 5)],
            [10, 0, 11, 11, 10, 0]
        );
        assert!(boards.at(2, (5, 5)).is_none());
        assert_eq!(boards.of(11).map(|(hwnd, _)| hwnd), Some(1));
        boards.set(1, true, vec![hit(0, [0, 0, 9, 9])]);
        assert!(!boards.any());
        boards.set(3, false, vec![hit(10, [0, 0, 9, 9])]);
        boards.forget_window(3);
        assert!(!boards.any() && boards.of(10).is_none());
    }

    #[test]
    fn a_piece_is_read_from_bytes() {
        let mut bytes = vec![9u8, 0, 0, 0, 0, 0, 0, 0];
        for side in [1i32, 2, 3, 4] {
            bytes.extend(side.to_le_bytes());
        }
        for i in 0..16u8 {
            bytes.extend(f32::from(i).to_le_bytes());
        }
        assert_eq!(bytes.len(), HIT);
        let read = Hit::read(&bytes, |h| (h == 9).then(Arc::default)).unwrap();
        assert!(read.sink.is_some() && read.area.bottom == 4 && read.world[13] == 13.0);
        assert!(Hit::read(&bytes[..80], |_| None).is_none());
    }
}
