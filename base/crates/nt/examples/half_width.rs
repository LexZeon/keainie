// SPDX-License-Identifier: LGPL-2.1-or-later
//! B195，Window/stretch_shrink 的三种取点和合点。只量已有来源快照、复用目标缓冲的缩放。
use base_nt::metrics::Rect;
use base_nt::stretch::{stretch, Axis, BLACKONWHITE, COLORONCOLOR, WHITEONBLACK};
use std::{hint::black_box, time::Instant};

fn main() -> Result<(), &'static str> {
    let source: Vec<u32> = (0..1920u32 * 1080).map(|i| i.wrapping_mul(0x9e37_79b9) ^ i.rotate_left(11)).collect();
    let mut out = Vec::new();
    for (name, mode, width, height) in [
        ("and", BLACKONWHITE, 960, 540),
        ("or", WHITEONBLACK, 960, 540),
        ("pick", COLORONCOLOR, 960, 540),
        ("wide", BLACKONWHITE, 960, 1080),
        ("other", BLACKONWHITE, 800, 450),
    ] {
        let axis = |from, to| Axis { from, to, flip: false, middle: false };
        let (x, y) = (axis(1920, width), axis(1080, height));
        let part = Rect { left: 0, top: 0, right: width, bottom: height };
        let draw = |out: &mut Vec<u32>| {
            stretch(black_box(&source), x, y, mode, part, out);
            black_box(&*out);
        };
        draw(&mut out);
        if out.len() != (width * height) as usize {
            return Err("缩放后的点数不对");
        }
        let sum = out.iter().fold(0u32, |v, p| v.rotate_left(5).wrapping_add(*p));
        for _ in 0..5 {
            let start = Instant::now();
            for _ in 0..8 {
                draw(&mut out);
            }
            println!("{name} {sum:08x} {:.1}", start.elapsed().as_nanos() as f64 / 8.0);
        }
    }
    Ok(())
}
