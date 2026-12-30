// SPDX-License-Identifier: LGPL-2.1-or-later
//! B136「GetFontUnicodeRanges」：在选好字体、尚未缓存 GLYPHSET 时建一次表。只用仓库自制字体和自造 cmap。
use base_nt::font::{self, Cmap, Face};
use std::{hint::black_box, time::Instant};

fn read(bytes: &[u8]) -> Option<Face> {
    let mut read = |at: u64, n: usize| bytes.get(at as usize..)?.get(..n).map(<[u8]>::to_vec);
    let dirs = font::directories(&mut read);
    let dir = dirs.first()?;
    Face::parse(String::new(), &mut |tag| {
        let (at, n) = dir.find(tag)?;
        read(at.into(), n as usize)
    })
}

// OpenType cmap 格式 12。512 组，每组连续 64 个字，组间留 32 个空位。
fn dense() -> Face {
    let mut words = vec![1u32, 0x3000a, 12, 12 << 16, 16 + 512 * 12, 0, 512];
    for i in 0..512 {
        words.extend([32 + i * 96, 95 + i * 96, 1 + i * 64]);
    }
    let data: Vec<_> = words.into_iter().flat_map(u32::to_be_bytes).collect();
    let mut face = Face::default();
    face.cmap = Cmap::parse(&data);
    face.glyphs = 32769;
    face
}

fn cost(face: &Face, chars: u32, runs: u32, name: &str) -> Result<(), &'static str> {
    let make = || black_box(face).glyph_set();
    let set = make();
    let counts = [chars, runs].map(u32::to_le_bytes);
    if set.get(8..16) != Some(counts.as_flattened()) || set != font::glyph_set(|c| face.glyph(c)) {
        return Err("字符数、段数或逐字查询不符");
    }
    let mut n = 1u32;
    for _ in 0..16 {
        let start = Instant::now();
        for _ in 0..n {
            black_box(make());
        }
        let elapsed = start.elapsed().as_nanos();
        if elapsed >= 2_000_000 {
            break;
        }
        n *= 2;
    }
    for _ in 0..15 {
        let start = Instant::now();
        for _ in 0..n {
            black_box(make());
        }
        println!("{name} {n} {:.1}", start.elapsed().as_nanos() as f64 / f64::from(n));
    }
    Ok(())
}

fn main() -> Result<(), &'static str> {
    let tiny = read(include_bytes!("../../host/src/fonts/kqone.ttf")).ok_or("读 KQone")?;
    let icons = read(include_bytes!("../../host/src/fonts/icons.ttf")).ok_or("读图标")?;
    cost(&tiny, 3, 2, "KQone")?;
    cost(&icons, 1774, 389, "icons")?;
    cost(&dense(), 32768, 512, "dense")
}
