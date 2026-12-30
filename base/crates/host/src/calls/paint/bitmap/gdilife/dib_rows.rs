// SPDX-License-Identifier: LGPL-2.1-or-later
//! 据 Window/dm_bitfields_*、al_stretchdi_*、dibpal_pixels_*、dib_to_device。
//! 同一份字节经 DIB section 和直接给扫描线两条路读，分别和手算的颜色核对。

use super::*;
use base_nt::dib::{BI_BITFIELDS, BI_RGB, STANDARD};

// BITMAPINFOHEADER：16 位默认 5-5-5，24 位蓝在前，32 位标准掩码保留最高字节。
// 5-6-5 的 0x1234 和交换红蓝的 0x112233 直接取自 dm_bitfields_565、swapped。
#[test]
fn color_rows() -> Result<(), &'static str> {
    let c = setup();
    for (bpp, masks, sample, color) in [
        (16, [0; 3], 0x1234, 0x218ca5),
        (16, [0xf800, 0x07e0, 0x001f], 0x1234, 0x1045a5),
        (24, [0; 3], 0x112233, 0x112233),
        (32, [0; 3], 0xc0112233, 0xc0112233),
        (32, STANDARD, 0xc0112233, 0xc0112233),
        (32, [0xff, 0xff00, 0xff0000], 0x112233, 0x332211),
    ] {
        check(&c, bpp, masks, sample, color)?;
    }
    Ok(())
}

// Window/dibpal_pixels_*：同一字节里先画高位。特意让 0 号颜色也不黑，
// 没给的扫描线清零，不能把全零的一行当成一排 0 号颜色。
#[test]
fn indexed_rows() -> Result<(), &'static str> {
    let c = setup();
    for bpp in [1, 4, 8] {
        check(&c, bpp, [0; 3], 1, 0x123456)?;
    }
    Ok(())
}

fn check(c: &Test, bpp: u32, masks: [u32; 3], sample: u32, color: u32) -> Result<(), &'static str> {
    let compression = if masks == [0; 3] { BI_RGB } else { BI_BITFIELDS };
    let colors = if bpp <= 8 { 2 } else { 0 };
    let other = if colors == 2 { 0x654321 } else { 0 };
    let pitch = (19 * bpp).div_ceil(32) as usize * 4;
    let mut data = vec![0x5a; 4 * pitch];
    let mut want = [[0; 19]; 4];
    for (y, line) in data.chunks_exact_mut(pitch).enumerate() {
        for (x, pixel) in want[y].iter_mut().enumerate() {
            let set = (x + y * 2) % 5 < 2;
            *pixel = if set { color } else { other };
            let bit = x * bpp as usize;
            let byte = bit / 8;
            if bpp < 8 {
                let shift = 8 - bpp - (bit % 8) as u32;
                line[byte] &= !(((1 << bpp) - 1) << shift) as u8;
                line[byte] |= u8::from(set) << shift;
            } else {
                let n = bpp as usize / 8;
                let value = if set { sample } else { 0 };
                line[byte..byte + n].copy_from_slice(&value.to_le_bytes()[..n]);
            }
        }
    }
    let mut out = vec![u32::MAX; 76];
    for height in [-4i32, 4] {
        let mut header = [40, 19, height as u32, 1 | bpp << 16, compression, 0, 0, 0, colors, 0].to_vec();
        if colors == 2 {
            header.extend([other, color]);
        } else if compression == BI_BITFIELDS {
            header.extend(masks);
        }
        let at = header.as_ptr() as u64;
        let (info, decoder) = c.dib_info("NtGdiStretchDIBitsInternal", at, 0, 0).ok_or("读头")?;
        let h = c.create_dib_section(&Arguments::over(&[0, 0, 0, at, 0, 40, 0, 0, 0])).0;
        let (target @ Target::Dib(dib), _) = c.bitmap_target(h).ok_or("建图")? else { return Err("取图") };
        assert!(c.memory.write(dib.bits, &data));
        for left in 0..19 {
            for right in left + 1..=19 {
                let r = Rect { left, right, top: 0, bottom: 4 };
                let width = (right - left) as usize;
                let verify = |got: &[u32], scans: std::ops::Range<usize>| {
                    assert_eq!(got.len(), width * 4);
                    for (y, row) in got.chunks_exact(width).enumerate() {
                        let k = if height < 0 { y } else { 3 - y };
                        if scans.contains(&k) {
                            assert_eq!(row, &want[k][left as usize..right as usize], "{bpp} 位 {r:?} 行 {y}");
                        } else {
                            assert!(row.iter().all(|&p| p == 0));
                        }
                    }
                };
                assert!(c.read_pixels_into(target, r, &mut out));
                verify(&out, 0..4);
                for (start, lines) in [(0, 4), (1, 2)] {
                    let bits = data[start * pitch..].as_ptr() as u64;
                    let src = stretch::Source { info, decoder: decoder.clone(), bits, start: start as u32, lines };
                    c.read_source(&src, r, &mut out);
                    verify(&out, start..start + lines as usize);
                }
            }
        }
        assert!(c.delete_bitmap(h));
    }
    Ok(())
}

