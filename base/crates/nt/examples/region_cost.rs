// SPDX-License-Identifier: LGPL-2.1-or-later
//! B139⑨。照 Window/rgn_* 的分带次序造有空隙的阶梯，量重新建区域、还原别的窗口交来的可见区域、镜像和缩放。
//! 只量本进程，造题、核对和编码不计时。每列是一次操作的平均纳秒数。
use base_nt::{metrics::Rect, region::Region, shape, view::View};
use std::{hint::black_box, time::Instant};

fn cost<T>(n: u32, f: impl Fn() -> T) -> u128 {
    black_box(f());
    let start = Instant::now();
    for _ in 0..n {
        black_box(f());
    }
    start.elapsed().as_nanos() / u128::from(n)
}

fn main() -> Result<(), &'static str> {
    for (rows, columns, n) in [(1, 1, 50000), (32, 4, 200), (256, 64, 4), (16384, 1, 2)] {
        let mut list = Vec::new();
        for y in 0..rows {
            for x in 0..columns {
                let left = x * 4 + y % 2;
                list.push(Rect { left, top: y, right: left + 2, bottom: y + 1 });
            }
        }
        let region = Region::from_rects(&list);
        let width = columns * 4;
        let bounds = Rect { left: 0, top: 0, right: width, bottom: rows };
        let view = View { top: 1, bounds, area: bounds, visible: region.clone() };
        let bytes = view.encode();
        let flip = || shape::mirrored(black_box(&region), width);
        let scale = || black_box(&region).in_scale(2, 1);
        let decode = || View::decode(black_box(&bytes));
        if region.rects() != list || decode().as_ref() != Some(&view) || shape::mirrored(&flip(), width) != region {
            return Err("原样读回或两次镜像不符");
        }
        let smaller: Vec<_> = list.iter().filter(|r| r.top % 2 == 0).map(|r| r.in_scale(2, 1)).collect();
        if scale() != Region::from_rects(&smaller) {
            return Err("缩小结果不符");
        }
        println!(
            "{rows}x{columns} {} {} {} {}",
            cost(n, || Region::from_rects(black_box(&list))),
            cost(n, decode),
            cost(n, flip),
            cost(n, scale)
        );
    }
    // Window/rgn_ext_create 的交错输入，不能按分好的带算。
    let cross = [
        Rect { left: 8, top: 0, right: 9, bottom: 1 },
        Rect { left: 0, top: 0, right: 4, bottom: 4 },
        Rect { left: 2, top: 2, right: 6, bottom: 6 },
    ];
    println!("交错 {}", cost(10000, || Region::from_rects(black_box(&cross))));
    Ok(())
}
