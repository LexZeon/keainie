// SPDX-License-Identifier: LGPL-2.1-or-later
//! 半透明拷贝、渐变、灌色、拷进平行四边形（文档「AlphaBlend」「GradientFill」「ExtFloodFill」「PlgBlt」）的算法。
//! 像素是 0xAARRGGBB（[`crate::paint::pixel`]）。每一条都对过真 Windows 2025 的 `Window/be_*`
//! （`tools/nt-answers/w_blend.h`），算出来一位不差的写在各自的说明里。

use crate::metrics::Rect;

/// Window/be_alpha_const*、be_alpha_pixel：各通道独立四舍五入。蓝红绿和 alpha 各占 16 位，
/// 乘数之和不超过 255，所以每格最多 65025，连同取整的两次加法也不会进到邻格。
const CHANNELS: u64 = 0x00ff_00ff_00ff_00ff;

#[inline]
fn spread(p: u32) -> u64 {
    let p = u64::from(p);
    (p | (p << 24)) & CHANNELS
}

#[inline]
fn rounded(v: u64) -> u32 {
    // 0..=65025 上 (v + 127) / 255 等于 (t + (t >> 8)) >> 8，t = v + 128。
    let t = v + 0x0080_0080_0080_0080;
    let channels = ((t + ((t >> 8) & CHANNELS)) >> 8) & CHANNELS;
    (channels | (channels >> 24)) as u32
}

/// 文档「BLENDFUNCTION」：AC_SRC_OVER，整张图一个透明度 `constant`，`per_pixel` 是来源每点还有自己的（AC_SRC_ALPHA，颜色已经乘过）。
///
/// 只有整张的：四个字节（最高那个也一样）各自 (来源·c + 目标·(255 - c)) / 255 四舍五入。每点的：来源先乘上 c，
/// 透明度是 0 的不画，别的来源加上 目标·(255 - a) / 255；颜色比透明度还大的溢出来进到上一个字节，和真 Windows 一样
/// （`be_alpha_pixel` 的 80FFFFFF 画在 10203040 上是 8910181F）
#[inline]
pub fn over(source: u32, target: u32, constant: u8, per_pixel: bool) -> u32 {
    let c = u64::from(constant);
    if !per_pixel {
        return rounded(spread(source) * c + spread(target) * (255 - c));
    }
    let source = if constant == 255 { source } else { rounded(spread(source) * c) };
    let a = source >> 24;
    if a == 0 {
        return target;
    }
    // 不透明的就是来源本身。带主题的控件多半只有四个角半透明
    if a == 255 {
        return source;
    }
    // 溢出的颜色照真机往上一字节进位，所以还原成 32 位以后才加。
    source.wrapping_add(rounded(spread(target) * u64::from(255 - a)))
}

/// 渐变的一个顶点（文档「TRIVERTEX」）：在哪、红绿蓝和 alpha 各 16 位
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vertex {
    pub at: (i32, i32),
    pub color: [u16; 4],
}

impl Vertex {
    pub const SIZE: usize = 16;

    pub fn read(b: &[u8; Vertex::SIZE]) -> Vertex {
        let long = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let color = [8, 10, 12, 14].map(|i| u16::from_le_bytes([b[i], b[i + 1]]));
        Vertex { at: (long(0), long(4)), color }
    }
}

/// 红绿蓝和 alpha（16 位的，取高 8 位）换成像素；alpha 也照样渐变，放在最高字节（`Window/ro_gradient`）
fn gradient_pixel([r, g, b, a]: [i64; 4]) -> u32 {
    [a, r, g, b].iter().fold(0, |out, &v| out << 8 | (v >> 8).clamp(0, 255) as u32)
}