// Window/stretch_dibits 的局部取图。每回只取中间几列，计入行缓冲，不计建图。
#[test]
#[ignore = "单独量每次取图的耗时"]
fn cropped_cost() -> Result<(), &'static str> {
    use base_nt::dib::{Decoder, Info};
    let c = setup();
    for bpp in [1, 4, 16, 24, 32] {
        let colors = if bpp <= 8 { 1 << bpp } else { 0 };
        let info = Info { header_size: 40, width: 32768, height: 64, top_down: true, bpp, compression: BI_RGB, colors };
        let data = vec![0x57u8; info.image_size()];
        let decoder = Decoder::new(&info, &[], &vec![0x23; colors as usize * 4]).ok_or("读头")?;
        let source = stretch::Source { info, decoder, bits: data.as_ptr() as u64, start: 0, lines: 64 };
        let r = Rect { left: 16381, top: 0, right: 16381 + if colors > 0 { 9 } else { 128 }, bottom: 64 };
        let mut out = Vec::new();
        c.read_source(&source, r, &mut out);
        let mut times = [0; 11];
        for t in &mut times {
            let start = std::time::Instant::now();
            for _ in 0..20 {
                c.read_source(&source, r, &mut out);
                std::hint::black_box(&out);
            }
            *t = start.elapsed().as_nanos() / 20;
        }
        times.sort_unstable();
        eprintln!("{bpp} 位 每次纳秒 {times:?}");
    }
    Ok(())
}

// Window/dib_to_device、al_setdev_rgb、clip_exclude：11×5 只给中间三行，
// 从第 3 列起取 6 列贴到 (1,1)。取范围后才缩窗，来源和快照各有自己的行距。
fn scans(width: i32, height: i32, hole: Option<[u64; 4]>) -> Result<(), &'static str> {
    use base_nt::dib::{Decoder, Info};
    let pixels: [u32; 33] = std::array::from_fn(|i| 0xc011_2200 + i as u32);
    for top_down in [true, false] {
        let info = Info { header_size: 40, width: 11, height: 5, top_down, bpp: 32, compression: BI_RGB, colors: 0 };
        let decoder = Decoder::new(&info, &[], &[]).ok_or("读头")?;
        let source = stretch::Source { info, decoder, bits: pixels.as_ptr() as u64, start: 1, lines: 3 };
        let want = std::array::from_fn(|i| {
            let row = if top_down { i / 6 } else { 2 - i / 6 };
            pixels[row * 11 + 3 + i % 6]
        });
        check_canvas(width, height, hole, want, |c, dst, target, _, block| {
            c.draw_scans(dst, target, block, &source, offset(&block, 2, 0));
        })?;
    }
    Ok(())
}

#[test]
fn scan_pitch() -> Result<(), &'static str> {
    scans(8, 5, None)?;
    scans(5, 5, None)
}

