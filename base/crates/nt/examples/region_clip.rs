// SPDX-License-Identifier: LGPL-2.1-or-later
//! B139⑨。按 Window/clip_intersect_keeps_hole 和 clip_intersect_simple_after_hole 的规矩裁分带区域。
//! 只量 Region::combine 和放掉答案，报每次平均纳秒数。造题、逐块核对和预热不计时。
use base_nt::{
    metrics::Rect,
    paint::{intersect, is_empty},
    region::{Region, RGN_AND},
};
use std::{hint::black_box, time::Instant};

fn measure(label: &str, source: &Region, clip: Rect, n: u32) -> Result<(), &'static str> {
    let expected: Vec<_> = source.rects().iter().map(|r| intersect(r, &clip)).filter(|r| !is_empty(r)).collect();
    let expected = Region::from_vec(expected);
    let window = Region::rect(clip);
    let run = || black_box(&window).combine(black_box(source), RGN_AND);
    if run().as_ref() != Some(&expected) || source.combine(&window, RGN_AND).as_ref() != Some(&expected) {
        return Err("裁剪后的矩形不符");
    }
    let start = Instant::now();
    for _ in 0..n {
        black_box(run());
    }
    let ns = start.elapsed().as_nanos() / u128::from(n);
    println!("{label} {} {} {ns}", source.rects().len(), expected.rects().len());
    Ok(())
}

fn main() -> Result<(), &'static str> {
    let rect = |left, top, right, bottom| Rect { left, top, right, bottom };
    let steps = |rows, columns| {
        let mut list = Vec::new();
        for y in 0..rows {
            for x in 0..columns {
                let left = 4 * x + y % 2;
                list.push(rect(left, y, left + 2, y + 1));
            }
        }
        Region::from_vec(list)
    };
    measure("单块", &steps(1, 1), rect(1, 0, 3, 1), 200000)?;
    measure("小图", &steps(32, 4), rect(1, 3, 10, 29), 2000)?;
    let tall = steps(16384, 1);
    measure("十行", &tall, rect(0, 8000, 2, 8010), 10000)?;
    measure("千行", &tall, rect(0, 8000, 2, 9080), 100)?;
    measure("合带", &tall, rect(1, 0, 2, 16384), 10)?;
    let grid = steps(256, 64);
    measure("半宽", &grid, rect(1, 0, 128, 256), 30)?;
    measure("全盖", &grid, rect(0, 0, 256, 256), 200)?;
    measure("错开", &grid, rect(256, 0, 512, 256), 30)?;
    measure("单行", &steps(1, 16384), rect(32768, 0, 32792, 1), 30)
}