/// 横的、竖的渐变（文档「GRADIENT_RECT」）：两个顶点摆正以后，第 `i` 列（行）是 头 + (尾 - 头)·i / 宽，往下取整（`be_gradient_h`、
/// `be_gradient_v`）；答 `from`～`to` 那几列（行）的像素
pub fn gradient(a: &Vertex, b: &Vertex, length: i32, from: i32, to: i32) -> Vec<u32> {
    let length = i64::from(length.max(1));
    (i64::from(from)..i64::from(to))
        .map(|i| {
            gradient_pixel([0, 1, 2, 3].map(|k| {
                let (p, q) = (i64::from(a.color[k]), i64::from(b.color[k]));
                p + ((q - p) * i).div_euclid(length)
            }))
        })
        .collect()
}

/// 三角形渐变（文档「GRADIENT_TRIANGLE」）里 (`x`, `y`) 那点：三个顶点照重心坐标分（`be_gradient_tri`）。
/// 三点在一条线上的答 None
pub fn gradient_at(v: &[Vertex; 3], x: i32, y: i32) -> Option<u32> {
    let at = v.map(|v| (i128::from(v.at.0), i128::from(v.at.1)));
    let (x, y) = (i128::from(x), i128::from(y));
    let area =
        |p: (i128, i128), q: (i128, i128), r: (i128, i128)| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    let whole = area(at[0], at[1], at[2]);
    if whole == 0 {
        return None;
    }
    let part = [area((x, y), at[1], at[2]), area(at[0], (x, y), at[2]), area(at[0], at[1], (x, y))];
    Some(gradient_pixel([0, 1, 2, 3].map(|k| {
        let sum: i128 = (0..3).map(|i| part[i] * i128::from(v[i].color[k])).sum();
        sum.div_euclid(whole).clamp(0, 0xffff) as i64
    })))
}

/// 拷进平行四边形（文档「PlgBlt」）：来源 `size` 那块的左上、右上、左下角落在 `corners`；目标 (`x`, `y`) 那点取来源哪一点，
/// 落在外面的答 None。三个角在一条线上的都答 None
pub fn skewed(corners: &[(i32, i32); 3], size: (i32, i32), x: i32, y: i32) -> Option<(i32, i32)> {
    let c = corners.map(|p| (i128::from(p.0), i128::from(p.1)));
    let (across, down) = ((c[1].0 - c[0].0, c[1].1 - c[0].1), (c[2].0 - c[0].0, c[2].1 - c[0].1));
    let whole = across.0 * down.1 - across.1 * down.0;
    if whole == 0 {
        return None;
    }
    let (dx, dy) = (i128::from(x) - c[0].0, i128::from(y) - c[0].1);
    let u = ((dx * down.1 - dy * down.0) * i128::from(size.0) * whole.signum()).div_euclid(whole.abs());
    let down_by = (across.0 * dy - across.1 * dx) * i128::from(size.1) * whole.signum();
    // 斜的：正好在上边线上的点不算、在下边线上的算（`Window/sc_draw_twice` 的 plg）；横平竖直的照平常上边算、下边不算
    let slanted = (across.1 != 0 || down.0 != 0) && (across.0 != 0 || down.1 != 0);
    let v = if slanted { -(-down_by).div_euclid(whole.abs()) - 1 } else { down_by.div_euclid(whole.abs()) };
    let inside = u >= 0 && v >= 0 && u < i128::from(size.0) && v < i128::from(size.1);
    inside.then_some((u as i32, v as i32))
}

