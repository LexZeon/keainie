// SPDX-License-Identifier: LGPL-2.1-or-later
//! B139⑨。照 Window/rgn_combine_and、rgn_stack_same 核对两边都是分带区域的交集。
//! 每行报题名、两边和结果的块数、每次平均纳秒数。只计合并和放掉结果。
use base_nt::{
    metrics::Rect,
    region::{Region, RGN_AND},
};
use std::{hint::black_box, time::Instant};

fn measure(name: &str, a: &Region, b: &Region, want: &Region, count: u32) -> Result<(), &'static str> {
    let run = || black_box(a).combine(black_box(b), RGN_AND);
    if run().as_ref() != Some(want) || b.combine(a, RGN_AND).as_ref() != Some(want) {
        return Err("交集和预期的矩形不同");
    }
    let start = Instant::now();
    for _ in 0..count {
        black_box(run());
    }
    let ns = start.elapsed().as_nanos() / u128::from(count);
    println!("{name} {} {} {} {ns}", a.rects().len(), b.rects().len(), want.rects().len());
    Ok(())
}

fn main() -> Result<(), &'static str> {
    // 每行的横段间距为 4，奇数行右移 1。两份宽 3 的图相差一列，留下右边两列。
    let grid = |rows, columns, dx, width| {
        let mut list = Vec::new();
        for y in 0..rows {
            for x in 0..columns {
                let left = 4 * x + y % 2 + dx;
                list.push(Rect { left, top: y, right: left + width, bottom: y + 1 });
            }
        }
        Region::from_vec(list)
    };
    for (name, rows, columns, count) in [
        ("单块", 1, 1, 200000),
        ("两块", 2, 1, 40000),
        ("小图", 32, 4, 1000),
        ("高图", 16384, 1, 5),
        ("宽图", 1, 16384, 10),
        ("网格", 256, 64, 10),
    ] {
        measure(name, &grid(rows, columns, 0, 3), &grid(rows, columns, 1, 3), &grid(rows, columns, 1, 2), count)?;
    }
    let wide = grid(1, 16384, 0, 3);
    measure("上下分开", &wide, &wide.offset(0, 1), &Region::empty(), 200000)?;
    let tall = grid(16384, 1, 0, 3);
    measure("局部", &tall, &grid(10, 1, 1, 3).offset(0, 8000), &grid(10, 1, 1, 2).offset(0, 8000), 5000)?;
    measure("错开", &tall, &tall.offset(3, 0), &Region::empty(), 5)?;
    // 每一行都只剩下中间两列，接高后是一整条。右边另一条在阶梯外。
    let columns = Region::from_rects(&[
        Rect { left: 1, top: 0, right: 3, bottom: 16384 },
        Rect { left: 5, top: 0, right: 7, bottom: 16384 },
    ]);
    measure("合带", &tall, &columns, &Region::rect(Rect { left: 1, top: 0, right: 3, bottom: 16384 }), 5)?;
    let stripes =
        Region::from_vec((0..4096).map(|x| Rect { left: 8 * x, top: 0, right: 8 * x + 6, bottom: 128 }).collect());
    let narrow = grid(128, 1, 8 * 2048, 3);
    measure("窄条", &stripes, &narrow, &narrow, 2)
}
