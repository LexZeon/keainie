// SPDX-License-Identifier: LGPL-2.1-or-later
//! Window/memdc_create_bitmap、draw_mono、draw_alpha_image、bitmap_bits：设备相关位图按行给，
//! 单色先高位，32 位图标保留最高字节。直接查画面，再看 GetBitmapBits，免得读写错在同一处。

use super::*;

// 文档「BITMAP」的 bmWidthBytes 对齐到两个字节。选的几种宽度让最后一字节有时只用一部分，
// 有时后面还要填一字节。16 位沿用 SetBitmapBits 的 5-5-5，未给 CreateBitmap 加这种初值。
fn check_rows(c: &Test, width: usize, bpp: usize) -> Result<(), &'static str> {
    let pitch = (width * bpp).div_ceil(16) * 2;
    let size = pitch * 3;
    let mut raw: Vec<_> = (0..size).map(|i| (i * 37 + 0xa5) as u8).collect();
    let init = if bpp == 16 { 0 } else { raw.as_ptr() as u64 };
    let h = c.create_bitmap(&Arguments::over(&[width as u64, 3, 1, bpp as u64, init])).0;
    let (target, bounds) = c.bitmap_target(h).ok_or("查图")?;
    let id = u64::from(h);
    let set = |bytes: &[u8]| c.set_bitmap_bits(&Arguments::over(&[id, bytes.len() as u64, bytes.as_ptr() as u64]));
    if init == 0 {
        assert_eq!(set(&raw), Status(size as u32));
    }
    assert_eq!(c.get_bitmap_bits(&Arguments::over(&[id, 0, 0])), Status(size as u32));
    // Window/bitmap_bits：只改开头给的字节。逐次换一批数，从整行之间一直试到像素中间。
    for n in 0..=size {
        if n > 0 {
            for (i, byte) in raw[..n].iter_mut().enumerate() {
                *byte = (n * 89 + i * 53) as u8;
            }
            assert_eq!(set(&raw[..n]), Status(n as u32));
        }
        let pixels = c.read_pixels(target, bounds);
        let mut given = vec![0x55; size + 1];
        let get = [id, (size + 1) as u64, given.as_mut_ptr() as u64];
        assert_eq!(c.get_bitmap_bits(&Arguments::over(&get)), Status(size as u32));
        assert_eq!(given[size], 0x55);
        for (y, line) in raw.chunks_exact(pitch).enumerate() {
            for x in 0..width {
                let byte = x * bpp / 8;
                let expected = match bpp {
                    1 => {
                        if line[byte] & (0x80 >> (x % 8)) != 0 {
                            0xffffff
                        } else {
                            0
                        }
                    }
                    16 => {
                        let word = u32::from(u16::from_le_bytes([line[byte], line[byte + 1]]));
                        let expand = |v: u32| (v & 31) * 8 + ((v & 31) >> 2);
                        expand(word >> 10) << 16 | expand(word >> 5) << 8 | expand(word)
                    }
                    24 | 32 => {
                        let alpha = if bpp == 32 { line[byte + 3] } else { 0 };
                        u32::from_le_bytes([line[byte], line[byte + 1], line[byte + 2], alpha])
                    }
                    _ => return Err("位数"),
                };
                assert_eq!(pixels[y * width + x], expected, "{bpp} 位宽 {width} 写 {n} 点 ({x},{y})");
            }
            // 填充位和 5-5-5 的最高位不属颜色，不推断它们在真机读回的值。
            for bit in 0..width * bpp {
                let at = bit / 8;
                let mask = 0x80 >> (bit % 8);
                if bpp != 16 || bit % 16 != 8 {
                    assert_eq!(given[y * pitch + at] & mask, line[at] & mask, "{bpp} 位第 {bit} 位");
                }
            }
        }
    }
    assert!(c.delete_bitmap(h));
    Ok(())
}

#[test]
fn mono_masks_cross_word_boundaries() -> Result<(), &'static str> {
    let c = setup();
    for width in [1, 4, 7, 8, 9, 15, 16, 17, 33] {
        check_rows(&c, width, 1)?;
    }
    Ok(())
}

#[test]
fn partial_color_rows_keep_other_channels() -> Result<(), &'static str> {
    let c = setup();
    for bpp in [16, 24, 32] {
        for width in [1, 2, 3, 5] {
            check_rows(&c, width, bpp)?;
        }
    }
    Ok(())
}
