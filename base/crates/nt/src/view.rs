// SPDX-License-Identifier: LGPL-2.1-or-later
//! 从别的进程看一扇窗口：往它上面画要知道的（文档「GetDC」；真 Windows 的答案 tools/nt-answers/chromium/xdraw.c，题目「XG/…」）。
//!
//! 窗口的画面只有主人那一份。别的进程要得到它的 DC（XG/get），看得见原来的画面（`first`），画了主人看得见（XG/fill 的 his），
//! 主人画的这边也看得见（XG/his_paint）；主人把窗口挪了、改了大小，手里的 DC 跟着变（XG/after_move）。所以每次画以前问一遍 [`View`]。

use crate::metrics::Rect;
use crate::paint::intersect;
use crate::region::Region;

/// 主人答的一扇窗口（都是屏幕坐标）
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    /// 画面存在哪个顶层窗口下面
    pub top: u32,
    /// DC 管着的那块：整个窗口，或者客户区；左上角是 DC 的 (0, 0)
    pub bounds: Rect,
    /// 顶层窗口的画面盖住哪一块
    pub area: Rect,
    /// 看得见的那块：去掉裁掉的子窗口（XG/clipping）、父窗口外面；没显示的窗口是空的（XG/hidden）
    pub visible: Region,
}

/// 一块区域最多认几个矩形，多了当乱的
const MOST_RECTS: usize = 1 << 16;

impl View {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = self.top.to_le_bytes().to_vec();
        let mut put = |r: &Rect| {
            for side in [r.left, r.top, r.right, r.bottom] {
                out.extend_from_slice(&side.to_le_bytes());
            }
        };
        put(&self.bounds);
        put(&self.area);
        self.visible.rects().iter().for_each(put);
        out
    }

    /// 乱的、截断的答 None
    pub fn decode(bytes: &[u8]) -> Option<View> {
        let (words, rest) = bytes.as_chunks::<4>();
        let (top, sides) = words.split_first()?;
        let (rects, odd) = sides.as_chunks::<4>();
        if !rest.is_empty() || !odd.is_empty() || rects.len() > MOST_RECTS {
            return None;
        }
        let rect = |r: &[[u8; 4]; 4]| {
            let [left, top, right, bottom] = r.map(i32::from_le_bytes);
            Rect { left, top, right, bottom }
        };
        let [bounds, area, visible @ ..] = rects else { return None };
        let visible: Vec<Rect> = visible.iter().map(rect).collect();
        Some(View {
            top: u32::from_le_bytes(*top),
            bounds: rect(bounds),
            area: rect(area),
            visible: Region::from_rects(&visible),
        })
    }

    /// 能画的那块就是整个 `bounds`，不用一个个矩形裁
    pub fn is_whole(&self) -> bool {
        matches!(self.visible.rects(), [only] if *only == self.bounds)
    }
}

/// 从一块 `from` 那么大的像素里抄出 `r`（一行行，`r` 那么宽），出了边的地方留白：还没画过的窗口、刚改小了的窗口
/// （问完大小、读像素以前又变了的）读出来是白的，和主人自己读的一样
pub fn copy_out(from: &[u32], size: (i32, i32), r: Rect, out: &mut [u32]) {
    const WHITE: u32 = 0x00ff_ffff;
    out.fill(WHITE);
    let part = intersect(&r, &Rect { left: 0, top: 0, right: size.0, bottom: size.1 });
    let (width, wide) = (size.0.max(0) as usize, r.width().max(0) as usize);
    for row in part.top..part.bottom {
        let start = row as usize * width;
        let source = from.get(start + part.left as usize..start + part.right as usize);
        let at = (row - r.top) as usize * wide + (part.left - r.left) as usize;
        if let Some((source, to)) = source.and_then(|source| Some((source, out.get_mut(at..at + source.len())?))) {
            to.copy_from_slice(source);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }

    /// 送过去、拆出来一样；没显示的窗口的空区域也一样；截断的、多出来的不认
    #[test]
    fn a_view_survives_the_trip() {
        let holed = Region::rect(rect(100, 100, 300, 220));
        let holed = holed.combine(&Region::rect(rect(150, 120, 210, 180)), 4).unwrap();
        for visible in [Region::empty(), Region::rect(rect(-5, -6, 7, 8)), holed] {
            let bounds = rect(100, 100, 300, 220);
            let view = View { top: 0x1_0020, bounds, area: rect(90, 80, 310, 230), visible };
            let bytes = view.encode();
            assert_eq!(View::decode(&bytes), Some(view));
            assert!((0..bytes.len())
                .filter(|n| (n + 12) % 16 != 0 || *n < 36)
                .all(|n| View::decode(&bytes[..n]).is_none()));
            assert_eq!(View::decode(&[&bytes[..], &[0]].concat()), None);
        }
    }

    /// 裁不裁只看是不是整块：带洞的、只剩一半的、空的都要裁
    #[test]
    fn only_a_window_seen_whole_needs_no_clipping() {
        let bounds = rect(0, 0, 60, 60);
        let whole = |visible| View { bounds, visible, ..View::default() }.is_whole();
        assert!(whole(Region::rect(bounds)));
        assert!(!whole(Region::empty()));
        assert!(!whole(Region::rect(rect(0, 0, 60, 30))));
        let hole = Region::rect(bounds).combine(&Region::rect(rect(10, 10, 20, 20)), 4).unwrap();
        assert!(!whole(hole));
    }

    /// 出了画面的地方是白的，别的一行行对得上
    #[test]
    fn pixels_outside_the_picture_read_white() {
        let from: Vec<u32> = (0..12).collect();
        let mut out = [7; 9];
        copy_out(&from, (4, 3), rect(2, 1, 5, 4), &mut out);
        assert_eq!(out, [6, 7, 0xff_ffff, 10, 11, 0xff_ffff, 0xff_ffff, 0xff_ffff, 0xff_ffff]);
        copy_out(&from, (4, 3), rect(-1, -1, 2, 2), &mut out);
        assert_eq!(out, [0xff_ffff, 0xff_ffff, 0xff_ffff, 0xff_ffff, 0, 1, 0xff_ffff, 4, 5]);
        copy_out(&[], (0, 0), rect(0, 0, 3, 3), &mut out);
        assert_eq!(out, [0xff_ffff; 9]);
    }
}