/// 灌色（文档「ExtFloodFill」）：从 `start` 起，`open` 说能走到的点上下左右连成的一片，答一行行的横条（`w × h` 里的坐标）。
/// 起点走不了的答空的
pub fn flood(w: i32, h: i32, start: (i32, i32), open: impl Fn(i32, i32) -> bool) -> Vec<Rect> {
    let mut out = Vec::new();
    if w <= 0 || h <= 0 || start.0 < 0 || start.1 < 0 || start.0 >= w || start.1 >= h {
        return out;
    }
    let mut done = vec![false; w as usize * h as usize];
    let at = |x: i32, y: i32| y as usize * w as usize + x as usize;
    let mut next = vec![start];
    while let Some((x, y)) = next.pop() {
        if done[at(x, y)] || !open(x, y) {
            continue;
        }
        let free = |x: i32, done: &[bool]| !done[at(x, y)] && open(x, y);
        let (mut left, mut right) = (x, x + 1);
        while left > 0 && free(left - 1, &done) {
            left -= 1;
        }
        while right < w && free(right, &done) {
            right += 1;
        }
        done[at(left, y)..at(right - 1, y) + 1].fill(true);
        out.push(Rect { left, top: y, right, bottom: y + 1 });
        for row in [y - 1, y + 1] {
            if row < 0 || row >= h {
                continue;
            }
            let mut before = false;
            for x in left..right {
                let now = !done[at(x, row)] && open(x, row);
                if now && !before {
                    next.push((x, row));
                }
                before = now;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: [u32; 8] =
        [0, 0xff00_00ff, 0x8000_8000, 0x4040_2010, 0x80ff_ffff, 0x00ff_ffff, 0xff12_3456, 0x0101_0101];
    const TARGET: [u32; 8] =
        [0x00ff_ffff, 0xff33_6699, 0x8033_6699, 0x0033_6699, 0x1020_3040, 0x8040_2010, 0xff00_0000, 0x0080_8080];

    fn row(constant: u8, per_pixel: bool) -> String {
        let mix = SOURCE.iter().zip(TARGET).map(|(&s, d)| format!("{:08X}", over(s, d, constant, per_pixel)));
        mix.collect::<Vec<_>>().join(",")
    }

    #[test]
    fn packed_rounding_matches_division() {
        // Window/be_alpha_const*、be_alpha_pixel：各通道用不同的数，取整范围里的每个值在每格都过一遍。
        for v in 0..=65025u64 {
            let [b, g, r, a] = [v, 65025 - v, (v + 128) % 65026, (v + 255) % 65026];
            let bytes = [b, g, r, a].map(|c| ((c + 127) / 255) as u8);
            let p = u32::from_le_bytes(bytes);
            assert_eq!(rounded(b | (r << 16) | (g << 32) | (a << 48)), p);
            assert_eq!(rounded(spread(p) * 255), p);
        }
    }

    #[test]
    fn blending_matches_windows_to_the_last_bit() {
        // 真 Windows 2025 的 Window/be_alpha_const*、be_alpha_pixel
        let constants = [
            (1, "00FEFEFE,FF336699,80336698,00336698,10213141,7F412111,FF000000,00808080"),
            (51, "00CCCCCC,FF2952AD,80296B7A,0D36587E,264D5966,66664D40,FF040A11,00676767"),
            (128, "007F7F7F,FF1933CC,8019734C,203A4354,489098A0,40A09088,FF091A2B,01404040"),
            (204, "00333333,FF0A14EB,800A7B1F,333D2E2B,6AD2D6D9,1AD9D2CF,FF0E2A45,011A1A1A"),
            (254, "00010101,FF0000FF,80008001,40402011,80FEFEFE,01FEFEFE,FF123456,01010101"),
        ];
        for (constant, want) in constants {
            assert_eq!(row(constant, false), want, "{constant}");
        }
        assert_eq!(row(255, true), "00FFFFFF,FF0000FF,C019B34C,40666C83,8910181F,80402010,FF123456,01808080");
        assert_eq!(row(100, true), "00FFFFFF,FF1F3EC1,9929847B,19476990,3F7E8B97,80402010,FF071422,00808080");
    }

    #[test]
    fn gradients_match_windows() {
        let v = |x, y, r, g, b| Vertex { at: (x, y), color: [r, g, b, 0] };
        let hex = |p: Vec<u32>| p.iter().map(|p| format!("{p:06X}")).collect::<Vec<_>>().join(",");
        // Window/be_gradient_h 的两块、be_gradient_v 的头一块
        let (a, b) = (v(0, 0, 0, 0xff00, 0x8000), v(8, 3, 0xff00, 0, 0x8000));
        assert_eq!(hex(gradient(&a, &b, 8, 0, 8)), "00FF80,1FDF80,3FBF80,5F9F80,7F7F80,9F5F80,BF3F80,DF1F80");
        assert_eq!(hex(gradient(&a, &b, 3, 0, 3)), "00FF80,55AA80,AA5580");
        let (a, b) = (v(3, 5, 0x1234, 0x5678, 0x9abc), v(20, 9, 0xffff, 0, 0x0100));
        assert_eq!(hex(gradient(&a, &b, 17, 0, 5)), "12569A,205191,2E4C88,3C477F,4A4276");
        // Window/be_gradient_tri
        let t = [v(1, 1, 0xff00, 0, 0), v(17, 3, 0, 0xff00, 0), v(5, 14, 0, 0, 0xff00)];
        let at = |x, y| format!("{:06X}", gradient_at(&t, x, y).unwrap());
        assert_eq!([at(2, 2), at(8, 2), at(16, 3), at(5, 13)], ["E10B11", "8D6E02", "0EEE02", "0F05EA"]);
        assert_eq!(gradient_at(&[t[0], t[0], t[1]], 1, 1), None, "一条线");
        // Window/ro_gradient：alpha 也渐变
        let v = |x, y, color| Vertex { at: (x, y), color };
        let (a, b) = (v(0, 0, [0, 0, 0, 0xff00]), v(8, 1, [0xff00, 0xff00, 0xff00, 0x1000]));
        assert_eq!(hex(gradient(&a, &b, 8, 0, 3)), "FF000000,E11F1F1F,C33F3F3F");
        let red = [0xff00, 0, 0, 0xff00];
        let t = [v(0, 0, red), v(8, 0, [0, 0xff00, 0, 0x8000]), v(0, 8, [0, 0, 0xff00, 0x4000])];
        assert_eq!(gradient_at(&t, 1, 0), Some(0xefdf_1f00));
    }

    #[test]
    fn a_parallelogram_reads_back_the_source() {
        // Window/be_plgblt 的 same、turn、flip
        let row = |c: [(i32, i32); 3], at: &dyn Fn(i32) -> (i32, i32)| -> Vec<Option<(i32, i32)>> {
            (0..11).map(|i| skewed(&c, (8, 4), at(i).0, at(i).1)).collect()
        };
        let same = row([(1, 1), (9, 1), (1, 5)], &|x| (x, 1));
        assert_eq!((same[0], same[1], same[8], same[9]), (None, Some((0, 0)), Some((7, 0)), None));
        let turn = row([(12, 1), (12, 9), (8, 1)], &|y| (10, y));
        assert_eq!((turn[0], turn[1], turn[8], turn[9]), (None, Some((0, 2)), Some((7, 2)), None));
        let flip = row([(9, 1), (1, 1), (9, 5)], &|x| (x, 1));
        assert_eq!((flip[1], flip[2], flip[9], flip[10]), (None, Some((7, 0)), Some((0, 0)), None));
        assert_eq!(skewed(&[(0, 0), (4, 4), (8, 8)], (8, 4), 2, 2), None, "一条线");
        // 斜的：上边线上的不算、下边线上的算
        let slant = [(0, 0), (8, 0), (2, 4)];
        assert_eq!((skewed(&slant, (8, 4), 3, 0), skewed(&slant, (8, 4), 5, 4)), (None, Some((3, 3))));
    }

    #[test]
    fn flooding_stops_at_walls_and_corners() {
        let picture = ["..#..", ".##..", "#....", "..#.."];
        let open = |x: i32, y: i32| picture[y as usize].as_bytes()[x as usize] == b'.';
        let area = |start| flood(5, 4, start, open).iter().map(|r| r.right - r.left).sum::<i32>();
        assert_eq!(area((0, 0)), 3, "斜着的不算连着");
        assert_eq!(area((4, 0)), 12);
        assert_eq!(area((2, 0)), 0, "起点是墙");
        assert_eq!(area((-1, 0)) + area((5, 0)) + area((0, 4)), 0);
    }
}