#[test]
fn scan_bottom() -> Result<(), &'static str> {
    scans(8, 3, None)
}

#[test]
fn scan_hole() -> Result<(), &'static str> {
    scans(5, 4, Some([3, 2, 6, 3]))?;
    scans(5, 3, Some([3, 0, 6, 5]))?;
    scans(5, 3, Some([0, 0, 6, 4]))?;
    scans(1, 1, None)
}

// SetDIBitsToDevice：来源与位图不相交，裁剪不能让偏移取负溢出。只查目标未动。
#[test]
fn scan_disjoint() -> Result<(), &'static str> {
    disjoint([(i32::MIN + 1, 0, 2), (0, i32::MAX, 2)])
}

// 来源上边恰好在第 2 行，不能在减去高度前截断。
#[test]
fn scan_outside_bottom() -> Result<(), &'static str> {
    disjoint([(0, -i32::MAX, i32::MAX)])
}

fn disjoint(cases: impl IntoIterator<Item = (i32, i32, i32)>) -> Result<(), &'static str> {
    check_canvas(8, 5, None, [0; 18], |c, dst, _, _, _| {
        let info = [40u32, 2, 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
        let pixels = [0xc011_2233u32; 4];
        for (x, y, height) in cases {
            let args = [
                dst.handle.into(),
                1,
                1,
                2,
                height as u64,
                x as u64,
                y as u64,
                0,
                2,
                pixels.as_ptr() as u64,
                info.as_ptr() as u64,
                0,
                16,
                40,
                1,
                0,
            ];
            c.set_dibits_to_device(&Arguments::over(&args));
        }
    })
}

// 微软 Bitmap Compression，Print/sample_stretchRLE4、stretchRLE8。两行方向、奇数原样段、
// 段尾补齐、倒着取图。截断和跳点不允许先把前几行画上去。
#[test]
fn rle_stretch() -> Result<(), &'static str> {
    let c = setup();
    let (dst, target, area) = image(&c, 4, 2, &[0; 8])?;
    let red = 0xff0000;
    let blue = 0xff;
    for (depth, compression, bits, bottom) in [
        (4, 2, vec![5u8, 0x12, 0, 0, 0, 5, 0x21, 0x12, 0x1f, 0, 0, 1], [red, blue, red, blue]),
        (8, 1, vec![5u8, 2, 0, 0, 0, 5, 2, 1, 1, 2, 1, 0, 0, 1], [blue; 4]),
    ] {
        let draw = |bytes: &[u8], h: u32, code: u32, colors: u32| {
            let info = [40, 5, h, 1 | depth << 16, code, bytes.len() as u32, 0, 0, colors, 0, 0, red, blue];
            let args = [
                dst,
                3,
                0,
                (-4i32) as u64,
                2,
                1,
                0,
                4,
                2,
                bytes.as_ptr() as u64,
                info.as_ptr() as u64,
                0,
                0xcc0020,
                52,
                bytes.len() as u64,
                0,
            ];
            c.stretch_dibits(&Arguments::over(&args))
        };
        assert!(c.edit(target, area, |s, _| s.pixels.fill(0)));
        for end in 0..bits.len() {
            assert_eq!(draw(&bits[..end], 2, compression, 3), Status(0));
        }
        assert_eq!(draw(&bits, 2, compression, 2), Status(0));
        assert_eq!(draw(&bits, 2, 3 - compression, 3), Status(0));
        assert_eq!(draw(&bits, (-2i32) as u32, compression, 3), Status(0));
        assert_eq!(draw(&[5, 0, 0, 0, 0, 2, 1, 0, 4, 0, 0, 1], 2, compression, 3), Status(0));
        assert_eq!(c.read_pixels(target, area), [0; 8]);
        assert_eq!(draw(&bits, 2, compression, 3), Status(2));
        assert_eq!(c.read_pixels(target, area), [[red, blue, red, red], bottom].concat());
    }
    Ok(())
}
